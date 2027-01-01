//! A review put on a task after its work went up (`reviewHead`, packages/runtime/src/workflow/runs/planChanges.ts): a round of the
//! review's own reads the task's head, from the last review or, with none, all of it, with whatever waits for Ship on its
//! branches too, which stays held and goes up with Ship.

use althar_kit::errors::ErrorCode;
use althar_record::ledger::Cause;
use althar_rt_store::ActError;
use althar_rt_store::reads::first;

use super::is_working;
use super::kept::AFTER_TURN_WAIT;
use super::pressing::{Asked, NEXT_SHIP_EVERY, NEXT_SHIP_TRIES};
use crate::changes::Changes;
use crate::failed::Failed;

impl Changes {
    /// Has the task's head read by the reviewer put on it, as `actor_id`, once its lead's turn and the run that was ending are
    /// over. Nothing where nothing is built, or it can't start: its next Ship reviews it, as its plan says.
    pub(crate) fn reads_head(&self, task_id: &str, actor_id: &str) {
        let (inner, task) = (self.0.clone(), task_id.to_owned());
        let cause = Cause {
            actor_id: actor_id.to_owned(),
            command_id: None,
        };
        let listening = &self.0.listening;
        listening
            .background
            .run("Ship.readsHead", &listening.scope, move |turns| async move {
                let of = task.clone();
                let thread = inner.listening.read(move |connection| {
                    let thread = "SELECT id FROM threads WHERE task_id = ?1 AND kind = 'task'";
                    first(connection, thread, [&of], |row| row.get::<_, String>(0))
                });
                if let Ok(Some(thread)) = turns.round(thread).await {
                    let lead = &inner.listening.lead;
                    let idle = async {
                        lead.until_idle(thread, AFTER_TURN_WAIT).await;
                    };
                    turns.round(turns.outside(idle)).await;
                }
                let asked = Asked {
                    review_only: true,
                    ..Asked::default()
                };
                for tries in 0.. {
                    let reading = inner.presses(cause.clone(), task.clone(), asked.clone());
                    let Err(failed) = turns.round(reading).await else {
                        return;
                    };
                    if inner.cut().is_err() {
                        return;
                    }
                    if is_working(&failed) && tries < NEXT_SHIP_TRIES {
                        turns.sleep(NEXT_SHIP_EVERY).await;
                        continue;
                    }
                    let is_refused = matches!(&failed, Failed::Act(ActError::Refused(code)) if matches!(**code, ErrorCode::ShipRefused { .. }));
                    if !is_refused {
                        tracing::warn!(error = %failed, "Could not start the review added to the task");
                    }
                    return;
                }
            });
    }
}
