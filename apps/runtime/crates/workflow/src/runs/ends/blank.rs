//! A turn that ended having done nothing at all (`blankTurn` and `blankTalk`,
//! packages/runtime/src/workflow/runs/runs.ts): its agent never reached its model, so it hasn't stopped without reporting. A
//! moment later, unless something was said to it since, it is told to carry on; told so [`BLANKS`] times in a row to no
//! effect, a step needs the person, and outside one the thread says so once, for them to write again.

use std::time::Duration;

use althar_kit::background::Loop;
use althar_rt_store::follow_ups::TurnEnd;
use althar_rt_store::items::{At, Content, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, content};

use super::super::capacity::OnStep;
use super::super::record::current_run;
use super::super::service::Runs;
use super::super::steps::attempt_state;
use super::super::stuck_info::StepKind;
use super::reads::{BLANKS, blanks, is_last_word, settled_now};

/// How long it is given first: a minute, as Claude Code asks while another of its processes renews the sign-in they share,
/// which an agent started as Althar starts, after a gap longer than the sign-in lasts, may find.
const PAUSE: Duration = Duration::from_secs(60);

/// What it is told: a round's, which may only have been asked something, asks for no report (ADR-034).
fn again_words(step: StepKind, round: bool) -> &'static str {
    match step {
        StepKind::Review => {
            "Your last turn ended before you could do anything. Carry on with the review; when it's done, call Althar's report_review tool with your verdict, a summary and your findings."
        }
        _ if round => {
            "Your last turn ended before you could do anything. Carry on with what you were last asked."
        }
        _ => {
            "Your last turn ended before you could do anything. Carry on with the task from where it stands. When it's done, call Althar's finish_step tool with your summary. If it waits on the person, call wait_for_person with your question and end your turn."
        }
    }
}

fn did_nothing() -> Content {
    content! { Notice;
        "source" => "runtime",
        "severity" => "warning",
        "title" => "Its turn ended without doing anything.",
        "about" => "stall",
        "role" => "aside",
    }
}

impl Runs {
    /// How many turns in a row, this one the last, did nothing.
    pub(super) async fn blanks(&self, turn: &TurnEnd) -> Result<usize, ActError> {
        let (thread, id) = (turn.thread_id.clone(), turn.turn_id.clone());
        self.0
            .read(move |connection| blanks(connection, &thread, &id))
            .await
    }

    /// Has a settled task's lead stop, its turn over, unless a run of the task is under way.
    pub(super) async fn settled_again(&self, thread_id: &str) -> Result<(), ActError> {
        let thread = thread_id.to_owned();
        let settled = self
            .0
            .read(move |connection| settled_now(connection, &thread));
        if let Some(task) = settled.await? {
            self.0.changes.settled(task.project_id, task.id).await;
        }
        Ok(())
    }

    /// A turn of a task's lead after its plan that did nothing: whether it is about to be told to carry on.
    pub(super) async fn blank_talk(&self, turn: &TurnEnd) -> Result<bool, ActError> {
        let thread = turn.thread_id.clone();
        let of = self.0.read(move |connection| {
            let of = "SELECT project_id, task_id FROM threads WHERE id = ?1 AND kind = 'task'";
            first(connection, of, [&thread], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
        });
        let Some((project_id, task_id)) = of.await? else {
            return Ok(false);
        };
        let in_a_row = self.blanks(turn).await?;
        if in_a_row == 0 {
            return Ok(false);
        }
        // Past as many as are counted, it has been told to carry on as often as it is, and the thread says so.
        let told = in_a_row <= BLANKS;
        let said = match told {
            true => did_nothing(),
            false => content! { Notice;
                "source" => "runtime",
                "severity" => "warning",
                "title" => "Its turns ended without doing anything. Write to it again to carry on.",
                "about" => "stall",
            },
        };
        let at = At::of(&project_id, &turn.thread_id);
        let says = (self.0).write(move |writing| add_item(writing, &at, &said).map(drop));
        says.await?;
        if !told {
            return Ok(false);
        }
        let (runs, turn) = (self.clone(), turn.clone());
        let again = move |looping: Loop| async move {
            looping.sleep(PAUSE).await;
            let telling = async {
                if let Err(error) = runs.talks_again(&turn, &task_id).await {
                    tracing::warn!(%error, "Could not tell a lead to carry on");
                }
            };
            looping.round(telling).await;
        };
        (self.0.background).run::<_, _, ()>("Runs.blankTalk", &self.0.scope, again);
        Ok(true)
    }

    async fn talks_again(&self, turn: &TurnEnd, task_id: &str) -> Result<(), ActError> {
        let (thread, id, task) = (
            turn.thread_id.clone(),
            turn.turn_id.clone(),
            task_id.to_owned(),
        );
        // Moved on meanwhile: a step began, or it was told something, which started another turn or waits for one.
        let still =
            self.0.read(move |connection| {
                Ok(current_run(connection, &task)?.is_none()
                    && is_last_word(connection, &thread, &id)?)
            });
        if !still.await? {
            return Ok(());
        }
        let words = again_words(StepKind::Implement, true);
        self.tells_quietly(&turn.thread_id, ("blank", &turn.turn_id), words)
            .await
    }

    /// A step's agent's turn that did nothing.
    pub(super) async fn blank_turn(
        &self,
        on: OnStep,
        turn: &TurnEnd,
        (in_a_row, agent_id): (usize, Option<String>),
    ) -> Result<(), ActError> {
        if in_a_row > BLANKS {
            let asks = on.asks(agent_id.as_deref(), "stalled", None);
            let asks = asks.with("tried", vec!["carried_on"]);
            let asked = self.0.stuck(&on.run, Some(&on.attempt.id), asks).await;
            return asked.map(drop);
        }
        let at = At::of(&on.run.project, &turn.thread_id);
        let says = (self.0).write(move |writing| add_item(writing, &at, &did_nothing()).map(drop));
        says.await?;
        let (runs, turn) = (self.clone(), turn.clone());
        let again = move |looping: Loop| async move {
            looping.sleep(PAUSE).await;
            let telling = async {
                let told = runs.carries_on_again(&on, &turn).await;
                let asked = runs.no_report_where_untold(&on, agent_id.as_deref(), told);
                if let Err(error) = asked.await {
                    tracing::warn!(%error, "Could not ask the person about a step");
                }
            };
            looping.round(telling).await;
        };
        (self.0.background).run::<_, _, ()>("Runs.blankTurn", &self.0.scope, again);
        Ok(())
    }

    async fn carries_on_again(&self, on: &OnStep, turn: &TurnEnd) -> Result<(), ActError> {
        let (thread, id, attempt) = (
            turn.thread_id.clone(),
            turn.turn_id.clone(),
            on.attempt.id.clone(),
        );
        // Moved on meanwhile: stopped or reported, or told something, which started another turn or waits for one.
        let still = self.0.read(move |connection| {
            let state = attempt_state(connection, &attempt)?;
            Ok(state.as_deref() == Some("running") && is_last_word(connection, &thread, &id)?)
        });
        if !still.await? {
            return Ok(());
        }
        let words = again_words(on.step, on.run.plan.is_none());
        self.tells_quietly(&turn.thread_id, ("blank", &on.attempt.id), words)
            .await
    }
}
