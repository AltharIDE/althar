//! What follows from a change, owed in the transaction that makes it and done by name
//! (packages/runtime/src/store/records/followUps.ts; docs/architecture/07, "Transaction and effect pattern"). It is a
//! work item, held by the launch that owes it. Once the change is all done, each reaction to it is given it as work of
//! its own by name, one at a time, in the order they came; once every reaction, and the work each handed on, is over, the
//! work item is done. A launch that stops before then leaves it owed, and the next, of either runtime, gives it again once
//! every reaction listens, saying so (`after_restart`): those go first, in the order they were owed.
//!
//! While this runtime hasn't every reaction the TypeScript has to an end ([`End::followed_by`]), it takes none such an
//! earlier launch owed, and one of its own stays owed once the reactions here have had it: doing part of what follows and
//! calling it done would lose the rest.

mod ends;

use std::any::Any;
use std::fmt::Display;
use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use althar_domain::{Timestamp, kinds};
use althar_kit::background::{Background, First, Latch, Scope, Work};
use althar_kit::js;
use althar_record::ledger::pressed;
use althar_record::rusqlite::Connection;
use althar_record::rusqlite::types::{Null, Value};
use althar_record::{Ledger, WriteError, Writing, set, sql};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use tokio::runtime::Handle;
use tokio::sync::oneshot;

pub use ends::{
    AsideMade, CallClosed, ChangeClosed, Decision, DraftAbout, DraftTold, End, EndKind, Outcome,
    PersonSaid, SessionEnd, SetAside, TurnEnd, TurnStart,
};

use crate::acts::ActError;
use crate::reads::{first, rows};
use crate::redact::redact;

/// How long a launch holds what it owes: a lease nothing reads yet, as a launch's own is never taken from it, and an
/// earlier launch's is taken at the next ([`FollowUps::resume`]).
const LEASE_MILLIS: i64 = 5 * 60_000;

/// How long what followed from an end is kept once it is done, before it is swept (`FollowUps.sweep`).
pub const KEPT_DONE: Duration = Duration::from_secs(7 * 24 * 3600);

/// How often what was done that long ago is swept.
const SWEEP_EVERY: Duration = Duration::from_secs(3600);

/// How long what an earlier launch owed a reaction may take before it is said in the log to be taking long.
pub const SLOW_AGAIN: Duration = Duration::from_secs(60);

/// How much of what went wrong a work item keeps: a line to read, not a dump of what the error held.
const KEPT: usize = 500;

/// What a work item says of an end it couldn't read, as the TypeScript says it.
const UNREADABLE: &str = "What it keeps of what ended couldn’t be read.";

fn locked<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// What follows from an end, owed: for its maker to give once the end is all done ([`FollowUps::release`]). Let go of
/// without, as where the end failed before it was said or its transaction didn't commit, the next launch gives what was
/// owed. Until either, whatever waits for the registry to settle waits for it.
#[must_use = "what is owed is given once the end is all done"]
#[derive(Debug)]
pub struct Owed {
    id: String,
    end: End,
    /// Held for what waits in `FollowUps.owed`.
    _given: oneshot::Sender<()>,
}

impl Owed {
    /// Its work item, `claimed` for as long as it is owed.
    pub fn id(&self) -> &str {
        &self.id
    }
}

/// What of a follow-up is still to end: each reaction given it, and the work each handed on. Once none is, it is done.
struct Left {
    /// Its work item; none for an end owed nothing.
    id: Option<String>,
    end: End,
    /// The reactions given it, by name; none where nothing follows from it after all. While one there is to it wasn't, it
    /// stays owed.
    given: Option<Vec<&'static str>>,
    going: Mutex<Going>,
}

struct Going {
    count: usize,
    /// What of it failed, by name and why: kept on its work item as it is done.
    failed: Vec<String>,
}

/// How a reaction is given an end.
pub struct Given {
    /// Owed by an earlier launch, which stopped before all that follows from it was done: some of it may be done already.
    pub after_restart: bool,
    left: Arc<Left>,
}

/// Work handed on once all that follows from its end is done: it would be marked done again, with what failed of it.
#[derive(Debug, thiserror::Error)]
#[error(
    "{name} was handed on once what follows {of} was done: fork it by name, not with FollowUps::later"
)]
pub struct HandedOnLate {
    name: String,
    of: &'static str,
}

/// The reactions there are to an end, by the kind of thread it is on.
type FollowedBy = fn(&End, Option<&str>) -> &'static [&'static str];

type React = Box<dyn Fn(End, Given) -> BoxFuture<'static, Result<(), String>> + Send + Sync>;

struct Reaction {
    name: &'static str,
    /// The ends it takes: it is given only those.
    of: Vec<EndKind>,
    react: React,
    /// Its module's: what it is given stops with it.
    scope: Scope,
    /// Open once the last end of this launch given it is over: the next waits for it.
    last: Mutex<Arc<Latch>>,
    /// Open once the last given again after a restart is over: the next of those waits for it, and all of this launch's
    /// for all.
    last_again: Mutex<Arc<Latch>>,
    /// Said in the log this launch that what an earlier launch owed it is taking long: it is said once.
    said_slow: AtomicBool,
}

struct Shared {
    ledger: Ledger,
    background: Background,
    scope: Scope,
    launch_id: String,
    /// The runtime's threads, which work owed on the writer's is started on.
    handle: Handle,
    followed_by: FollowedBy,
    reactions: Mutex<Vec<Arc<Reaction>>>,
    /// The runtime is quitting: nothing follows from an end any more, one a reaction not here yet follows neither.
    closed: AtomicBool,
    /// Open once what an earlier launch owed has been given again.
    resumed: Latch,
}

/// What follows from ends, by launch. Cloning it shares it.
#[derive(Clone)]
pub struct FollowUps {
    shared: Arc<Shared>,
}

/// Opens a latch as it is let go of, however the work that holds it ends.
struct Over(Arc<Latch>);

impl Drop for Over {
    fn drop(&mut self) {
        self.0.open();
    }
}

impl FollowUps {
    /// What this launch owes and what an earlier one did, its work in `scope`. It must be made within a tokio runtime.
    pub fn new(ledger: Ledger, background: Background, scope: Scope, launch_id: String) -> Self {
        Self::followed(ledger, background, scope, launch_id, End::followed_by)
    }

    /// As [`FollowUps::new`], with the reactions each end has named by `followed_by`, for a test of its own.
    #[doc(hidden)]
    pub fn followed(
        ledger: Ledger,
        background: Background,
        scope: Scope,
        launch_id: String,
        followed_by: FollowedBy,
    ) -> Self {
        let sweeping = ledger.clone();
        background.every(
            "FollowUps.sweep",
            &scope,
            SWEEP_EVERY,
            First::Interval,
            move || sweep(sweeping.clone()),
        );
        Self {
            shared: Arc::new(Shared {
                ledger,
                background,
                scope,
                launch_id,
                handle: Handle::current(),
                followed_by,
                reactions: Mutex::new(Vec::new()),
                closed: AtomicBool::new(false),
                resumed: Latch::default(),
            }),
        }
    }

    /// In the transaction that makes the end: what follows from it is owed, as a work item this launch holds.
    pub fn owe(
        &self,
        writing: &Writing<'_>,
        project_id: &str,
        end: End,
    ) -> Result<Owed, WriteError> {
        let (at, until) = held(writing)?;
        let id = writing.id::<kinds::WorkItem>()?;
        let kind = end.kind();
        writing.insert(&set!("work_items";
            "id" => id.clone(),
            "project_id" => project_id.to_owned(),
            "kind" => kind.as_str().to_owned(),
            "subject_type" => kind.subject_type().to_owned(),
            "subject_id" => end.subject_id().to_owned(),
            "payload" => end.kept().text(),
            "state" => "claimed".to_owned(),
            "claimed_by_instance_id" => self.shared.launch_id.clone(),
            "lease_expires_at" => until,
            "attempts" => 1,
            "available_at" => at.clone(),
            "created_at" => at.clone(),
            "updated_at" => at,
        ))?;
        let (given, over) = oneshot::channel::<()>();
        // This is the writer's thread, which runs nothing else: the wait is on the runtime's.
        let _on = self.shared.handle.enter();
        let Shared {
            background, scope, ..
        } = &*self.shared;
        background.fork("FollowUps.owed", scope, async move {
            // Given or let go of: either way nothing waits for it any more.
            let _ = over.await;
        });
        Ok(Owed {
            id,
            end,
            _given: given,
        })
    }

    /// Once the end is all done: each reaction that takes it is given it.
    pub fn release(&self, owed: Owed) {
        self.give(&owed.end, Some(owed.id.clone()), false);
    }

    /// What an end owed, done with nothing given: where nothing follows from it after all, as a turn's start whose turn was
    /// over before it could be said.
    pub fn forgo(&self, owed: Owed) {
        self.done(Arc::new(Left {
            id: Some(owed.id.clone()),
            end: owed.end.clone(),
            given: None,
            going: Mutex::new(Going {
                count: 0,
                failed: Vec::new(),
            }),
        }));
    }

    /// An end said with nothing owed, as where its record failed: each reaction that takes it is given it all the same. With
    /// no work item, a restart loses it.
    pub fn unowed(&self, end: &End) {
        self.give(end, None, false);
    }

    /// A reaction to every end of the kinds it takes (`of`), given each as work of its own by `name`, in `scope`, one at a
    /// time in the order given: a round of its own from the moment it is given. One that fails is logged with the follow-up
    /// and kept on its work item, so it is left to fail here rather than caught; the end is done with it as with one that
    /// went through. One stopped, as the runtime closes, leaves it owed. What an earlier launch owed goes before all of this
    /// launch's.
    pub fn after<F, Fut, E>(&self, name: &'static str, of: &[EndKind], scope: &Scope, react: F)
    where
        F: Fn(End, Given) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), E>> + Send + 'static,
        E: Display,
    {
        let react: React = Box::new(move |end, given| {
            react(end, given)
                .map(|done| done.map_err(|error| error.to_string()))
                .boxed()
        });
        let over = Arc::new(Latch::default());
        over.open();
        locked(&self.shared.reactions).push(Arc::new(Reaction {
            name,
            of: of.to_vec(),
            react,
            scope: scope.child(),
            last: Mutex::new(over.clone()),
            last_again: Mutex::new(over),
            said_slow: AtomicBool::new(false),
        }));
    }

    /// Ends every reaction, as the runtime quits: what one was at is left owed, for the next launch to give again, and nothing
    /// follows from what ends from here on. Before its agents stop, so nothing takes the stop for theirs.
    pub async fn close(&self) {
        self.shared.closed.store(true, Ordering::SeqCst);
        let reactions = std::mem::take(&mut *locked(&self.shared.reactions));
        for reaction in reactions {
            reaction.scope.close().await;
        }
    }

    /// Work a reaction hands to a task of its own, started by `name` in `scope`: what follows from the end `given` it is
    /// done once this ends too. Outside a reaction, it is a fork by name and no more ([`Background::fork`]).
    pub fn later<F, E>(
        &self,
        given: &Given,
        name: &str,
        scope: &Scope,
        work: F,
    ) -> Result<Work<()>, HandedOnLate>
    where
        F: Future<Output = Result<(), E>> + Send + 'static,
        E: Display,
    {
        {
            let mut going = locked(&given.left.going);
            if going.count == 0 {
                return Err(HandedOnLate {
                    name: name.to_owned(),
                    of: given.left.end.kind().one(),
                });
            }
            going.count += 1;
        }
        let (on, left) = (self.clone(), given.left.clone());
        let (named, after_restart) = (name.to_owned(), given.after_restart);
        let work = work.map(|done| done.map_err(|error| error.to_string()));
        // Stopped as the runtime closes, it goes no further than its await, and leaves what follows owed.
        let counted = async move {
            if let Err(why) = whole(work).await {
                on.failed(&left, &named, after_restart, &why);
            }
            on.ended(&left);
        };
        Ok(self
            .shared
            .background
            .fork(name, scope, pressed::carried(counted)))
    }

    /// At launch, once every reaction listens: what an earlier launch owed and didn't finish, given again. Until it has, and
    /// those are over for a reaction, nothing of this launch's runs for it.
    pub async fn resume(&self) {
        match self.taken().await {
            Ok(again) => {
                for (id, end) in &again {
                    self.give(end, Some(id.clone()), true);
                }
                if !again.is_empty() {
                    let ends: Vec<EndKind> = again.iter().map(|(_, end)| end.kind()).collect();
                    // Said once, so a log read after a crash says what of it was followed again.
                    tracing::info!(
                        "Given again what an earlier launch owed: {}",
                        ends::counted(&ends)
                    );
                }
            }
            Err(error) => {
                tracing::warn!(error = %error, "Could not give again what an earlier launch owed");
            }
        }
        // Given again or not, this launch's go on once it is over.
        self.shared.resumed.open();
    }

    /// What earlier launches owed and this one has every reaction to, this launch's now: one that stops before it is done
    /// leaves it to the next, which counts another attempt.
    async fn taken(&self) -> Result<Vec<(String, End)>, ActError> {
        let (on, launch_id) = (self.clone(), self.shared.launch_id.clone());
        self.shared
            .ledger
            .write(None, move |writing| {
                let of = names(&EndKind::ALL);
                let owed: Vec<(String, String, String, i64)> =
                    writing.read::<_, ActError>(|connection| {
                        let owed = rows(
                            connection,
                            "SELECT id, kind, payload, attempts FROM work_items
            WHERE kind IN (SELECT value FROM json_each(?1)) AND state = 'claimed' AND claimed_by_instance_id <> ?2
            ORDER BY created_at, rowid",
                            (&of, &launch_id),
                            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                        )?;
                        Ok(owed)
                    })?;
                let mut again = Vec::new();
                for (id, kind, payload, attempts) in owed {
                    let kind_of = EndKind::of_str(&kind);
                    let end = kind_of.and_then(|kind| End::read(kind, &payload).ok());
                    let whole = match &end {
                        Some(end) => {
                            let given = on.names_of_takers(end.kind());
                            writing.read(|connection| on.is_whole(connection, end, &given))?
                        }
                        // Whose it is can't be read: only a runtime with every reaction to its kind says so.
                        None => kind_of.is_some_and(|kind| {
                            let given = on.names_of_takers(kind);
                            kind.followed_by().iter().all(|name| given.contains(name))
                        }),
                    };
                    if !whole {
                        continue;
                    }
                    let (at, until) = held(writing)?;
                    let Some(end) = end else {
                        writing.change(&id, &set!("work_items";
                            "state" => "failed".to_owned(),
                            "claimed_by_instance_id" => Null,
                            "lease_expires_at" => Null,
                            "last_error" => UNREADABLE.to_owned(),
                            "updated_at" => at,
                        ))?;
                        tracing::warn!(followUp = id, kind, "What an earlier launch owed couldn’t be read: it is marked failed");
                        continue;
                    };
                    writing.change(&id, &set!("work_items";
                        "claimed_by_instance_id" => launch_id.clone(),
                        "lease_expires_at" => until,
                        "attempts" => attempts + 1,
                        "updated_at" => at,
                    ))?;
                    again.push((id, end));
                }
                Ok(again)
            })
            .await
    }

    /// The reactions listening now that take a kind of end.
    fn takers(&self, kind: EndKind) -> Vec<Arc<Reaction>> {
        locked(&self.shared.reactions)
            .iter()
            .filter(|reaction| reaction.of.contains(&kind) && !reaction.scope.is_closed())
            .cloned()
            .collect()
    }

    fn names_of_takers(&self, kind: EndKind) -> Vec<&'static str> {
        self.takers(kind).iter().map(|taker| taker.name).collect()
    }

    /// Whether every reaction there is to an end is one of those `given` it.
    fn is_whole(
        &self,
        connection: &Connection,
        end: &End,
        given: &[&str],
    ) -> Result<bool, ActError> {
        let of = "SELECT kind FROM threads WHERE id = ?1";
        let kind: Option<String> = first(connection, of, [end.thread_id()], |row| row.get(0))?;
        let followed_by = (self.shared.followed_by)(end, kind.as_deref());
        Ok(followed_by.iter().all(|name| given.contains(name)))
    }

    /// Gives an end to every reaction listening now that takes it.
    fn give(&self, end: &End, id: Option<String>, after_restart: bool) {
        let takers = self.takers(end.kind());
        let quits = takers.is_empty() && self.shared.closed.load(Ordering::SeqCst);
        let given = takers.iter().map(|taker| taker.name).collect();
        let left = Arc::new(Left {
            id,
            end: end.clone(),
            given: (!quits).then_some(given),
            going: Mutex::new(Going {
                count: takers.len(),
                failed: Vec::new(),
            }),
        });
        if takers.is_empty() {
            return self.done(left);
        }
        for reaction in takers {
            self.give_to(reaction, end.clone(), left.clone(), after_restart);
        }
    }

    /// Gives an end to one reaction. Given again after a restart, it waits for the one given again before it. Of this
    /// launch, it waits until those are all over, then for the one given before it. What follows from a press is from its
    /// device too ([`pressed`]).
    fn give_to(&self, reaction: Arc<Reaction>, end: End, left: Arc<Left>, after_restart: bool) {
        let over = Arc::new(Latch::default());
        let place = if after_restart {
            &reaction.last_again
        } else {
            &reaction.last
        };
        let before = std::mem::replace(&mut *locked(place), over.clone());
        let (on, taken) = (self.clone(), reaction.clone());
        let work = async move {
            let _over = Over(over);
            if !after_restart {
                on.ready(&taken).await;
            }
            before.wait().await;
            let given = Given {
                after_restart,
                left: left.clone(),
            };
            // One that panics as it is asked is caught as one that panics while it works.
            let asked = async { (taken.react)(end, given).await };
            if let Err(why) = whole(asked).await {
                on.failed(&left, taken.name, after_restart, &why);
            }
            on.ended(&left);
        };
        let _on = self.shared.handle.enter();
        self.shared
            .background
            .fork(reaction.name, &reaction.scope, pressed::carried(work));
    }

    /// Once what was given again is over for a reaction, and not before. A wait past [`SLOW_AGAIN`] is said once a launch, by
    /// the reaction's name, however many of its ends wait.
    async fn ready(&self, reaction: &Reaction) {
        self.shared.resumed.wait().await;
        let again = locked(&reaction.last_again).clone();
        let slow = self.shared.background.clock().sleep(SLOW_AGAIN);
        tokio::select! {
            biased;
            () = again.wait() => return,
            () = slow => {}
        }
        if !reaction.said_slow.swap(true, Ordering::SeqCst) {
            tracing::warn!(
                "What an earlier launch owed {} is taking long: what this launch gives it waits until it is over",
                reaction.name
            );
        }
        again.wait().await;
    }

    fn ended(&self, left: &Arc<Left>) {
        let over = {
            let mut going = locked(&left.going);
            going.count = going.count.saturating_sub(1);
            going.count == 0
        };
        if over {
            self.done(left.clone());
        }
    }

    /// A reaction, or the work it handed on, failed: said in the log with the follow-up and its thread, and kept on its work
    /// item. The end is done with it all the same, so it isn't given again.
    fn failed(&self, left: &Left, name: &str, after_restart: bool, why: &str) {
        let (said, end) = (line(why), &left.end);
        tracing::warn!(
            followUp = left.id,
            thread = end.thread_id(),
            afterRestart = after_restart.then_some(true),
            error = said,
            "Could not do what follows {} ({name})",
            end.kind().one()
        );
        locked(&left.going).failed.push(format!("{name}: {said}"));
    }

    /// Marked done, by name, as work of its own from the moment nothing of it is left, with what of it failed. One a
    /// reaction not here yet follows too stays owed.
    fn done(&self, left: Arc<Left>) {
        let Some(id) = left.id.clone() else {
            return;
        };
        let failed = locked(&left.going).failed.join("; ");
        let (on, ledger) = (self.clone(), self.shared.ledger.clone());
        let _on = self.shared.handle.enter();
        self.shared
            .background
            .fork("FollowUps.done", &self.shared.scope, async move {
                let done = ledger
                    .write(None, move |writing| {
                        if let Some(given) = &left.given
                            && !writing
                                .read(|connection| on.is_whole(connection, &left.end, given))?
                        {
                            return Ok(());
                        }
                        let failed = if failed.is_empty() {
                            Value::Null
                        } else {
                            Value::Text(failed)
                        };
                        let done = set!("work_items";
                            "state" => "done".to_owned(),
                            "claimed_by_instance_id" => Null,
                            "lease_expires_at" => Null,
                            "last_error" => failed,
                            "updated_at" => writing.timestamp()?,
                        );
                        writing.change(&id, &done)?;
                        Ok::<_, ActError>(())
                    })
                    .await;
                if let Err(error) = done {
                    tracing::warn!(error = %error, "Could not mark what followed a change done");
                }
            });
    }
}

/// The time now, and when what is held from now is held until, as columns have them.
fn held(writing: &Writing<'_>) -> Result<(String, String), WriteError> {
    let now = writing.millis();
    Ok((column(now)?, column(now.saturating_add(LEASE_MILLIS))?))
}

/// A time as a column has it.
fn column(millis: i64) -> Result<String, WriteError> {
    Ok(Timestamp::from_millis(millis)?.to_string())
}

/// These kinds' names, as a list SQL reads.
fn names(kinds: &[EndKind]) -> String {
    let names: Vec<String> = (kinds.iter())
        .map(|kind| format!("\"{}\"", kind.as_str()))
        .collect();
    format!("[{}]", names.join(","))
}

/// What followed from an end, done longer ago than it is kept, goes. Nothing owed goes, an earlier launch's neither, nor one
/// that failed as its end couldn't be read, which says what went wrong.
async fn sweep(ledger: Ledger) {
    let swept: Result<(), WriteError> = ledger
        .write(None, |writing| {
            let kept = i64::try_from(KEPT_DONE.as_millis()).unwrap_or(i64::MAX);
            writing.run(
                sql!(
                    "DELETE FROM work_items WHERE kind IN (SELECT value FROM json_each(?1)) AND state = 'done' AND updated_at < ?2"
                ),
                (
                    names(&EndKind::ALL),
                    column(writing.millis().saturating_sub(kept))?,
                ),
            )?;
            Ok(())
        })
        .await;
    if let Err(error) = swept {
        tracing::warn!(error = %error, "Could not sweep what followed changes long done");
    }
}

/// Work run to its end, why it failed where it did, by its error or a panic.
async fn whole(work: impl Future<Output = Result<(), String>>) -> Result<(), String> {
    match AssertUnwindSafe(work).catch_unwind().await {
        Ok(done) => done,
        Err(panicked) => Err(said_of(&*panicked)),
    }
}

fn said_of(panicked: &(dyn Any + Send)) -> String {
    let said = (panicked
        .downcast_ref::<&str>()
        .map(|said| (*said).to_owned()))
    .or_else(|| panicked.downcast_ref::<String>().cloned());
    said.unwrap_or_else(|| "it panicked".to_owned())
}

/// What went wrong, in a line: kept in the store, so with what looks like a credential taken out, and short.
fn line(why: &str) -> String {
    let said = redact(why);
    if js::length(&said) > KEPT {
        format!("{}…", js::slice_to(&said, KEPT - 1))
    } else {
        said
    }
}
