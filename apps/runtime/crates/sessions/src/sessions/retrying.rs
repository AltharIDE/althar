//! Try again (`tryAgain`, packages/runtime/src/sessions/sessions.ts): what a thread's last turn said goes again where the
//! turn failed, what waits after a lost connection is let go, and a thread whose agent is gone, or never started, gets one.
//!
//! What the person said goes again only at their own word: tried again by anything else, it is held for them.

use std::collections::HashSet;
use std::sync::Arc;

use althar_kit::errors::ErrorCode;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Cause, Writing, set};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError};
use futures_util::FutureExt as _;

use super::errors::SessionError;
use super::running::Held;
use super::sending::{input_fact, release_held};
use super::service::Sessions;
use super::starting::{Starts, held_for_person};
use super::{Asked, Core};

/// The person's own words: said from their window, or from a paired device.
const THEIRS: &str = "(a.kind = 'person' AND i.sender_kind IN ('window', 'paired_device'))";

/// A thread's last turn, as it was asked for.
struct Last {
    id: String,
    state: String,
}

/// What there is to try again on a thread.
struct Retry {
    last: Option<Last>,
    /// The state of its last session, or, where none was ever recorded, what its first start failed on.
    session: Result<String, Option<Asked>>,
}

fn last_of(connection: &Connection, thread_id: &str) -> Result<Option<Last>, ReadError> {
    let last = "SELECT id, state FROM turn_deliveries WHERE thread_id = ?1 ORDER BY requested_at DESC, rowid DESC LIMIT 1";
    first(connection, last, [thread_id], |row| {
        Ok(Last {
            id: row.get(0)?,
            state: row.get(1)?,
        })
    })
}

/// What the thread's last start that failed was started on, as its notice says.
fn failed_start_of(connection: &Connection, thread_id: &str) -> Result<Option<Asked>, ReadError> {
    let said = "SELECT json_extract(content, '$.startFailed') FROM thread_items
        WHERE thread_id = ?1 AND kind = 'notice' AND json_extract(content, '$.startFailed') IS NOT NULL
        ORDER BY sequence DESC LIMIT 1";
    let said: Option<String> = first(connection, said, [thread_id], |row| row.get(0))?;
    let Some(started) = said.and_then(|said| Json::parse(&said).ok()) else {
        return Ok(None);
    };
    let of = |name: &str| started.text_of(name).map(str::to_owned);
    Ok(of("agentId").map(|agent_id| Asked {
        thread_id: thread_id.to_owned(),
        agent_id,
        model: of("model"),
        effort: of("effort"),
        account_id: None,
    }))
}

impl Retry {
    fn read(connection: &Connection, thread_id: &str) -> Result<Self, ReadError> {
        let session = "SELECT state FROM provider_sessions WHERE thread_id = ?1 ORDER BY started_at DESC, rowid DESC LIMIT 1";
        let session: Option<String> = first(connection, session, [thread_id], |row| row.get(0))?;
        Ok(Self {
            last: last_of(connection, thread_id)?,
            session: match session {
                Some(state) => Ok(state),
                None => Err(failed_start_of(connection, thread_id)?),
            },
        })
    }

    fn last_is(&self, states: &[&str]) -> bool {
        (self.last.as_ref()).is_some_and(|last| states.contains(&last.state.as_str()))
    }
}

/// What a failed turn said, put back in line, but for what waits already or was taken back; what of it is held for the
/// person, where it isn't they who try again. None where another turn was asked for since: what it said may be in that one.
fn requeue(
    writing: &Writing<'_>,
    thread_id: &str,
    failed: &str,
    person: &str,
    by_person: bool,
) -> Result<Option<Vec<String>>, ActError> {
    let said: Option<Vec<(String, String, bool)>> = writing.read(|connection| {
        let still = last_of(connection, thread_id)?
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
    let mut held = Vec::new();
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
    Ok(Some(held))
}

impl Core {
    async fn try_again(
        self: &Arc<Self>,
        thread_id: &str,
        by_person: bool,
        since: u64,
    ) -> Result<bool, SessionError> {
        let thread = thread_id.to_owned();
        let read = self.reads.run(Lane::Interactive, move |connection| {
            Retry::read(connection, &thread)
        });
        let retry = read.await?;
        let running = self.on(thread_id);
        let ready = match &retry.session {
            Err(started) => started.is_some() && running.is_none(),
            Ok(session) => {
                let now = running.as_ref().map(|running| running.now());
                session != "starting"
                    && (now.as_ref()).is_none_or(|now| !now.stopping && now.turn.is_none())
                    && !retry.last_is(&["pending", "delivered"])
                    && (retry.last_is(&["failed"])
                        || (now.as_ref()).is_none_or(|now| now.held == Some(Held::Recovery)))
            }
        };
        if !ready {
            return Ok(false);
        }
        // The person's own Try again lets go what was held for them, before anything starts; anyone else's leaves it aside.
        let (thread, person) = (thread_id.to_owned(), self.instance.person_id.clone());
        let aside: Vec<String> = if by_person {
            let released = move |writing: &Writing<'_>| release_held(writing, &thread, &person);
            self.ledger.write(None, released).await?;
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
        // A lost session that did nothing: another starts, from the thread's record.
        let Some(failed) = retry.last.filter(|last| last.state == "failed") else {
            let last = self.start_last(thread_id, None, None, since);
            return last.boxed().await;
        };
        let (thread, person) = (thread_id.to_owned(), self.instance.person_id.clone());
        let requeued = self.ledger.write(None, move |writing| {
            requeue(writing, &thread, &failed.id, &person, by_person)
        });
        let Some(held) = requeued.await? else {
            return Ok(false);
        };
        let Some(running) = self.on(thread_id).filter(|on| !on.now().stopping) else {
            let last = self.start_last(thread_id, None, None, since);
            return last.boxed().await;
        };
        let mut now = running.now();
        now.blocked = set_aside(aside.into_iter().chain(held).collect());
        now.held = None;
        now.broke_on = None;
        if now.retry_brief.is_some() {
            now.brief = now.retry_brief.clone();
        }
        drop(now);
        running.wake.offer(());
        Ok(true)
    }
}

impl Sessions {
    /// Tries again what failed on a thread; false where there is nothing to. By work of its own, as a start is.
    pub async fn try_again(&self, thread_id: &str, by_person: bool) -> Result<bool, SessionError> {
        let (core, thread) = (self.0.clone(), thread_id.to_owned());
        // Asked for here, as a start is: a stop that comes before it starts anything calls it off.
        let (call, since) = self.0.calls.asked(thread_id);
        let trying = Cause::carried(async move {
            let _call = call;
            core.try_again(&thread, by_person, since).await
        });
        let name = "Sessions.tryAgain";
        let trying = (self.0.background).fork(name, &self.0.closing, trying);
        let closed = || Err(ActError::from(ErrorCode::NoSession).into());
        trying.join().await.done().unwrap_or_else(closed)
    }

    /// Whether trying a thread again sends nothing the person said: only a failed turn with none of theirs in it, or
    /// waiting. What goes again at a press counts as their word, which a socket hasn't.
    pub async fn retries_nothing_of_theirs(&self, thread_id: &str) -> Result<bool, ReadError> {
        let thread = thread_id.to_owned();
        let read = self.0.reads.run(Lane::Interactive, move |connection| {
            let failed = last_of(connection, &thread)?.filter(|last| last.state == "failed");
            let Some(last) = failed else {
                return Ok(false);
            };
            let theirs = format!(
                "SELECT 1 FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id
                WHERE i.thread_id = ?1 AND {THEIRS} AND (i.state = 'queued'
                  OR i.id IN (SELECT user_input_id FROM turn_delivery_inputs WHERE delivery_id = ?2)) LIMIT 1"
            );
            let theirs: Option<i64> =
                first(connection, &theirs, [&thread, &last.id], |row| row.get(0))?;
            Ok(theirs.is_none())
        });
        read.await
    }
}
