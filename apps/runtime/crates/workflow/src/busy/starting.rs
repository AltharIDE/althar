//! A task's lead whose session starts while its worker has no room for it (`gateStarts`,
//! packages/runtime/src/workflow/busy/busy.ts), as one let go when its task finished, started again by what is said to it: it
//! waits for that worker in Up next, kept on its thread, and starts there once the worker has room.

use std::sync::Arc;

use althar_record::{Writing, sql};
use althar_rt_read::standing::line::minding::Minds;
use althar_rt_read::standing::line::on_workers::seats;
use althar_rt_read::standing::line::{Agent, Places};
use althar_rt_sessions::sessions::ports::HeldBy;
use althar_rt_store::ActError;
use althar_rt_store::worker_wait::WorkerHold;

use super::room::Taken;
use super::{Busy, Inner};

/// A lead's place on its worker from the moment it is let start there until its start ends: a worker says it runs a task only
/// once it is asked to ready it, so leads let start at once must not all find room there.
pub struct Claim {
    _mine: Option<Mine>,
}

struct Mine {
    inner: Arc<Inner>,
    /// Its worker and its task; none where a start of its own already under way there has it.
    of: Option<(String, String)>,
}

impl Drop for Mine {
    fn drop(&mut self) {
        let mind = &self.inner.mind;
        if let Some((worker, task)) = &self.of {
            let mut kept = mind.kept();
            if let Some(claimed) = kept.claims.get_mut(worker) {
                claimed.remove(task);
                if claimed.is_empty() {
                    kept.claims.remove(worker);
                }
            }
        }
        mind.wake();
    }
}

impl Busy {
    /// What lets the lead's worker go for others once its start ends; or what holds the worker, the lead waiting for it in Up
    /// next from here on.
    pub async fn start_gate(&self, task_id: &str, thread_id: &str) -> Result<Claim, HeldBy> {
        let (inner, task, thread) = (self.0.clone(), task_id.to_owned(), thread_id.to_owned());
        let decided = (self.0.ledger).write(None, move |writing| {
            inner.gates_start(writing, &task, &thread)
        });
        match decided.await {
            Ok(Ok(claim)) => Ok(claim),
            Ok(Err(held)) => {
                self.0.touch(task_id).await;
                self.wake();
                Err(held)
            }
            Err(error) => {
                tracing::warn!(%error, "Could not ask whether a lead’s worker is free");
                Ok(Claim { _mine: None })
            }
        }
    }
}

impl Inner {
    /// Decided as a turn is: a turn let in holds its place before a start can look, and the other way round, so two can never
    /// both take a worker's last place.
    fn gates_start(
        self: &Arc<Self>,
        writing: &Writing<'_>,
        task_id: &str,
        thread_id: &str,
    ) -> Result<Result<Claim, HeldBy>, ActError> {
        let mind = &self.mind;
        let _deciding = mind.decide();
        let agent = Agent {
            task_id: task_id.to_owned(),
            review: false,
            helper: None,
        };
        let on_their_way = mind.on_their_way();
        let held = writing.read(|connection| {
            let places = Places::read(connection, self.machine, &self.minding, on_their_way)?;
            let mut taken = Taken::of(&places, mind.claims());
            taken.place(connection, std::iter::once(&agent))?;
            let Some(worker) = taken.worker_of(&agent).map(str::to_owned) else {
                return Ok::<_, ActError>(None);
            };
            let seats = seats(connection, &self.minding, &[task_id])?;
            if !taken.is_worker_taken(&worker, &agent, &seats, false) {
                return Ok(Some(Ok(worker)));
            }
            let on = taken.on_workers();
            let seat = seats.get(&worker).filter(|seat| seat.is_side_by_side);
            let hold = match seat {
                None => WorkerHold::Busy,
                Some(seat) if seat.waits_for_update(task_id, false) => WorkerHold::Updating,
                Some(seat) => WorkerHold::Full {
                    running: u32::try_from(on.tasks_on(&worker, &taken.at).len())
                        .unwrap_or(u32::MAX),
                    at_once: u32::try_from(seat.at_once().count).unwrap_or(u32::MAX),
                },
            };
            let holder = on.taken_by(&worker, task_id, &taken.at, &seats);
            Ok(Some(Err(HeldBy {
                worker_id: worker,
                task_id: holder,
                hold,
            })))
        })?;
        match held {
            None => Ok(Ok(Claim { _mine: None })),
            Some(Ok(worker)) => {
                let mut kept = mind.kept();
                // Its own start already under way there: this one takes nothing more.
                let is_mine =
                    (kept.claims.entry(worker.clone()).or_default()).insert(task_id.to_owned());
                Ok(Ok(Claim {
                    _mine: Some(Mine {
                        inner: self.clone(),
                        of: is_mine.then(|| (worker, task_id.to_owned())),
                    }),
                }))
            }
            Some(Err(held)) => {
                writing.run(
                    sql!(
                        "UPDATE threads SET waits_for_place = coalesce(waits_for_place, ?1) WHERE id = ?2"
                    ),
                    (writing.timestamp()?, thread_id),
                )?;
                Ok(Err(held))
            }
        }
    }
}
