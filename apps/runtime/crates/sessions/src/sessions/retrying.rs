//! Try again (`tryAgain`, packages/runtime/src/sessions/sessions.ts): what a thread's last turn said goes again where the
//! turn failed, what waits after a lost connection is let go, and a thread whose agent is gone, or never started, gets one.
//!
//! What the person said goes again only at their own word: tried again by anything else, it is held for them.

use std::collections::HashSet;
use std::sync::Arc;

use althar_kit::errors::ErrorCode;
use althar_record::rusqlite::Connection;
use althar_record::{Cause, Writing, set};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError};
use futures_util::FutureExt as _;

use super::errors::{STOPPED_STARTING, SessionError, SessionFailed};
use super::running::{Held, Running};
use super::sending::{input_fact, release_held};
use super::service::Sessions;
use super::starting::{Starts, held_for_person};
use super::{Asked, Core};
use crate::retries::{LastTurn, THEIRS, failed_start_of, last_turn, retries_nothing_of_theirs};

/// What there is to try again on a thread.
struct Retry {
    last: Option<LastTurn>,
    /// The state of its last session, or, where none was ever recorded, what its first start failed on.
    session: Result<String, Option<Asked>>,
    /// The agent of either.
    agent_id: String,
}

impl Retry {
    fn read(connection: &Connection, thread_id: &str) -> Result<Self, ReadError> {
        let session = "SELECT state, agent_id FROM provider_sessions WHERE thread_id = ?1 ORDER BY started_at DESC, rowid DESC LIMIT 1";
        let session: Option<(String, String)> = first(connection, session, [thread_id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
        let last = last_turn(connection, thread_id)?;
        if let Some((state, agent_id)) = session {
            return Ok(Self {
                last,
                session: Ok(state),
                agent_id,
            });
        }
        let started = failed_start_of(connection, thread_id)?.map(|on| Asked {
            thread_id: thread_id.to_owned(),
            agent_id: on.agent_id,
            model: on.model,
            effort: on.effort,
            account_id: None,
        });
        let agent_id = (started.as_ref()).map_or_else(String::new, |on| on.agent_id.clone());
        Ok(Self {
            last,
            session: Err(started),
            agent_id,
        })
    }

    fn last_is(&self, states: &[&str]) -> bool {
        (self.last.as_ref()).is_some_and(|last| states.contains(&last.state.as_str()))
    }

    /// Whether there is anything to try again, with what runs on the thread now.
    fn is_ready(&self, running: Option<&Running>) -> bool {
        let session = match &self.session {
            Err(started) => return started.is_some() && running.is_none(),
            Ok(session) => session,
        };
        let now = running.map(Running::now);
        session != "starting"
            && (now.as_ref()).is_none_or(|now| !now.stopping && now.turn.is_none())
            && !self.last_is(&["pending", "delivered"])
            && (self.last_is(&["failed"])
                || (now.as_ref()).is_none_or(|now| now.held == Some(Held::Recovery)))
    }
}

/// What of a failed turn's went back in line.
struct Requeued {
    /// Whether any of it did.
    any: bool,
    /// What is held for the person, by id.
    held: Vec<String>,
}

/// What a failed turn said, put back in line, but for what waits already or was taken back; what of it is held for the
/// person, where it isn't they who try again. None where another turn was asked for since: what it said may be in that one.
fn requeue(
    writing: &Writing<'_>,
    thread_id: &str,
    failed: &str,
    person: &str,
    by_person: bool,
) -> Result<Option<Requeued>, ActError> {
    let said: Option<Vec<(String, String, bool)>> = writing.read(|connection| {
        let still = last_turn(connection, thread_id)?
            .is_some_and(|last| last.id == failed && last.state == "failed");
        if !still {
            return Ok::<_, ActError>(None);
        }
        let said = format!(
            "SELECT i.id, i.project_id, {THEIRS} FROM turn_delivery_inputs di
            JOIN user_inputs i ON i.id = di.user_input_id JOIN actors a ON a.id = i.author_actor_id
            WHERE di.delivery_id = ?1 AND i.state NOT IN ('queued', 'withdrawn')"
        );
        let said = rows(connection, &said, [failed], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        });
        Ok(Some(said?))
    })?;
    let Some(said) = said else {
        return Ok(None);
    };
    let (any, mut held) = (!said.is_empty(), Vec::new());
    for (id, project_id, theirs) in said {
        let mut changed = set!("user_inputs"; "state" => "queued".to_owned());
        if theirs && !by_person {
            changed = set!("user_inputs"; "state" => "queued".to_owned(), "held_for_person" => 1);
            held.push(id.clone());
        }
        let revision = writing.change(&id, &changed)?;
        let kind = "user_input.requeued";
        input_fact(writing, &project_id, &id, revision, kind, (person, None))?;
    }
    Ok(Some(Requeued { any, held }))
}

impl Core {
    /// Writes what Try again lets go or puts back in line, unless the thread was stopped since it was pressed (`since`): the
    /// stop holds for all that waits, so nothing waits on after it that it didn't hold.
    async fn unless_stopped<T: Send + 'static>(
        &self,
        (thread_id, agent_id, since): (&str, &str, u64),
        write: impl FnOnce(&Writing<'_>) -> Result<T, ActError> + Send + 'static,
    ) -> Result<T, SessionError> {
        let (calls, thread) = (self.calls.clone(), thread_id.to_owned());
        let written = self.ledger.write(None, move |writing| {
            if calls.stops(&thread) != since {
                return Ok::<_, ActError>(None);
            }
            write(writing).map(Some)
        });
        (written.await?).ok_or_else(|| SessionFailed::stopped(agent_id, STOPPED_STARTING).into())
    }

    async fn retry_of(&self, thread_id: &str) -> Result<Retry, ReadError> {
        let thread = thread_id.to_owned();
        let read = self.reads.run(Lane::Interactive, move |connection| {
            Retry::read(connection, &thread)
        });
        read.await
    }

    /// Whether what Try again would go on from failed: its last turn, its last start, or a connection lost before a turn. A
    /// session that is only over, as where the person stopped it or its work was done, is theirs alone to try again.
    async fn has_failed(&self, thread_id: &str) -> Result<bool, ReadError> {
        let retry = self.retry_of(thread_id).await?;
        let running = self.on(thread_id);
        if !retry.is_ready(running.as_deref()) {
            return Ok(false);
        }
        let recovers = running.is_some_and(|on| on.now().held == Some(Held::Recovery));
        if recovers || retry.last_is(&["failed"]) {
            return Ok(true);
        }
        let thread = thread_id.to_owned();
        let started = self.reads.run(Lane::Interactive, move |connection| {
            failed_start_of(connection, &thread)
        });
        Ok(started.await?.is_some_and(|started| started.stands))
    }

    async fn try_again(
        self: &Arc<Self>,
        thread_id: &str,
        (by_person, only_failed): (bool, bool),
        since: u64,
    ) -> Result<bool, SessionError> {
        if only_failed && !self.has_failed(thread_id).await? {
            return Ok(false);
        }
        let retry = self.retry_of(thread_id).await?;
        let running = self.on(thread_id);
        if !retry.is_ready(running.as_deref()) {
            return Ok(false);
        }
        let agent_id = retry.agent_id.clone();
        let pressed = (thread_id, agent_id.as_str(), since);
        // The person's own Try again lets go what was held for them, before anything starts; anyone else's leaves it aside.
        let (thread, person) = (thread_id.to_owned(), self.instance.person_id.clone());
        let aside: Vec<String> = if by_person {
            let released = move |writing: &Writing<'_>| release_held(writing, &thread, &person);
            self.unless_stopped(pressed, released).await?;
            Vec::new()
        } else {
            let held = move |connection: &Connection| held_for_person(connection, &thread);
            self.reads.run(Lane::Interactive, held).await?
        };
        if let Err(Some(asked)) = retry.session {
            let starts = Starts {
                asked,
                since,
                ..Starts::default()
            };
            self.start(starts).await?;
            return Ok(true);
        }
        let set_aside = |ids: Vec<String>| {
            Some(ids.into_iter().collect::<HashSet<_>>()).filter(|ids| !ids.is_empty())
        };
        // A stop with nothing to stop, before it, calls off no turn of it.
        if let Some(running) = &running {
            running.now().stop_next = None;
        }
        if let Some(running) = running.filter(|on| on.now().held == Some(Held::Recovery)) {
            let mut now = running.now();
            now.blocked = set_aside(aside);
            now.held = None;
            now.broke_on = None;
            drop(now);
            running.wake.offer(());
            return Ok(true);
        }
        // A lost session that did nothing: another starts, from the thread's record. One cut short goes on; after one that was
        // done, a chat waits for what is asked next.
        let goes_on = retry.last.as_ref().is_some_and(LastTurn::goes_on);
        let Some(failed) = retry.last.filter(|last| last.state == "failed") else {
            let last = self.start_last(thread_id, None, None, goes_on, since);
            return last.boxed().await;
        };
        let (thread, person) = (thread_id.to_owned(), self.instance.person_id.clone());
        let requeued = self.unless_stopped(pressed, move |writing| {
            requeue(writing, &thread, &failed.id, &person, by_person)
        });
        let Some(Requeued { any, held }) = requeued.await? else {
            return Ok(false);
        };
        // Back in the queue, it asks for itself, and for nothing if it is taken back from there: only a request that came with
        // the brief is the brief's to ask again.
        let brief_asks = goes_on && !any;
        let Some(running) = self.on(thread_id).filter(|on| !on.now().stopping) else {
            let last = self.start_last(thread_id, None, None, brief_asks, since);
            return last.boxed().await;
        };
        let mut now = running.now();
        now.blocked = set_aside(aside.into_iter().chain(held).collect());
        now.held = None;
        now.broke_on = None;
        if now.retry_brief.is_some() {
            now.brief = now.retry_brief.clone();
        }
        // Asked to go on, as `start_last` is above: a chat's session that waited for the person's words waits no longer.
        if let Some(brief) = now.brief.as_mut().filter(|_| brief_asks) {
            brief.waits_for_words = false;
        }
        drop(now);
        running.wake.offer(());
        Ok(true)
    }
}

impl Sessions {
    /// Tries again what failed on a thread; false where there is nothing to. By work of its own, as a start is.
    pub async fn try_again(&self, thread_id: &str, by_person: bool) -> Result<bool, SessionError> {
        self.tried(thread_id, (by_person, false)).await
    }

    /// The same for a tool, only where something failed (`has_failed`): a session that is only over, as one the person
    /// stopped, stays so.
    pub async fn try_failed_again(
        &self,
        thread_id: &str,
        by_person: bool,
    ) -> Result<bool, SessionError> {
        self.tried(thread_id, (by_person, true)).await
    }

    async fn tried(&self, thread_id: &str, how: (bool, bool)) -> Result<bool, SessionError> {
        let (core, thread) = (self.0.clone(), thread_id.to_owned());
        // Asked for here, as a start is: a stop that comes before it starts anything calls it off.
        let (call, since) = self.0.calls.asked(thread_id);
        let trying = Cause::carried(async move {
            let _call = call;
            core.try_again(&thread, how, since).await
        });
        let name = "Sessions.tryAgain";
        let trying = (self.0.background).fork(name, &self.0.closing, trying);
        let closed = || Err(ActError::from(ErrorCode::NoSession).into());
        trying.join().await.done().unwrap_or_else(closed)
    }

    /// Whether a thread's last turn, or a start that never made a session, can be tried again.
    pub async fn retryable(&self, thread_id: &str) -> Result<bool, ReadError> {
        let retry = self.0.retry_of(thread_id).await?;
        Ok(retry.is_ready(self.0.on(thread_id).as_deref()))
    }

    /// Whether there is something that failed to try again: its last turn, its last start, or a connection lost before a turn.
    pub async fn has_failed(&self, thread_id: &str) -> Result<bool, ReadError> {
        self.0.has_failed(thread_id).await
    }

    /// Whether trying a thread again sends nothing the person said: only a failed turn with none of theirs in it, or
    /// waiting. What goes again at a press counts as their word, which a socket hasn't.
    pub async fn retries_nothing_of_theirs(&self, thread_id: &str) -> Result<bool, ReadError> {
        let thread = thread_id.to_owned();
        let read = self.0.reads.run(Lane::Interactive, move |connection| {
            retries_nothing_of_theirs(connection, &thread)
        });
        read.await
    }
}
