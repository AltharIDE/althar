//! A step that ends without its agent's report, as nothing is owed one (`quietly`, `backWhereItWas` and `asideAnswered`,
//! packages/runtime/src/workflow/runs/runShipping.ts): a round of work that made nothing new, as for a question answered, goes
//! back where its task was (ADR-034), and an aside's first step ends with its answer.

use althar_domain::{AggregateType, NodeAttemptState, RunState, TaskState};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::Move;
use althar_record::states::tasks::move_task;
use althar_record::{Writing, fields, set};
use althar_rt_place::task_kinds::quick_in;
use althar_rt_place::worktrees::first_write::unbranched;
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

use super::capacity::OnStep;
use super::ends::reads::{asking, past_turn};
use super::record::Run;
use super::service::{Inner, Runs};
use super::stuck_info::StepKind;

/// Where a task stood before a round of work: what it goes back to where the round makes nothing new.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Back {
    was_done: bool,
    settled_at: Option<String>,
    /// How the run before it ended.
    ended: RunState,
}

/// Why a round of work ends with its task back where it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Why {
    NothingNew,
    /// The person gave it up, whether or not it had `committed`.
    GivenUp {
        committed: bool,
    },
}

impl Why {
    fn as_str(self) -> &'static str {
        match self {
            Self::NothingNew => "nothing_new",
            Self::GivenUp { .. } => "abandoned",
        }
    }
}

/// A round's Implement attempt's input: where the task was, and where its worktrees were. None for any other attempt's.
pub(super) fn round_of(input: &str) -> Option<(Back, Json)> {
    let input = Json::parse(input).ok()?;
    let (round, start) = (input.get("round")?, input.get("start")?);
    let both = matches!((round, start), (Json::Fields(_), Json::Fields(_)));
    let back = both.then(|| Back {
        was_done: round.text_of("state") == Some("done"),
        settled_at: round.text_of("settledAt").map(str::to_owned),
        ended: match round.text_of("ended") {
            Some("failed") => RunState::Failed,
            Some("cancelled") => RunState::Cancelled,
            _ => RunState::Succeeded,
        },
    })?;
    Some((back, start.clone()))
}

/// What came of ending a round quietly.
enum Closed {
    /// It ended: the task settled again with it, or not.
    Ended { settled: bool },
    /// The step is past the turn that ended.
    Past,
    /// It goes on as it was.
    Kept,
}

/// Whether a step's attempt goes on, with an agent on it or about to be.
fn is_under_way(state: Option<&str>) -> bool {
    matches!(state, Some("admitted" | "running" | "waiting_attention"))
}

/// A task goes back where it was, as its round made nothing new: its run ends as the one before it did, so its card says what it
/// said before, and a merged task is done again, at the time it first settled: whether it is. A task that isn't a change waits
/// in Needs you instead: only the person settles one.
pub(super) fn back_where_it_was(
    writing: &Writing<'_>,
    (run, actor): (&Run, &str),
    (back, why): (Back, Why),
) -> Result<bool, ActError> {
    run.ends(writing, actor, back.ended)?;
    let ends = set!("runs"; "end_reason" => why.as_str().to_owned());
    writing.change(&run.id, &ends)?;
    let settles = writing.read(|connection| {
        let is_change = format!(
            "SELECT k.state = 'open' AND NOT ({} OR EXISTS (SELECT 1 FROM external_links l WHERE l.task_id = k.id AND l.kind = 'review'))
            FROM tasks k WHERE k.id = ?1",
            quick_in("k")
        );
        let is_change = first(connection, &is_change, [&run.task], |row| row.get(0))?;
        Ok::<bool, ActError>(is_change.unwrap_or(false))
    })?;
    // What a round given up committed is in no pull request yet, so a merged task stays open for its next.
    let committed = why == Why::GivenUp { committed: true };
    if !(back.was_done && settles) || committed {
        return Ok(false);
    }
    let again = Move {
        to: TaskState::Done,
        set: set!("tasks"; "settled_at" => back.settled_at),
        by: "runShipping.backWhereItWas",
    };
    let revision = move_task(writing, &run.task, again)?;
    let of = (AggregateType::Task, run.task.as_str(), revision);
    let payload = fields! { "round" => &run.id, "back" => true };
    run.record(writing, actor, of, ("task.done", payload))?;
    Ok(true)
}

/// Whether a task is an aside still, on Scratch with no branch.
fn is_aside(connection: &Connection, run: &Run, device: &str) -> Result<bool, ReadError> {
    let shelf = "SELECT shelf FROM tasks WHERE id = ?1";
    let shelf: Option<Option<String>> = first(connection, shelf, [&run.task], |row| row.get(0))?;
    Ok(shelf.flatten().as_deref() == Some("scratch")
        && !asking(connection, &run.thread)?
        && unbranched(connection, device, &run.task)?)
}

impl Runs {
    /// A round's Implement step whose lead's turn ended, or whose session went, having made nothing new, and asking the person
    /// nothing: the round ends there, and the task is back where it was. Whether it did, or, for the end of its lead's turn
    /// `turn_id`, the step is past it: either way, nothing more is that turn's to do.
    pub(super) async fn quietly(
        &self,
        on: &OnStep,
        turn_id: Option<&str>,
    ) -> Result<bool, ActError> {
        let (inner, run) = (&self.0, &on.run);
        let its_round = run.plan.is_none() && on.step == StepKind::Implement;
        let Some((back, start)) = round_of(&on.input).filter(|_| its_round) else {
            return Ok(false);
        };
        let thread = run.thread.clone();
        let asks = inner.read(move |connection| asking(connection, &thread));
        if asks.await? || inner.changes.made_since(&run.task, &start).await? {
            return Ok(false);
        }
        let (of, attempt) = (run.clone(), on.attempt.clone());
        let (turn, system) = (turn_id.map(str::to_owned), inner.instance.system_id.clone());
        let closed = inner.write(move |writing| {
            if let Some(turn) = &turn {
                let on = (of.thread.as_str(), turn.as_str());
                let past = writing.read(|connection| {
                    past_turn(connection, on, &attempt.id).map_err(ActError::from)
                })?;
                if past {
                    return Ok(Closed::Past);
                }
            }
            let state = of.state_of(writing, &attempt.id)?;
            if !of.reads_going(writing)? || !is_under_way(state.as_deref()) {
                return Ok(Closed::Kept);
            }
            let quiet = (NodeAttemptState::Succeeded, fields! { "quiet" => true });
            of.ended(writing, &system, &attempt, quiet)?;
            of.unstuck(writing, &system)?;
            let settled = back_where_it_was(writing, (&of, &system), (back, Why::NothingNew))?;
            Ok(Closed::Ended { settled })
        });
        match closed.await? {
            Closed::Ended { settled } => inner.back(run, settled).await?,
            Closed::Past => {}
            Closed::Kept => return Ok(false),
        }
        Ok(true)
    }

    /// An aside's first step, its lead's turn ended with its answer and nothing changed in the repository: the step ends there,
    /// with no report, and the task is ready, as a report with nothing built would leave it. What the person says next is a
    /// round, as after any plan. Not one that asks the person something, or that became work and left Scratch.
    pub(super) async fn aside_answered(
        &self,
        on: &OnStep,
        turn_id: &str,
    ) -> Result<bool, ActError> {
        let (inner, run) = (&self.0, &on.run);
        let asked = Json::parse(&run.parameters).ok();
        let aside = asked.is_some_and(|asked| asked.get("aside") == Some(&Json::Bool(true)));
        if on.step != StepKind::Implement || run.plan.is_none() || !aside {
            return Ok(false);
        }
        let (of, device) = (run.clone(), inner.instance.device_id.clone());
        let still = inner.read(move |connection| is_aside(connection, &of, &device));
        if !still.await? {
            return Ok(false);
        }
        let (of, attempt) = (run.clone(), on.attempt.clone());
        let (turn, system) = (turn_id.to_owned(), inner.instance.system_id.clone());
        let closed = inner.write(move |writing| {
            let on = (of.thread.as_str(), turn.as_str());
            let past = writing.read(|connection| {
                past_turn(connection, on, &attempt.id).map_err(ActError::from)
            })?;
            let report = fields! { "step" => "implement", "aside" => true };
            if past || !of.keeps(writing, &system, &attempt.id, report)? {
                return Ok(false);
            }
            let quiet = fields! { "quiet" => true, "aside" => true };
            let quiet = (NodeAttemptState::Succeeded, quiet);
            of.ended(writing, &system, &attempt, quiet)?;
            of.unstuck(writing, &system)?;
            // Nothing of it is sent anywhere, having no branch: it is done.
            of.ends(writing, &system, RunState::Succeeded)?;
            touch_card(writing, &of.task)?;
            Ok(true)
        });
        if !closed.await? {
            return Ok(false);
        }
        inner.changes.rests(&run.task).await;
        inner.touched(run).await?;
        Ok(true)
    }
}

impl Inner {
    /// What follows a round that made nothing new, its task back where it was, `settled` again or not.
    pub(super) async fn back(&self, run: &Run, settled: bool) -> Result<(), ActError> {
        // Settled again, its lead stops once its turn ends, with what it left running.
        if settled {
            let (project, task) = (run.project.clone(), run.task.clone());
            self.changes.settled(project, task).await;
        }
        self.changes.rests(&run.task).await;
        // A pull request that merged while it ran settles the task now.
        self.changes.settles_if_merged(&run.task).await;
        self.touched(run).await
    }
}
