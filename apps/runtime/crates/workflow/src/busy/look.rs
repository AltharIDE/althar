//! What waits for a place, looked at whenever something may have freed one, and every few seconds while anything does (`look`,
//! packages/runtime/src/workflow/busy/busy.ts): what stands first starts while there are places, what the person did whether or
//! not there is one, and what waits on an agent at work already. The cards of what still waits are read again as what they
//! say of it changes.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use althar_kit::background::{Background, Scope};
use althar_record::sql;
use althar_rt_read::Connection;
use althar_rt_read::standing::line::at_work::is_chatting;
use althar_rt_read::standing::line::minding::{Minds, Standings};
use althar_rt_read::standing::line::on_workers::seats;
use althar_rt_read::standing::line::queue::{self, Order, Ranked, Waiter, Waits};
use althar_rt_read::standing::line::{Agent, Places};
use althar_rt_store::cards::touch_task;
use althar_rt_store::live::{Live, LiveEvent};
use althar_rt_store::{ActError, Lane, ReadError};

use super::Inner;
use super::mind::Hold;
use super::room::{Taken, automated, small_of, task_of, up_to};

/// How often the queue is looked at while anything waits.
const EVERY: Duration = Duration::from_secs(5);

/// Something that waited, with its place.
struct Start {
    waiter: Waiter,
    place: Place,
    /// Where the person put its task in Up next no longer stands.
    unplaced: bool,
}

/// Who a place is for.
enum Place {
    /// A session with a turn to give, by its id, which it is kept for already.
    Kept(String),
    /// What starts with it.
    Held(Hold),
}

/// What a look came to.
struct Looked {
    starts: Vec<Start>,
    /// The tasks of what still waits, one for each of it.
    left: Vec<String>,
    /// What their cards say of it.
    shown: String,
    /// The finished tasks an older worker that something waits for is still held by.
    lets_go: Vec<String>,
}

/// An agent as what is shown of it tells it apart: its lead by the task, its reviewer apart, and each of its helpers apart.
fn key_of(agent: &Agent) -> String {
    match (&agent.helper, agent.review) {
        (Some(helper), _) => format!("{} helper {helper}", agent.task_id),
        (None, true) => format!("{} review", agent.task_id),
        (None, false) => agent.task_id.clone(),
    }
}

impl Inner {
    pub(super) fn looks(self: &Arc<Self>, background: &Background, scope: &Scope) {
        let inner = self.clone();
        background.run("Busy.look", scope, move |looping| async move {
            let wakes = inner.mind.wakes.clone();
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
    }

    /// Follows what frees a place: a turn or a session, what one left running, a call for the person, and the computer coming
    /// back online.
    pub(super) fn hears(self: &Arc<Self>, background: &Background, scope: &Scope, live: &Live) {
        self.mind.connectivity().wakes(self.mind.wakes.clone());
        let (inner, events) = (self.clone(), live.listen());
        background.run("Busy.heard", scope, move |looping| async move {
            let each = |event| {
                inner.heard(&event);
                std::future::ready(None::<()>)
            };
            looping.stream(&events, each).await;
        });
    }

    fn heard(&self, event: &LiveEvent) {
        match event {
            LiveEvent::Background {
                thread_id,
                background,
            } => {
                // Nothing left running: whatever it leaves running next starts afresh, counted until it has been quiet.
                if background.iter().all(|left| left.ended.is_some()) {
                    self.mind.kept().sampled.remove(thread_id);
                }
                // What a task keeps a place by is on the cards of those that wait: read them again.
                self.says_again();
            }
            LiveEvent::SessionStarted { .. }
            | LiveEvent::TurnStarted(_)
            | LiveEvent::TurnEnded(_)
            | LiveEvent::AttentionNeeded(_)
            | LiveEvent::AttentionClosed(_) => {}
            _ => return,
        }
        self.mind.wake();
    }

    /// The cards of what waits are read again at the next look, whatever changed.
    pub(super) fn says_again(&self) {
        self.said().clear();
    }

    fn said(&self) -> std::sync::MutexGuard<'_, String> {
        self.said.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts what may, and has the cards of the rest read again where what they say changed: whether anything still waits.
    async fn look(self: &Arc<Self>) -> Result<bool, ActError> {
        let inner = self.clone();
        let read = self
            .reads
            .run(Lane::Background, move |connection| inner.decide(connection));
        let Some(looked) = read.await? else {
            return Ok(false);
        };
        for start in looked.starts {
            self.starts_now(start).await?;
        }
        for task_id in looked.lets_go {
            self.lets_worker_go(task_id);
        }
        let waits = !looked.left.is_empty();
        if *self.said() == looked.shown {
            return Ok(waits);
        }
        *self.said() = looked.shown;
        let mut seen = HashSet::new();
        for task_id in looked.left {
            if seen.insert(task_id.clone()) {
                self.touch(&task_id).await;
            }
        }
        Ok(waits)
    }

    /// Decides which of what waits has a place now; none where nothing waits.
    fn decide(&self, connection: &Connection) -> Result<Option<Looked>, ReadError> {
        let _deciding = self.mind.decide();
        // Before the store is read: a hold let go of since is of what is written in it by now.
        let on_their_way = self.mind.on_their_way();
        let all = queue::waiters(connection, &*self.mind, None)?;
        if all.is_empty() {
            let mut kept = self.mind.kept();
            kept.held_back.clear();
            kept.for_worker.clear();
            kept.anyway.clear();
            return Ok(None);
        }
        let places = Places::read(connection, self.machine, &self.minding, on_their_way)?;
        let Standings { owed, mut anyway } = self.mind.standings();
        // Started anyway, and no longer waiting: nothing of it stands as the person's any more.
        anyway.retain(|task| all.iter().any(|one| one.agent.task_id == *task));
        self.mind.kept().anyway.clone_from(&anyway);
        let standings = Standings { owed, anyway };
        let ranked = queue::rank(connection, &places.asides, &standings, all)?;
        self.gives(connection, &places, &standings, &ranked)
            .map(Some)
    }

    fn gives(
        &self,
        connection: &Connection,
        places: &Places,
        standings: &Standings,
        ranked: &[Ranked],
    ) -> Result<Looked, ReadError> {
        let automated = automated(connection)?;
        let most = places.capacity.count;
        let mut taken = Taken::of(places, self.mind.claims());
        taken.place(connection, ranked.iter().map(|one| &one.waiter.agent))?;
        // What the workspace's workers run, read only where something waits for one.
        let asks = |one: &Ranked| taken.worker_of(&one.waiter.agent).is_some();
        let seats = match ranked.iter().any(asks) {
            true => {
                let asking: Vec<&str> = ranked.iter().map(task_of).collect();
                seats(connection, &self.minding, &asking)?
            }
            false => HashMap::new(),
        };
        // Which of what waits is planned small, read only where every place of the number may be taken.
        let small = match (taken.here() + ranked.len()) as i64 > most {
            true => small_of(connection, ranked.iter().map(task_of))?,
            false => HashSet::new(),
        };
        let mut kept = self.mind.kept();
        for task_id in kept.lent.clone() {
            taken.lent_out(&mut kept, &task_id);
        }
        let (mut starts, mut left) = (Vec::new(), Vec::new());
        // The tasks whose place kept by what they left running is taken in this look: by one of their work only.
        let mut went_on: HashSet<&str> = HashSet::new();
        let mut held = HashMap::new();
        let mut held_in_order = Vec::new();
        let mut for_worker: HashMap<String, String> = HashMap::new();
        let mut for_worker_in_order = Vec::new();
        for one in ranked {
            let (agent, order) = (&one.waiter.agent, one.order);
            let task_id = agent.task_id.as_str();
            // On its way already: it is counted, and not started twice.
            if kept.is_on_its_way(agent) {
                continue;
            }
            if one.waiter.waits == Waits::Turn {
                let waits = kept.turn(&one.waiter.id).map(|turn| &turn.session_id);
                match (&one.waiter.session_id, waits) {
                    // It ended since the queue was read, and its turn went with it: that is no agent a restart left.
                    (Some(_), None) => continue,
                    // Another came on the thread since: its turn is looked at next.
                    (its, waits) if its.as_ref() != waits => {
                        left.push(task_id.to_owned());
                        continue;
                    }
                    _ => {}
                }
            }
            let lends = taken.lent_out(&mut kept, task_id);
            let has = taken.has_place(&kept, agent);
            // Offline, only what the person did starts, and what follows on for an agent at work. Of a task's helpers, so many
            // at most, however many places are free.
            let waits_anyway =
                (!places.online && order != Order::Person) || taken.helpers_full(agent);
            if !self.mind.gives() || !self.starters.starts(&one.waiter) || (!has && waits_anyway) {
                left.push(task_id.to_owned());
                continue;
            }
            let own = match went_on.contains(task_id) {
                true => None,
                false => taken.kept_place(agent).cloned(),
            };
            // Lent while nothing was at work, the place it kept isn't its own to go on in at once.
            let keeps = own.is_some() && !lends;
            // Owed its task's place where it runs, which its agent has freed since: it takes that one, though others hold every one.
            let worker = taken.worker_of(agent).map(str::to_owned);
            let owes = (standings.owed.get(task_id)).is_some_and(|owed| owed.contains(&worker));
            let back = owes && !taken.holds(task_id);
            let room = up_to(most, agent, &small);
            // On the worker its plan placed it on, it takes none of the places here: only that worker having no room keeps it
            // waiting, its own number, never this computer's number, memory or CPU.
            let (busy, here) = match &worker {
                Some(_) => (0, 0),
                None => (taken.beside_agents() as i64, taken.here() as i64),
            };
            let is_live = one.waiter.session_id.is_some();
            let is_full = match &worker {
                Some(worker) => taken.is_worker_taken(worker, agent, &seats, is_live),
                None => busy >= room,
            };
            let automations_full = taken.automations_full(order, &automated);
            // Its task's own place, kept or owed, is no new one: an automation's run takes it beyond how many may be at work. What
            // the person did never waits for a place here, but waits for its worker to have room, as anything does.
            let waits = match order {
                Order::Person => worker.is_some() && is_full,
                _ => !keeps && !back && (is_full || automations_full),
            };
            if !has && waits {
                if let Some(worker) = worker {
                    if is_full {
                        for_worker_in_order.push(format!("{task_id},{worker}"));
                        for_worker.insert(task_id.to_owned(), worker);
                    }
                }
                // Kept out only by the number lowered for now: one of the places beyond it, as the person's number has them.
                else if let Some(why) = places.capacity.why
                    && !automations_full
                    && here + (held.len() as i64) < up_to(places.configured, agent, &small)
                    && !held.contains_key(task_id)
                {
                    held.insert(task_id.to_owned(), why);
                    held_in_order.push(format!("{task_id},{}", why.as_str()));
                }
                left.push(task_id.to_owned());
                continue;
            }
            // A new place here with no agent at work, where what was left running fills every one it may have: those are lent to it.
            let is_new = order != Order::Person && !keeps && !back;
            let filled = worker.is_none() && is_new && busy == 0 && here >= room;
            if let Some(own) = own {
                taken.at.remove(&own);
                taken.left.remove(&own);
                went_on.insert(task_id);
            }
            if !has && order != Order::Person {
                taken.lend(&mut kept, task_id, filled);
            }
            kept.owed.remove(task_id);
            if !is_chatting(agent, &places.asides) {
                taken.at.insert(agent.clone());
            }
            taken.left.remove(agent);
            // Started anyway, it has its place: what of it waits next stands where it would.
            let started = kept.anyway.remove(task_id);
            let place = match &one.waiter.session_id {
                Some(session_id) => {
                    kept.gives(&one.waiter.id, session_id.clone(), agent.clone());
                    Place::Kept(session_id.clone())
                }
                None => Place::Held(self.mind.hold_in(&mut kept, agent)),
            };
            starts.push(Start {
                waiter: Waiter {
                    worker,
                    ..one.waiter.clone()
                },
                place,
                unplaced: one.placed || started,
            });
        }
        // What waits while another agent of its task holds a place has that place first once it frees; nothing else is owed.
        // It is owed where its agent held it: here, or on its worker.
        let its = |task: &String| {
            let holders = places.holders.iter();
            let its = holders.filter(|one| one.agent.task_id == *task);
            its.map(|one| one.worker_id.clone()).collect()
        };
        let owed = left.iter().filter(|task| taken.holds(task));
        kept.owed = owed.map(|task| (task.clone(), its(task))).collect();
        kept.held_back = held;
        // An older release held only by a finished task's session, nothing of it at work there: that session lets the worker go.
        // One that runs tasks side by side is never held by a session at rest.
        let mut lets_go: Vec<String> = Vec::new();
        for worker in for_worker.values() {
            let holds = seats.get(worker).and_then(|seat| seat.holds.clone());
            let Some(task_id) = holds.flatten() else {
                continue;
            };
            let is_idle = !taken
                .at
                .iter()
                .any(|agent| taken.worker_of(agent) == Some(worker));
            if is_idle && !taken.holds(&task_id) && kept.releasing.insert(task_id.clone()) {
                lets_go.push(task_id);
            }
        }
        kept.for_worker = for_worker;
        let mut holders: Vec<String> = (places.holders.iter())
            .map(|one| {
                let thread = one.thread_id.as_deref().unwrap_or_default();
                format!("{} {} {thread}", key_of(&one.agent), one.reason.as_str())
            })
            .collect();
        holders.sort();
        let waiting: Vec<String> = ranked.iter().map(|one| key_of(&one.waiter.agent)).collect();
        let shown = format!(
            "{} {} {} {most}/{} {} {}",
            held_in_order.join(","),
            for_worker_in_order.join(","),
            holders.join(","),
            places.configured,
            places.online,
            waiting.join(",")
        );
        Ok(Looked {
            starts,
            left,
            shown,
            lets_go,
        })
    }

    /// Starts what has its place now: it waits no more, on its thread or in Up next.
    async fn starts_now(self: &Arc<Self>, start: Start) -> Result<(), ActError> {
        let Start {
            waiter,
            place,
            unplaced,
        } = start;
        let (task, thread) = (waiter.agent.task_id.clone(), waiter.id.clone());
        let gives = match &place {
            Place::Kept(session_id) => Some((session_id.clone(), self.mind.clone())),
            Place::Held(_) => None,
        };
        if unplaced || gives.is_some() {
            let written = self.ledger.write(None, move |writing| {
                if unplaced {
                    unplace(writing, &task)?;
                }
                let Some((session_id, mind)) = gives else {
                    return Ok::<_, ActError>(());
                };
                // Gone meanwhile, or begun: whoever took the place from it says what its thread waits for.
                if mind.kept().is_given(&thread, &session_id) {
                    writing.run(
                        sql!("UPDATE threads SET waits_for_place = NULL WHERE id = ?1"),
                        [&thread],
                    )?;
                }
                touch_task(writing, &task)
            });
            // It has its place whatever became of that, which is written again as it takes it.
            if let Err(error) = written.await {
                tracing::warn!(error = %error, "Could not keep that work waits no more for its place");
            }
        }
        let Place::Held(place) = place else {
            self.mind.agents().wake(&waiter.id);
            return Ok(());
        };
        let Some((background, scope)) = self.begun.get() else {
            return Ok(());
        };
        let starting = match self.starters.of(waiter.waits).and_then(|one| one.get()) {
            Some(starts) => starts.start(waiter, place),
            None => {
                let inner = self.clone();
                Box::pin(async move {
                    // One whose agent didn't start says why in its thread.
                    if let Err(error) = inner.starts_last(&waiter.id, place).await {
                        tracing::warn!(error = %error, "The agent whose turn waited could not start");
                    }
                    Ok(())
                })
            }
        };
        background.fork("Busy.start", scope, async move {
            if let Err(error) = starting.await {
                tracing::warn!(error = %error, "Work that waited for a place could not start");
            }
        });
        Ok(())
    }
}

/// A task at work, or gone from Up next: where the person put it there no longer stands.
pub(super) fn unplace(writing: &althar_record::Writing<'_>, task_id: &str) -> Result<(), ActError> {
    writing.run(
        sql!("UPDATE tasks SET line_at = NULL WHERE id = ?1 AND line_at IS NOT NULL"),
        [task_id],
    )?;
    Ok(())
}
