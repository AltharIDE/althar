//! What follows a turn's end or a session's, on a thread a task's agent is on (`watch`,
//! packages/runtime/src/workflow/runs/runs.ts). When a step's agent ends a turn without reporting, it is reminded once, and
//! then the step is handed on; when it goes, and no other agent took the thread over, it is started again once, or the step
//! needs the person. A turn the person interrupted is theirs to carry on. Outside a step, a lead gone in the middle of a turn is
//! started again, and one whose account ran out is moved on.

mod blank;
mod going;
mod no_report;
pub(super) mod reads;
mod restating;
mod turn;

use althar_record::fields;
use althar_rt_sessions::goals::read_goal;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_store::ActError;
use althar_rt_store::follow_ups::{End, TurnEnd};
use althar_wire::generated::ThreadGoalStatus;

use self::reads::{SettledTask, settled_since, waits_outside};
use super::capacity::OnStep;
use super::service::Runs;
use super::stuck_info::StepKind;
use super::watching::step_on;

/// Whether a turn went through, with nothing gone wrong in it.
fn went_through(turn: &TurnEnd) -> bool {
    turn.state == "completed" && turn.error_class.is_none()
}

/// Whether who stopped a turn or a session is the person, or a task's stop, not Althar or the agent.
fn is_theirs(stopper: Option<&str>) -> bool {
    matches!(stopper, Some("person" | "task_stop"))
}

impl Runs {
    /// What follows an end. After a restart, which carries a step on itself, only a quick task's first write is looked for
    /// again, which is safe twice: it branches only a worktree with no branch yet.
    pub(super) async fn follows(&self, end: &End, after_restart: bool) -> Result<(), SessionError> {
        let changes = &self.0.changes;
        match end {
            End::TurnEnded(turn) if after_restart => changes.first_written(&turn.thread_id).await,
            End::SessionEnded(ended) if after_restart => {
                changes.first_written(&ended.thread_id).await;
            }
            End::TurnEnded(turn) => Box::pin(self.turn_ended(turn)).await?,
            End::SessionEnded(ended) => Box::pin(self.session_ended(ended)).await?,
            _ => {}
        }
        Ok(())
    }

    /// The step a thread's agent is at, read afresh.
    async fn on(&self, thread_id: &str) -> Result<Option<OnStep>, ActError> {
        let thread = thread_id.to_owned();
        self.0
            .read(move |connection| step_on(connection, &thread))
            .await
    }

    /// Whether the thread's step waits on something outside.
    async fn waits_outside(&self, thread_id: &str) -> Result<bool, ActError> {
        let thread = thread_id.to_owned();
        self.0
            .read(move |connection| waits_outside(connection, &thread))
            .await
    }

    /// Tells a thread's agent something quietly, by a command that says what of it.
    async fn tells_quietly(
        &self,
        thread_id: &str,
        (name, of): (&str, &str),
        words: &str,
    ) -> Result<(), ActError> {
        let mut payload = fields! { "threadId" => thread_id };
        payload.set_before(name, of, &[]);
        let envelope = self.0.sends_by(payload).await?;
        let message = Message {
            quiet: true,
            ..Message::of(envelope, thread_id, words)
        };
        self.0.sessions.send(message).await.map(drop)
    }

    async fn turn_ended(&self, turn: &TurnEnd) -> Result<(), SessionError> {
        let inner = &self.0;
        let (thread_id, limited) = (&turn.thread_id, "usage_limit");
        let limited = turn.error_class.as_deref() == Some(limited);
        // One that went through may have ended an account's having nothing left: what waits for its reset looks again.
        if went_through(turn) {
            inner.holds_changed.offer(());
        }
        // A compaction ends no work and owes no reply or report. A limit still belongs to the account.
        if turn.compacting && !limited {
            return Ok(());
        }
        // A quick task's writes still get their own branch when its turn ends, even when it yielded to a wait.
        inner.changes.first_written(thread_id).await;
        // It may have left Scratch by its own work, or while its lead was told to go on: a call that asked only that is
        // answered.
        if turn.state == "completed" && self.made_task_since(thread_id).await? {
            return Ok(());
        }
        // A turn can end after its task settled while it was working. It owes no further report: a reminder would race
        // settling, keep its agent alive, and prevent a waiting Local task from taking the checkout. A new conversation after
        // Done still carries on: only the turn already under way as it settled ends here.
        let (thread, id) = (thread_id.clone(), turn.turn_id.clone());
        let settled = (inner.read(move |connection| settled_since(connection, &thread, &id))).await;
        if let Some(SettledTask { id, project_id }) = settled? {
            inner.changes.settled(project_id, id).await;
            return Ok(());
        }
        // A declared external wait is a valid end of turn, not a missing report or a blank answer. One whose turn Althar
        // stopped, or its agent itself, still waits: only the person's stop, or a task's, takes a wait back.
        if self.waits_outside(thread_id).await? {
            if turn.state != "interrupted" || !is_theirs(turn.stopped_by.as_deref()) {
                return Ok(());
            }
            inner.release_external(thread_id, "lead_stopped").await?;
        }
        if went_through(turn) {
            // The goal's scheduler owns continuation. Its limit or blocker is shown on the goal itself.
            if self.pursues(turn).await? {
                return Ok(());
            }
            // A lead whose last message only points back at what folded says it again first: its next turn is what's read.
            let ended = matches!(turn.stop_reason.as_deref(), None | Some("end_turn"));
            if ended && self.restates(turn).await {
                return Ok(());
            }
        }
        let on = self.on(thread_id).await?;
        // A turn someone stopped is theirs to carry on. A reviewer's turn its agent ended itself, as an agent whose every
        // refusal ends its turn does, owes its report as any other. A lead's stays where it ended.
        let itself = turn.stopped_by.as_deref() == Some("agent")
            && (on.as_ref()).is_some_and(|on| on.step == StepKind::Review);
        if turn.state == "interrupted" && !itself {
            return Ok(self.interrupted(turn, on).await?);
        }
        let Some(on) = on else {
            if limited {
                return inner.out_of_usage_elsewhere.ran_out(turn).await;
            }
            // After its plan, a turn that did nothing at all is told to carry on too, as a step's is.
            let told_again = went_through(turn) && self.blank_talk(turn).await?;
            // A settled task's lead, written to, stops once its turn ends, as it did when it settled: what it said stays, and the
            // person's next words start it again. Not one about to be told to carry on: the turn that follows stops it, or,
            // moved on meanwhile, whatever turn or run came instead.
            if !told_again {
                self.settled_again(thread_id).await?;
            }
            return Ok(());
        };
        self.step_turn_ended(on, turn).await
    }

    /// Whether a turn worked toward a goal its lead hasn't reached.
    async fn pursues(&self, turn: &TurnEnd) -> Result<bool, ActError> {
        let (thread, id) = (turn.thread_id.clone(), turn.turn_id.clone());
        self.0
            .read(move |connection| {
                if !reads::was_for_a_goal(connection, &id)? {
                    return Ok(false);
                }
                let goal = read_goal(connection, &thread)?;
                Ok(goal.is_some_and(|goal| goal.status != ThreadGoalStatus::Complete))
            })
            .await
    }
}
