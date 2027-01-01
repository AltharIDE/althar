//! The person stops a task (`stop`, packages/runtime/src/workflow/tasks/tasks.ts): its run suspended, the step it was on cut
//! short, and every agent on it stopped. It is carried on from there, or abandoned.

use althar_record::rusqlite::Connection;
use althar_record::{Envelope, sql};
use althar_rt_read::thread::course::course;
use althar_rt_read::thread::held::{Held, HeldSessions};
use althar_rt_sessions::goals::rounds::pause_task_goal;
use althar_rt_sessions::lead_choice::LeadChoice;
use althar_rt_store::cards::touch_card;
use althar_rt_store::{ActError, Lane, ReadError};

use super::letting_go::{LettingGo, Why};
use super::{Course, cause_of, standing};
use crate::changes::ship::kept::says_let_go;

/// Whether an agent is on the task, on whichever of its threads.
struct OnIt(bool);

impl HeldSessions for OnIt {
    fn on(&self, _: &str) -> Option<Held> {
        self.0.then(Held::default)
    }

    fn handing_over(&self, _: &str) -> Option<LeadChoice> {
        None
    }
}

/// Whether what a task's menu offers where it stands includes `action`.
fn offers(
    connection: &Connection,
    task_id: &str,
    (on_it, action): (&OnIt, &str),
) -> Result<bool, ReadError> {
    let now = course(connection, task_id, on_it)?;
    Ok(now.is_some_and(|now| now.actions(false, false).contains(&action)))
}

impl Course {
    /// Readies a stopped task to be carried on, by `readying`, where it is one to carry on: one at a time with its stopping, so a
    /// press while it still waits for its agents to go waits its turn. What readying gives is what goes on from there, which is
    /// done with the turn over: a stop while its lead starts, or its work goes up, waits for neither.
    pub(crate) async fn carry_on<T>(
        &self,
        task_id: &str,
        readying: impl Future<Output = Result<Option<T>, ActError>>,
    ) -> Result<Option<T>, ActError> {
        let turn = async {
            let on_it = OnIt(self.going.at_work().contains(task_id));
            let id = task_id.to_owned();
            let stopped = self.queries.read(Lane::Interactive, move |connection, _| {
                standing(connection, &id)?;
                offers(connection, &id, (&on_it, "resume"))
            });
            match stopped.await? {
                true => readying.await,
                false => Ok(None),
            }
        };
        self.turns.with_lock(task_id, turn).await
    }

    /// Stops a task, where anything of it runs: suspended first, so no step takes its agents stopping as one going. Its goal
    /// waits either way.
    pub async fn stop(&self, said: Envelope, task_id: &str) -> Result<(), ActError> {
        let turn = async {
            let on_it = OnIt(self.going.at_work().contains(task_id));
            let (id, cause) = (task_id.to_owned(), cause_of(&said));
            let kept = self.kept_ships.clone();
            let suspended = self.ledger.write(Some(cause.clone()), move |writing| {
                let (project_id, runs) = writing.read(|connection| {
                    let of = standing(connection, &id)?;
                    let runs = offers(connection, &id, (&on_it, "stop"))?;
                    Ok::<_, ActError>((of.project_id, runs))
                })?;
                pause_task_goal(writing, &id)?;
                // What its lead asked to ship once its turn ended starts no more; one admitted just before stops with the rest.
                if kept.let_go(&id) {
                    says_let_go(writing, &id)?;
                }
                if runs {
                    let going = LettingGo {
                        writing,
                        task_id: &id,
                        project_id: &project_id,
                        said: &said,
                        why: Why::Stopped,
                    };
                    going.stop()?;
                }
                Ok::<_, ActError>(runs)
            });
            if !suspended.await? {
                return Ok(());
            }
            self.going.task_stopped(task_id.to_owned()).await;
            // A turn of its agents that waited for a place waits no more: what it would have delivered stays in its thread.
            let id = task_id.to_owned();
            let cleared = self.ledger.write(Some(cause), move |writing| {
                writing.run(
                    sql!("UPDATE threads SET waits_for_place = NULL WHERE task_id = ?1 AND waits_for_place IS NOT NULL"),
                    [&id],
                )?;
                touch_card(writing, &id)
            });
            cleared.await
        };
        self.turns.with_lock(task_id, turn).await
    }
}
