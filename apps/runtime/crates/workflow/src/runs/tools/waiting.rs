//! The lead waits on something outside without finishing its step (`wait_for`): the wait is kept with the step before its turn
//! ends, and only the runtime looks at it, so the wait takes no agent's place.

use althar_domain::{AggregateType, NodeAttemptState};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::Move;
use althar_record::states::node_attempts::move_attempt;
use althar_record::{fields, set};
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError, content};
use althar_tools::access::Access;

use super::{Tools, refuses};
use crate::runs::outside::told_by_person;
use crate::runs::record::{Run, current_run};

/// Whether a run waits on something outside already.
fn waits_already(connection: &Connection, run: &Run) -> Result<bool, ReadError> {
    let held = "SELECT 1 FROM node_attempts a JOIN nodes n ON n.id = a.node_id
        WHERE n.execution_id = ?1 AND a.state = 'held' AND a.hold_reason = 'external'";
    Ok(first(connection, held, [&run.execution], |_| Ok(()))?.is_some())
}

impl Tools {
    pub(super) async fn wait_for(self, access: Access, given: Json) -> Result<String, ActError> {
        let Some(task_id) = access.task_id else {
            return Err(refuses(
                "Only a task’s lead can wait for an external condition.",
            ));
        };
        let at = self.read(move |connection| {
            let Some(run) = current_run(connection, &task_id)? else {
                return Ok(None);
            };
            let already = waits_already(connection, &run)?;
            let now = run.running(connection, &["implement", "settle"])?;
            let told = told_by_person(connection, &run.thread)?;
            Ok(Some((run, already, now, told)))
        });
        let Some((run, already, now, told)) = at.await? else {
            return Err(refuses("No step is open to wait on an external condition."));
        };
        if already {
            return Ok("The wait is already recorded. End your turn; Althar will start you again when it changes.".to_owned());
        }
        let Some(now) = now else {
            return Err(refuses("No lead step is waiting for you."));
        };
        if told.queued > 0 {
            return Err(refuses(
                "A new instruction is waiting. Read it before deciding what to wait for.",
            ));
        }
        let wait = self.runs.prepares_wait(&access.project_id, &given).await?;
        let system = self.runs.instance.system_id.clone();
        let waits = self.write(move |writing| {
            let attempt = now.attempt.id.as_str();
            let running = run.state_of(writing, attempt)?.as_deref() == Some("running");
            if !running || !run.reads_going(writing)? {
                return Err(refuses(
                    "The step changed while the wait was prepared. Read the task again.",
                ));
            }
            let since = writing.read(|connection| {
                told_by_person(connection, &run.thread).map_err(ActError::from)
            })?;
            if since.total != told.total {
                return Err(refuses(
                    "The instruction changed while the wait was prepared. Read it before waiting.",
                ));
            }
            let mut kept = wait.json();
            kept.set_before("wordsRead", told.total, &[]);
            let holds = Move {
                to: NodeAttemptState::Held,
                set: set!("node_attempts";
                    "hold_reason" => "external".to_owned(),
                    "output" => fields! { "externalWait" => kept }.text(),
                ),
                by: "runTools.waitForExternal",
            };
            let revision = move_attempt(writing, attempt, holds)?;
            let held = fields! {
                "reason" => "external",
                "wait" => &wait.reason,
                "deadline" => wait.deadline.as_str(),
            };
            let of_it = (AggregateType::NodeAttempt, attempt, revision);
            run.record(writing, &system, of_it, ("node_attempt.held", held))?;
            let said = content! { Notice;
                "source" => "runtime",
                "severity" => "info",
                "title" => format!("Waiting: {}", wait.reason),
            };
            run.say(writing, &said)?;
            touch_card(writing, &run.task)
        });
        waits.await?;
        self.runs.holds_changed.offer(());
        Ok("Althar is watching. End your turn without finish_step; the wait releases your agent place, and Althar starts your next turn with what changed.".to_owned())
    }
}
