//! A turn's place among the agents at work (`turn` and `ended`, packages/runtime/src/workflow/busy/busy.ts). Its session asks
//! as it is about to give one; without a place it waits, on its thread and here, and is told as there is one, which is kept
//! for it until it asks again.

use std::sync::Arc;
use std::time::Duration;

use althar_kit::background::Scope;
use althar_record::{Writing, sql};
use althar_rt_read::Connection;
use althar_rt_read::standing::line::minding::Minds;
use althar_rt_read::standing::line::queue::{self, Order, Waiter, Waits};
use althar_rt_read::standing::line::{Agent, Places};
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::ports::PlaceAsked;
use althar_rt_store::follow_ups::{End, EndKind, FollowUps, Given as GivenEnd, SessionEnd};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

use super::look::unplace;
use super::mind::{Hold, Turn};
use super::room::{Ground, has_room, is_untouched};
use super::{Busy, Inner};

/// How long an agent started for the turn that waited on its thread is given to begin it, its place held meanwhile, and how
/// often that is looked at.
const BEGINS_WITHIN: Duration = Duration::from_secs(30);
const LOOKED: Duration = Duration::from_millis(100);

/// Whether the person's own words wait in the thread to be delivered: then a turn there is theirs.
pub(crate) fn person_said(connection: &Connection, thread_id: &str) -> Result<bool, ReadError> {
    let said = "SELECT 1 FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id
            WHERE i.thread_id = ?1 AND i.state = 'queued' AND a.kind = 'person' LIMIT 1";
    Ok(first(connection, said, [thread_id], |_| Ok(()))?.is_some())
}

impl Busy {
    /// The place a turn of a task's agent has now; none where it waits for one.
    pub async fn turn(&self, asked: PlaceAsked) -> Option<Hold> {
        let (inner, task) = (self.0.clone(), asked.task_id.clone());
        let agent = agent_of(&asked);
        let decided = (self.0.ledger).write(None, move |writing| inner.gives_turn(writing, &asked));
        match decided.await {
            Ok(Some(place)) => Some(place),
            Ok(None) => {
                self.0.touch(&task).await;
                self.wake();
                None
            }
            // Its words are not kept waiting for a store that can't say.
            Err(error) => {
                tracing::warn!(error = %error, "Could not ask for a place for a turn");
                Some(self.0.mind.hold(&agent))
            }
        }
    }

    /// A session has no turn to give after all: a place kept for one is let go of.
    pub fn asks_no_more(&self, thread_id: &str) {
        let given = self.0.mind.kept().given.remove(thread_id);
        drop(given.map(|given| self.0.mind.held(given.agent)));
    }

    /// Lets go of the turns a task's lead and reviewer wait for a place to give: they wait no more, and the task leaves Up
    /// next. The threads they were for; what they would have delivered is the caller's.
    pub async fn let_go(&self, task_id: &str) -> Result<Vec<String>, ActError> {
        let (inner, task) = (self.0.clone(), task_id.to_owned());
        let gone = self.0.ledger.write(None, move |writing| {
            let _deciding = inner.mind.decide();
            let mut threads: Vec<String> = writing.read(|connection| {
                let waiting =
                    "SELECT id FROM threads WHERE task_id = ?1 AND waits_for_place IS NOT NULL
                  AND coalesce(node_key, '') NOT LIKE 'helper:%'";
                let read =
                    althar_rt_store::reads::rows(connection, waiting, [&task], |row| row.get(0));
                read.map_err(ActError::from)
            })?;
            for turn in inner.mind.turns() {
                let its = turn.agent.task_id == task && turn.agent.helper.is_none();
                if its && !threads.contains(&turn.id) {
                    threads.push(turn.id);
                }
            }
            for thread in &threads {
                waits_no_more(writing, thread)?;
            }
            if !threads.is_empty() {
                unplace(writing, &task)?;
            }
            let (mind, gone) = (inner.mind.clone(), threads.clone());
            writing.once_kept(move || {
                let mut kept = mind.kept();
                for thread in &gone {
                    kept.take_turn(thread);
                }
            });
            Ok::<_, ActError>(threads)
        });
        let gone = gone.await?;
        if !gone.is_empty() {
            self.0.touch(task_id).await;
            self.wake();
        }
        Ok(gone)
    }
}

fn agent_of(asked: &PlaceAsked) -> Agent {
    Agent {
        task_id: asked.task_id.clone(),
        review: asked.review,
        helper: asked.helper.then(|| asked.thread_id.clone()),
    }
}

fn waits_no_more(writing: &Writing<'_>, thread_id: &str) -> Result<(), ActError> {
    writing.run(
        sql!("UPDATE threads SET waits_for_place = NULL WHERE id = ?1 AND waits_for_place IS NOT NULL"),
        [thread_id],
    )?;
    Ok(())
}

impl Inner {
    fn gives_turn(
        &self,
        writing: &Writing<'_>,
        asked: &PlaceAsked,
    ) -> Result<Option<Hold>, ActError> {
        let mind = &self.mind;
        let (agent, thread) = (agent_of(asked), asked.thread_id.as_str());
        let given = mind.kept().given.remove(thread);
        if let Some(given) = given.map(|given| (given.session_id, mind.held(given.agent)))
            && given.0 == asked.session_id
        {
            waits_no_more(writing, thread)?;
            return Ok(Some(given.1));
        }
        let _deciding = mind.decide();
        let on_their_way = mind.on_their_way();
        let (order, project, room) = writing.read(|connection| {
            // What the person says to an agent, or an agent they started or switched to, goes on at once; what Althar tells it
            // is the work of a task under way, or new work where nothing of its task has had an agent yet.
            let order = if asked.by_person || person_said(connection, thread)? {
                Order::Person
            } else if !asked.review && is_untouched(connection, &asked.task_id)? {
                Order::New
            } else {
                Order::Underway
            };
            let places = Places::read(connection, self.machine, &self.minding, on_their_way)?;
            let mut waiting = queue::waiters(connection, &**mind, None)?;
            waiting.retain(|one| one.agent != agent);
            let ground = Ground {
                connection,
                places: &places,
                minding: &self.minding,
                is_live: true,
                standings: mind.standings(),
                waiting,
            };
            let room = has_room(ground, &mut mind.kept(), &agent, order)?;
            let project = "SELECT project_id FROM tasks WHERE id = ?1";
            let project = first(connection, project, [&asked.task_id], |row| row.get(0))?;
            Ok::<_, ActError>((order, project.unwrap_or_default(), room))
        })?;
        if room {
            unplace(writing, &asked.task_id)?;
            waits_no_more(writing, thread)?;
            mind.kept().take_turn(thread);
            return Ok(Some(mind.hold(&agent)));
        }
        // Since when it waits, kept where it was first said: a turn asked again keeps its place in the queue.
        let now = writing.timestamp()?;
        writing.run(
            sql!(
                "UPDATE threads SET waits_for_place = coalesce(waits_for_place, ?1) WHERE id = ?2"
            ),
            [now.as_str(), thread],
        )?;
        let since: Option<String> = writing.read(|connection| {
            let since = "SELECT waits_for_place FROM threads WHERE id = ?1";
            first(connection, since, [thread], |row| row.get(0)).map_err(ActError::from)
        })?;
        let waiter = Waiter {
            waits: Waits::Turn,
            id: thread.to_owned(),
            project_id: project,
            agent,
            order,
            how: None,
            since: since.unwrap_or(now),
            session_id: Some(asked.session_id.clone()),
            worker: None,
        };
        let session_id = asked.session_id.clone();
        (mind.kept()).turn_waits(thread.to_owned(), Turn { waiter, session_id });
        Ok(None)
    }

    /// Starts the agent last on a thread again, for the turn that waited there when Althar stopped: its place is held until
    /// that turn is under way, or waits again in its own session's queue.
    pub(super) async fn starts_last(
        &self,
        thread_id: &str,
        place: Hold,
    ) -> Result<(), SessionError> {
        let _place = place;
        let agents = self.mind.agents();
        let started = agents.start_last(thread_id).await;
        if !started? {
            // No agent was ever on it to start again: nothing waits.
            let thread = thread_id.to_owned();
            let written = (self.ledger).write(None, move |writing| waits_no_more(writing, &thread));
            return Ok(written.await?);
        }
        let Some((background, _)) = self.begun.get() else {
            return Ok(());
        };
        let mut waited = Duration::ZERO;
        while waited < BEGINS_WITHIN {
            let on = agents.on_tasks().into_iter();
            let on = on.map(|on| on.session).find(|on| on.thread_id == thread_id);
            if on.is_none_or(|on| on.in_turn) || self.mind.kept().turn(thread_id).is_some() {
                return Ok(());
            }
            background.clock().sleep(LOOKED).await;
            waited += LOOKED;
        }
        Ok(())
    }

    /// A session that ended takes the turn it waited to give with it: one stopped, or gone on its own, waits no more, and its
    /// task says so; one another agent took over from asks again in the new session.
    pub(super) fn follows(self: &Arc<Self>, ends: &FollowUps, scope: &Scope) {
        let inner = self.clone();
        ends.after(
            "Busy.sessionEnded",
            &[EndKind::SessionEnded],
            scope,
            move |end, given: GivenEnd| {
                let inner = inner.clone();
                async move {
                    let End::SessionEnded(end) = end else {
                        return Ok(());
                    };
                    let ended = inner.ended(end, given.after_restart).await;
                    inner.mind.wake();
                    ended
                }
            },
        );
    }

    async fn ended(&self, end: SessionEnd, after_restart: bool) -> Result<(), ActError> {
        let superseded = end.state == "superseded";
        if after_restart {
            if superseded {
                return Ok(());
            }
            // Held only on its thread then, it is let go of there where it waited since before the session ended and no session
            // came on the thread since, so the restart doesn't start what was stopped again.
            let let_go = self.ledger.write(None, move |writing| {
                let last = writing.read(|connection| {
                    let last = "SELECT s.id, h.task_id, h.waits_for_place <= s.ended_at FROM threads h
              JOIN provider_sessions s ON s.thread_id = h.id
              WHERE h.id = ?1 AND h.waits_for_place IS NOT NULL ORDER BY s.started_at DESC, s.rowid DESC LIMIT 1";
                    first(connection, last, [&end.thread_id], |row| {
                        let waits: Option<bool> = row.get(2)?;
                        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, waits))
                    })
                    .map_err(ActError::from)
                })?;
                Ok::<_, ActError>(match last {
                    Some((session, task, Some(true))) if session == end.session_id => {
                        waits_no_more(writing, &end.thread_id)?;
                        Some(task)
                    }
                    _ => None,
                })
            });
            if let Some(task_id) = let_go.await? {
                self.touch(&task_id).await;
            }
            return Ok(());
        }
        let (waited, given) = {
            let mut kept = self.mind.kept();
            let its = |session: &str| session == end.session_id;
            let waits = kept
                .turn(&end.thread_id)
                .is_some_and(|turn| its(&turn.session_id));
            let given = kept
                .given
                .get(&end.thread_id)
                .is_some_and(|given| its(&given.session_id));
            let waited = waits.then(|| kept.take_turn(&end.thread_id)).flatten();
            (
                waited,
                given.then(|| kept.given.remove(&end.thread_id)).flatten(),
            )
        };
        // One given its place and not begun waited too, as far as its thread says until that is written.
        let task = (waited.map(|turn| turn.waiter.agent.task_id))
            .or_else(|| given.as_ref().map(|given| given.agent.task_id.clone()));
        drop(given.map(|given| self.mind.held(given.agent)));
        let Some(task) = task else {
            return Ok(());
        };
        if !superseded {
            let (thread, mind) = (end.thread_id, self.mind.clone());
            let gone = self.ledger.write(None, move |writing| {
                // One that came on the thread since, and waits, waits still.
                match mind.kept().turn(&thread) {
                    Some(_) => Ok(()),
                    None => waits_no_more(writing, &thread),
                }
            });
            gone.await?;
        }
        self.touch(&task).await;
        Ok(())
    }
}
