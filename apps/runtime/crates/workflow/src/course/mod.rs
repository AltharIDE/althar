//! A task's course as the person steers it (packages/runtime/src/workflow/tasks/tasks.ts; docs/architecture/05): settled as
//! Done, abandoned, opened again, put on Scratch or on the board. Its worktree and branch stay where they are as it settles,
//! until its folder's wait is up (`folders`); opening it again puts back one that went.
//!
//! Its agents, and what it launched, are the sessions' and launches' to stop ([`Going`]), told once the record says so.
//! Until they have, the task counts as stopping, so the checkout of one that worked Local stays its own ([`Course::stopping`]).

mod done;
pub(crate) mod letting_go;
mod putting_away;
mod reopening;
pub(crate) mod shelves;
mod stopping;
mod written_to;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_domain::{AggregateType, TaskState};
use althar_kit::background::KeyedLock;
use althar_kit::errors::{ErrorCode, TaskRefusal};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::Move;
use althar_record::states::tasks::move_task;
use althar_record::{Cause, Envelope, Fact, Ledger, Writing, fields, set};
use althar_rt_place::going::Going;
use althar_rt_place::setups::Setups;
use althar_rt_place::worktrees::bring_back::Folders;
use althar_rt_place::worktrees::local::Local;
use althar_rt_read::Queries;
use althar_rt_read::standing::built_nothing;
use althar_rt_store::cards::touch_card;
use althar_rt_store::follow_ups::FollowUps;
use althar_rt_store::reads::first;
use althar_rt_store::replied::replied_at;
use althar_rt_store::{ActError, Instance, Lane, Live, ReadError};

use crate::changes::ship::kept::KeptShips;
use crate::tasks::see;
use letting_go::{LettingGo, Why, release_holds};
pub(crate) use putting_away::quiet_chat;
pub use shelves::shelve;

/// What a task's course is steered with.
pub struct Parts {
    pub ledger: Ledger,
    pub queries: Queries,
    pub instance: Instance,
    pub local: Arc<Local>,
    pub folders: Arc<Folders>,
    pub setups: Setups,
    pub going: Arc<dyn Going>,
    /// What follows once an aside is made a task: its lead, waiting only for that, carries on.
    pub follow_ups: FollowUps,
    pub live: Live,
    /// The Ships leads asked for in their turns, let go of as their task is stopped.
    pub kept_ships: KeptShips,
}

/// The tasks' courses.
pub struct Course {
    ledger: Ledger,
    queries: Queries,
    instance: Instance,
    local: Arc<Local>,
    folders: Arc<Folders>,
    setups: Setups,
    going: Arc<dyn Going>,
    follow_ups: FollowUps,
    live: Live,
    kept_ships: KeptShips,
    /// A task's course changes one at a time, through stopping its agents and starting them.
    turns: KeyedLock,
    /// The tasks being settled now, each as often as it is.
    stopping: Arc<Mutex<HashMap<String, usize>>>,
}

/// A task that counts as stopping while this is held.
#[must_use]
pub struct Stopping {
    task_id: String,
    all: Arc<Mutex<HashMap<String, usize>>>,
}

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Drop for Stopping {
    fn drop(&mut self) {
        let mut all = held(&self.all);
        if let Some(times) = all.get_mut(&self.task_id) {
            *times -= 1;
            if *times == 0 {
                all.remove(&self.task_id);
            }
        }
    }
}

/// Who a command's writes are by: the press they are part of, where it asked for more than this.
fn cause_of(said: &Envelope) -> Cause {
    Cause::answered().unwrap_or_else(|| Cause {
        actor_id: said.actor_id.clone(),
        command_id: Some(said.command_id.clone()),
    })
}

/// A task as the store has it: whose it is, and where it stands.
struct Stands {
    project_id: String,
    state: TaskState,
}

fn stands(connection: &Connection, task_id: &str) -> Result<Option<Stands>, ReadError> {
    let found: Option<(String, String)> = first(
        connection,
        "SELECT project_id, state FROM tasks WHERE id = ?1",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    found
        .map(|(project_id, word)| {
            let state = TaskState::from_word(&word)
                .ok_or_else(|| ReadError::unreadable("a task’s state", &word))?;
            Ok(Stands { project_id, state })
        })
        .transpose()
}

/// A task there is, as it stands.
fn standing(connection: &Connection, task_id: &str) -> Result<Stands, ReadError> {
    stands(connection, task_id)?.ok_or_else(|| ReadError::not_found("task", task_id))
}

fn refused(why: TaskRefusal) -> ActError {
    ErrorCode::TaskRefused { why }.into()
}

/// Says what became of a task, in its record.
fn record(
    writing: &Writing<'_>,
    said: &Envelope,
    (project_id, task_id, revision): (&str, &str, i64),
    kind: &'static str,
    payload: Json,
) -> Result<(), ActError> {
    writing.record(&Fact {
        project_id: Some(project_id),
        aggregate_type: AggregateType::Task,
        aggregate_id: task_id,
        revision,
        kind,
        payload,
        actor_id: &said.actor_id,
        command_id: Some(&said.command_id),
    })?;
    Ok(())
}

/// Whose Done it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Done {
    /// The person's press, from their window or any client of theirs: an aside is cleared by it as it stands.
    Clears,
    /// An agent's, which waits for what waits on the person.
    Waits,
}

/// How a press of Done came out.
enum Marked {
    /// Settled before, in Needs you for a reply the person hadn't read, which Done says they have; or nothing at all.
    Settled(bool),
    /// Settled now: whose project it is.
    Now(String),
    /// Done wouldn't settle it as it stands.
    NotAsItStands,
}

impl Course {
    pub fn new(parts: Parts) -> Self {
        Self {
            ledger: parts.ledger,
            queries: parts.queries,
            instance: parts.instance,
            local: parts.local,
            folders: parts.folders,
            setups: parts.setups,
            going: parts.going,
            follow_ups: parts.follow_ups,
            live: parts.live,
            kept_ships: parts.kept_ships,
            turns: KeyedLock::new(),
            stopping: Arc::default(),
        }
    }

    /// Does something of a task's course one at a time with its stopping and its settling.
    pub async fn in_turn<T>(&self, task_id: &str, work: impl Future<Output = T>) -> T {
        self.turns.with_lock(task_id, work).await
    }

    /// The tasks whose settling is asked for or under way here, and those with something of theirs still at work: what a
    /// settled Local task holds, its checkout, is its own until then.
    pub fn stopping(&self) -> HashSet<String> {
        let mut all = self.going.at_work();
        all.extend(held(&self.stopping).keys().cloned());
        all
    }

    /// Counts a task as stopping while what this gives is held.
    pub fn counted(&self, task_id: &str) -> Stopping {
        *held(&self.stopping).entry(task_id.to_owned()).or_default() += 1;
        Stopping {
            task_id: task_id.to_owned(),
            all: self.stopping.clone(),
        }
    }

    /// Settles a task without its change; its worktree and branch stay. Refused for a merged one (`abandon`).
    pub async fn abandon(&self, said: Envelope, task_id: &str) -> Result<(), ActError> {
        let turn = async {
            let _stopping = self.counted(task_id);
            let (instance, id) = (self.instance.clone(), task_id.to_owned());
            let settled = self
                .ledger
                .write(Some(cause_of(&said)), move |writing| {
                    abandoned(writing, &instance, &said, &id)
                })
                .await?;
            // Its run is suspended, so no step answers an agent going: each one on it stops, and what it runs with them.
            if let Some(project_id) = settled {
                let going = self
                    .going
                    .task_settled(project_id, task_id.to_owned(), true);
                going.await;
            }
            Ok(())
        };
        self.turns.with_lock(task_id, turn).await
    }

    /// Settles a finished task that isn't a change as Done, as the person pressed it: whether it settled. An aside settles as
    /// it stands, what waits on the person withdrawn (`markDone`, with `clear`), at their press alone.
    pub async fn mark_done(
        &self,
        said: Envelope,
        task_id: &str,
        done: Done,
    ) -> Result<bool, ActError> {
        let turn = async {
            let _stopping = self.counted(task_id);
            let id = task_id.to_owned();
            // Asked of git before the store: a change whose lead built nothing has nothing to merge.
            let built = self
                .queries
                .read_afresh(Lane::Interactive, move |connection, reading| {
                    built_nothing(connection, reading, &id)
                });
            let nothing_built = built.await.unwrap_or(false);
            let (instance, id, by) = (self.instance.clone(), task_id.to_owned(), said.clone());
            let marked = self
                .ledger
                .write(Some(cause_of(&said)), move |writing| {
                    marked_done(writing, &instance, &by, &id, (nothing_built, done))
                })
                .await?;
            let (project_id, at_once) = match marked {
                Marked::Settled(settled) => return Ok(settled),
                // What it runs stops: nothing is left to stop it from. Its agents do once their turns end.
                Marked::Now(project_id) => (project_id, false),
                Marked::NotAsItStands if done == Done::Waits => return Ok(false),
                Marked::NotAsItStands => {
                    let (instance, id) = (self.instance.clone(), task_id.to_owned());
                    let cleared = self
                        .ledger
                        .write(Some(cause_of(&said)), move |writing| {
                            cleared(writing, &instance, &said, &id)
                        })
                        .await?;
                    match cleared {
                        Some(project_id) => (project_id, true),
                        None => return Ok(false),
                    }
                }
            };
            let going = self
                .going
                .task_settled(project_id, task_id.to_owned(), at_once);
            going.await;
            Ok(true)
        };
        self.turns.with_lock(task_id, turn).await
    }
}

/// Abandons a task, all that waits on it let go: its project; none where it was abandoned already.
fn abandoned(
    writing: &Writing<'_>,
    instance: &Instance,
    said: &Envelope,
    task_id: &str,
) -> Result<Option<String>, ActError> {
    let Stands { project_id, state } =
        writing.read(|connection| standing(connection, task_id).map_err(ActError::from))?;
    match state {
        TaskState::Done => return Err(refused(TaskRefusal::Merged)),
        TaskState::Abandoned => return Ok(None),
        TaskState::Draft | TaskState::Open => {}
    }
    let at = writing.timestamp()?;
    let going = LettingGo {
        writing,
        task_id,
        project_id: &project_id,
        said,
        why: Why::Abandoned,
    };
    going.go()?;
    let to = Move {
        to: TaskState::Abandoned,
        set: set!("tasks"; "settled_at" => at),
        by: "Tasks.abandon",
    };
    let revision = move_task(writing, task_id, to)?;
    let of = (project_id.as_str(), task_id, revision);
    record(
        writing,
        said,
        of,
        "task.abandoned",
        Json::Fields(Vec::new()),
    )?;
    // What waited for Ship stays on its branch: nothing holds it any more.
    release_holds(writing, instance, task_id, None)?;
    touch_card(writing, task_id)?;
    Ok(Some(project_id))
}

/// Moves a task to Done, and says so.
fn to_done(
    writing: &Writing<'_>,
    instance: &Instance,
    said: &Envelope,
    (project_id, task_id): (&str, &str),
    by: &'static str,
    payload: Json,
) -> Result<(), ActError> {
    let at = writing.timestamp()?;
    let to = Move {
        to: TaskState::Done,
        set: set!("tasks"; "settled_at" => at, "kept_at" => None::<String>),
        by,
    };
    let revision = move_task(writing, task_id, to)?;
    let of = (project_id, task_id, revision);
    record(writing, said, of, "task.done", payload)?;
    // Settled by the person, it is read: an answer of its lead's they hadn't opened doesn't bring it back to Needs you.
    see(writing, task_id)?;
    // What waited for Ship stays on its branch, settled with it: nothing holds it any more.
    release_holds(writing, instance, task_id, None)?;
    touch_card(writing, task_id)
}

fn marked_done(
    writing: &Writing<'_>,
    instance: &Instance,
    said: &Envelope,
    task_id: &str,
    (nothing_built, done): (bool, Done),
) -> Result<Marked, ActError> {
    let stands = writing.read(|connection| stands(connection, task_id).map_err(ActError::from))?;
    if stands.is_some_and(|task| task.state == TaskState::Done) {
        // Settled already, in Needs you for a reply the person hadn't read: Done says they have, and it is settled again.
        // Pressed again, nothing more happens.
        let replied =
            writing.read(|connection| replied_at(connection, task_id).map_err(ActError::from))?;
        if replied.is_none() {
            return Ok(Marked::Settled(false));
        }
        see(writing, task_id)?;
        touch_card(writing, task_id)?;
        return Ok(Marked::Settled(true));
    }
    let clears = done == Done::Clears;
    let (unbegun, ready) = writing.read(|connection| {
        let unbegun = clears && done::holds_for_checkout(connection, task_id)?;
        let ready = done::doneable(connection, task_id, nothing_built)?;
        Ok::<_, ActError>((unbegun, ready))
    })?;
    if unbegun {
        return Err(ActError::owed(
            "taking back an aside that waits for its checkout",
        ));
    }
    // An aside its lead is at work on is let go of rather than settled as it stands: Done would leave its lead to end its
    // turn, at work on it until then, its pill back over the conversation.
    let at_work =
        |ready: &done::Ready| clears && ready.shelf.as_deref() == Some("scratch") && ready.working;
    let Some(ready) = ready.filter(|ready| !at_work(ready)) else {
        return Ok(Marked::NotAsItStands);
    };
    let of = (ready.project_id.as_str(), task_id);
    let payload = fields! { "marked" => true };
    to_done(writing, instance, said, of, "Tasks.markDone", payload)?;
    Ok(Marked::Now(ready.project_id))
}

/// Clears an aside, where Done wouldn't settle it as it stands: its lead stuck or its run failed, a question, a call or a
/// plan of its waiting on the person. What waits on it is let go as an abandoned task's is, but it is settled as Done, so it
/// is found with the finished ones. Its project; none for any but an open task on Scratch.
fn cleared(
    writing: &Writing<'_>,
    instance: &Instance,
    said: &Envelope,
    task_id: &str,
) -> Result<Option<String>, ActError> {
    let aside: Option<(String, String)> = writing.read(|connection| {
        let aside = "SELECT project_id, state FROM tasks WHERE id = ?1 AND state IN ('draft', 'open') AND shelf = 'scratch'";
        first(connection, aside, [task_id], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(ActError::from)
    })?;
    let Some((project_id, state)) = aside else {
        return Ok(None);
    };
    // Cleared as it is made, before its run opens it: it opens to settle, and its run, finding it settled, never starts.
    if state == "draft" {
        let open = Move {
            to: TaskState::Open,
            set: set!("tasks";),
            by: "Tasks.clear",
        };
        move_task(writing, task_id, open)?;
    }
    let going = LettingGo {
        writing,
        task_id,
        project_id: &project_id,
        said,
        why: Why::Stopped,
    };
    going.go()?;
    let payload = fields! { "marked" => true, "cleared" => true };
    let of = (project_id.as_str(), task_id);
    to_done(writing, instance, said, of, "Tasks.clear", payload)?;
    Ok(Some(project_id))
}
