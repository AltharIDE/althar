//! What waits for a place, looked at whenever something may have changed what it waits for, and every few seconds while
//! anything does (`look`, packages/runtime/src/workflow/busy/busy.ts). No place is given out yet, so nothing starts from here;
//! the cards of what waits are read again as what they say of it changes.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use althar_kit::background::{Background, Queue, Scope};
use althar_kit::machine::size::Size;
use althar_record::Ledger;
use althar_rt_place::connections::connectivity::Connectivity;
use althar_rt_read::standing::line::{Agent, places, queue};
use althar_rt_store::cards::touch_task;
use althar_rt_store::{ActError, Lane, Reads};

/// How often the queue is looked at while anything waits.
const EVERY: Duration = Duration::from_secs(5);

/// The places agents take on this computer, and what waits for them. Cloning it shares it.
#[derive(Clone)]
pub struct Busy(Arc<Inner>);

struct Inner {
    ledger: Ledger,
    reads: Reads,
    machine: Size,
    connectivity: Connectivity,
    wakes: Queue<()>,
    /// What the cards of waiting tasks last said, so they are read again when it changes.
    said: Mutex<String>,
}

/// An agent as it is told apart: its lead by the task, its reviewer apart, and each of its helpers apart.
fn key_of(agent: &Agent) -> String {
    match (&agent.helper, agent.review) {
        (Some(helper), _) => format!("{} helper {helper}", agent.task_id),
        (None, true) => format!("{} review", agent.task_id),
        (None, false) => agent.task_id.clone(),
    }
}

impl Busy {
    pub fn new(ledger: Ledger, machine: Size, connectivity: Connectivity) -> Self {
        Self(Arc::new(Inner {
            reads: Reads::new(ledger.store().clone()),
            ledger,
            machine,
            connectivity,
            wakes: Queue::sliding(1),
            said: Mutex::default(),
        }))
    }

    /// Looks at the queue again: a place may have freed, or something waits.
    pub fn wake(&self) {
        self.0.wakes.offer(());
    }

    /// Looks at the queue from now on: the launch is up, and what a restart stopped waits again.
    pub fn begin(&self, background: &Background, scope: &Scope) {
        let (inner, mut changes) = (self.0.clone(), self.0.connectivity.changes());
        background.run("Busy.look", scope, move |looping| async move {
            let wakes = inner.wakes.clone();
            looping.claim(&wakes);
            loop {
                let still = looping.round(inner.look()).await.unwrap_or_else(|error| {
                    tracing::warn!(error = %error, "Could not look at what waits for a place");
                    true
                });
                let woken = match still {
                    true => looping.take_within(&wakes, EVERY).await.map(drop),
                    false => looping.take(&wakes).await,
                };
                if woken.is_err() {
                    return;
                }
            }
        });
        let busy = self.clone();
        background.run("Busy.heard", scope, move |looping| async move {
            while looping.outside(changes.changed()).await.is_ok() {
                busy.wake();
            }
        });
    }
}

impl Inner {
    /// Reads what waits, and has the cards of it read again where what they say of it changed: whether anything waits.
    async fn look(&self) -> Result<bool, ActError> {
        let (machine, connectivity) = (self.machine, self.connectivity.clone());
        let read = self.reads.run(Lane::Background, move |connection| {
            let waiters = queue::waiters(connection, None)?;
            if waiters.is_empty() {
                return Ok(None);
            }
            let places = places(connection, machine, &connectivity)?;
            let ranked = queue::rank(connection, &places.asides, waiters)?;
            Ok(Some((places, ranked)))
        });
        let Some((places, ranked)) = read.await? else {
            return Ok(false);
        };
        let mut holders: Vec<String> = (places.holders.iter())
            .map(|one| {
                let thread = one.thread_id.as_deref().unwrap_or_default();
                format!("{} starting {thread}", key_of(&one.agent))
            })
            .collect();
        holders.sort();
        let waiting: Vec<String> = ranked.iter().map(|one| key_of(&one.waiter.agent)).collect();
        let shown = format!(
            "{} {} {} {}",
            holders.join(","),
            places.count,
            places.online,
            waiting.join(",")
        );
        if *self.said() == shown {
            return Ok(true);
        }
        *self.said() = shown;
        let mut seen = HashSet::new();
        for one in ranked {
            let task_id = one.waiter.agent.task_id;
            if !seen.insert(task_id.clone()) {
                continue;
            }
            let touched = (self.ledger).write(None, move |writing| touch_task(writing, &task_id));
            if let Err(error) = touched.await {
                tracing::debug!(error = %error, "A waiting task's card was not read again");
            }
        }
        Ok(true)
    }

    fn said(&self) -> std::sync::MutexGuard<'_, String> {
        self.said.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
