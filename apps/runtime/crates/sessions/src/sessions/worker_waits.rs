//! What a lead's start waits for where its task runs on a worker (`waitForWorker`, `startOn` and what a start keeps while it
//! waits, packages/runtime/src/sessions/sessions.ts): the worker connected again, done updating or done with another run,
//! waited for outside the thread's lock, so a stop or an abandon goes through meanwhile; or its turn on a worker at its number,
//! which Busy gives it (`AroundTurns::start_gate`), with the agent it was asked for kept until then.

use std::sync::Arc;
use std::time::Duration;

use althar_kit::errors::ErrorCode;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Writing, fields, sql};
use althar_rt_place::workers::opening::{repositories_of, worker_of};
use althar_rt_place::workers::waiting::{Hold, hold_on};
use althar_rt_place::worktrees::on_disk;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::worker_wait::{
    WaitWords, WorkerHeld, WorkerHold, WorkerHolder, away_words, hold_words,
};
use althar_rt_store::{ActError, Lane, ReadError};
use althar_rt_workers::execution::{At as There, Execution, Reserved};
use althar_rt_workers::placement::called;
use futures_util::FutureExt as _;

use super::Core;
use super::calls::StartCall;
use super::errors::{SessionError, SessionFailed};
use super::loading::not_abandoned;
use super::ports::HeldBy;
use super::starting::{Asked, Starts};
use crate::worker_wait::say_waiting;

/// What a start called off as it waits says.
const STOPPED_WAITING: &str = "Stopped while it waited for its worker.";

/// What a start that waits for its worker in Up next answers, in place of its session's id.
pub(super) const WAITS: &str = "";

/// What one from what its thread kept answers, having started nothing, where the agent the person asked for changed after it
/// read it: it reads again. Never a session's id.
pub(super) const PICK_CHANGED: &str = "pick-changed";

/// How a start waits for its worker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkerWait {
    pub every: Duration,
    /// How long one that isn't connected is waited for: ten of its rounds of trying again, which carry a reboot of a few
    /// minutes. Away for longer, it is off, or can't reach the workspace.
    pub away: Duration,
    /// How long it waits before the thread says so.
    pub say_after: Duration,
}

impl Default for WorkerWait {
    fn default() -> Self {
        Self {
            every: Duration::from_secs(2),
            away: Duration::from_secs(10 * 30),
            say_after: Duration::from_secs(3),
        }
    }
}

/// A lead's thread whose task runs on a worker, as its start waits for that.
#[derive(Clone)]
struct Awaited {
    project_id: String,
    task_id: String,
    worker_id: String,
    /// The task's folder, by its id, and its worktree here.
    folder: Option<(String, String)>,
}

fn awaited(
    connection: &Connection,
    device_id: &str,
    thread_id: &str,
) -> Result<Option<Awaited>, ReadError> {
    let thread: Option<(String, String)> = first(
        connection,
        "SELECT task_id, project_id FROM threads WHERE id = ?1 AND kind = 'task'",
        [thread_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let Some((task_id, project_id)) = thread else {
        return Ok(None);
    };
    let Some(worker_id) = worker_of(connection, &task_id)? else {
        return Ok(None);
    };
    let mut ours = repositories_of(connection, device_id, &task_id)?.into_iter();
    Ok(Some(Awaited {
        project_id,
        task_id,
        worker_id,
        folder: ours.next().map(|one| (one.folder_id, one.worktree)),
    }))
}

/// Where a start that waits for its worker keeps the agent it was asked for, by its thread.
fn asked_key(thread_id: &str) -> String {
    format!("lead.waits:{thread_id}")
}

/// What a start that waits kept: when, and the agent it was asked for, as written. It changes whenever either does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct KeptAsk {
    pub at: String,
    value: String,
}

impl KeptAsk {
    /// The agent it was asked for.
    pub fn asked(&self, thread_id: &str) -> Option<Asked> {
        let said: serde_json::Value = serde_json::from_str(&self.value).ok()?;
        let of = |name: &str| said[name].as_str().map(str::to_owned);
        Some(Asked {
            thread_id: thread_id.to_owned(),
            agent_id: of("agentId")?,
            model: of("model"),
            effort: of("effort"),
            account_id: of("accountId"),
        })
    }
}

/// What a thread's start kept as it waited; none where none does.
pub(super) fn kept_ask(
    connection: &Connection,
    thread_id: &str,
) -> Result<Option<KeptAsk>, ReadError> {
    let kept = "SELECT value, updated_at FROM settings WHERE key = ?1";
    first(connection, kept, [asked_key(thread_id)], |row| {
        Ok(KeptAsk {
            value: row.get(0)?,
            at: row.get(1)?,
        })
    })
}

fn keep_ask(writing: &Writing<'_>, asked: &Asked) -> Result<(), ActError> {
    let value = fields! {
        "agentId" => asked.agent_id.clone(),
        "model" if asked.model.clone(),
        "effort" if asked.effort.clone(),
        "accountId" if asked.account_id.clone(),
    };
    writing.run(
        sql!(
            "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
              ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at"
        ),
        (
            asked_key(&asked.thread_id),
            value.text(),
            writing.timestamp()?,
        ),
    )?;
    Ok(())
}

/// Lets go of what was kept: all of it, or only what was read.
fn drop_ask(
    writing: &Writing<'_>,
    thread_id: &str,
    only: Option<&KeptAsk>,
) -> Result<(), ActError> {
    let key = asked_key(thread_id);
    match only {
        None => writing.run(sql!("DELETE FROM settings WHERE key = ?1"), [key])?,
        Some(kept) => writing.run(
            sql!("DELETE FROM settings WHERE key = ?1 AND updated_at = ?2 AND value = ?3"),
            (key, &kept.at, &kept.value),
        )?,
    };
    Ok(())
}

/// Whether the thread's last notice says it waits for this worker, in these words.
fn says_it(
    connection: &Connection,
    thread_id: &str,
    worker_id: &str,
    title: &str,
) -> Result<bool, ReadError> {
    let last: Option<(Option<String>, Option<String>)> = first(
        connection,
        "SELECT json_extract(content, '$.title') AS title, json_extract(content, '$.waitsForWorker') AS waits FROM thread_items
        WHERE thread_id = ?1 AND kind = 'notice' ORDER BY sequence DESC LIMIT 1",
        [thread_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(last.is_some_and(|(said, waits)| {
        waits.as_deref() == Some(worker_id) && said.as_deref() == Some(title)
    }))
}

fn at_thread(project_id: &str, thread_id: &str) -> At {
    At {
        project_id: project_id.to_owned(),
        thread_id: thread_id.to_owned(),
        session_id: None,
        delivery_id: None,
    }
}

/// What the thread says its lead waits for on its worker, by the worker's name and the task that holds it, where it is known.
/// It reads the disk.
fn wait_words(
    execution: &Execution,
    project_id: &str,
    worker_id: &str,
    hold: &WorkerHold,
    holder: Option<&WorkerHolder>,
) -> WaitWords {
    let held = execution.held(worker_id).map(|held| WorkerHeld {
        agents: u32::try_from(held.agents).unwrap_or(u32::MAX),
        commands: u32::try_from(held.commands).unwrap_or(u32::MAX),
    });
    let name = called(execution, project_id, worker_id);
    hold_words(&name, hold, holder, held)
}

impl Core {
    /// A lead's start, once its worker can take it. Turned away only because another run took the worker first, it waits again:
    /// here, as Busy let it start already and would only let it start again.
    pub(super) async fn start_on(self: &Arc<Self>, starts: Starts) -> Result<String, SessionError> {
        let mut to_gate = true;
        loop {
            let reserved = self.wait_for_worker(&starts, to_gate).await?;
            // Boxed, as each hand a start passes through would hold it whole on its thread's stack.
            let started = self.start_locked(starts.clone()).boxed().await;
            drop(reserved);
            match started {
                Err(SessionError::Failed(failed)) if failed.worker_taken => to_gate = false,
                started => return started,
            }
        }
    }

    /// The person's own start, going on behind who asked where it waits for its worker: one that fails before it made a session is
    /// said in the thread, in `words`.
    pub(super) async fn starts_aside(
        self: &Arc<Self>,
        starts: &Starts,
        words: impl FnOnce(&SessionError) -> String,
    ) -> Result<String, SessionError> {
        let started = self.start(starts.clone()).await;
        if let Err(error) = &started {
            // Any refusal of a thread that is there is said; that one runs there already is none.
            let running = matches!(error, SessionError::Act(ActError::Refused(code)) if **code == ErrorCode::SessionRunning);
            if !starts.recorded.is_open() && !running && !error.is_quit() {
                self.say_unstarted(&starts.asked, words(error)).await;
            }
            if starts.recorded.is_open() || starts.waiting.is_open() {
                let thread = &starts.asked.thread_id;
                tracing::warn!(%error, thread, "A start that waited for its worker did not start");
            }
        }
        started
    }

    /// Waits, before a lead's start takes its thread's lock, while its worker can't take it, and then holds the worker for the
    /// task's folder until the start is under way there, so another start can't take it in between. What holds it: another
    /// task's run, which the thread names; a run of its own it hasn't said has stopped; or a worker not connected, for a while.
    /// Nothing waits where the run holding it is this thread's own live session's, as another agent takes the thread over. A
    /// stop calls the wait off, and an abandoned task's ends it.
    async fn wait_for_worker(
        &self,
        starts: &Starts,
        to_gate: bool,
    ) -> Result<Option<Reserved>, SessionError> {
        let Some(on) = &self.workers else {
            return Ok(None);
        };
        let thread_id = &starts.asked.thread_id;
        let (device, thread) = (self.instance.device_id.clone(), thread_id.clone());
        let read = self.reads.run(Lane::Interactive, move |connection| {
            awaited(connection, &device, &thread)
        });
        let Some(awaited) = read.await? else {
            return Ok(None);
        };
        let execution = &on.openings.execution;
        let call = self.calls.waits(thread_id, starts.since);
        let clock = self.background.clock();
        let (waits, since) = (self.times.worker_wait, clock.now_millis());
        let mut said = None;
        loop {
            self.goes_on_waiting(starts, &call).await?;
            let one = (execution.clone(), awaited.clone());
            let hold = on_disk(move || {
                let (execution, awaited) = one;
                let folder = awaited.folder.as_ref().map(|(id, _)| id.as_str());
                hold_on(&execution, &awaited.project_id, &awaited.worker_id, folder)
            });
            let hold = hold.await.flatten();
            let waited = u64::try_from(clock.now_millis() - since).unwrap_or_default();
            let waited = Duration::from_millis(waited);
            match hold {
                None => {
                    let Some((folder_id, _)) = &awaited.folder else {
                        return Ok(None);
                    };
                    let reserved = execution.reserve(&awaited.worker_id, folder_id);
                    if reserved.is_some() {
                        return Ok(reserved);
                    }
                }
                Some(hold) => {
                    let waiting = Waiting {
                        starts,
                        awaited: &awaited,
                        waited,
                        to_gate,
                    };
                    if self
                        .held_goes_on(execution, waiting, hold, &mut said)
                        .await?
                    {
                        return Ok(None);
                    }
                }
            }
            let sleeps = async {
                match &starts.looping {
                    Some(looping) => looping.outside(looping.sleep(waits.every)).await,
                    None => clock.sleep(waits.every).await,
                }
            };
            tokio::select! {
                () = sleeps => {}
                () = call.off() => {}
            }
        }
    }

    /// Fails where a start that waits is called off, or its task is abandoned.
    async fn goes_on_waiting(&self, starts: &Starts, call: &StartCall) -> Result<(), SessionError> {
        let agent_id = &starts.asked.agent_id;
        if call.is_quit() {
            return Err(call.failure(agent_id, STOPPED_WAITING).into());
        }
        if call.is_off() {
            return Err(SessionFailed::stopped(agent_id, STOPPED_WAITING).into());
        }
        let thread = starts.asked.thread_id.clone();
        let read = self.reads.run(Lane::Interactive, move |connection| {
            Ok::<_, ReadError>(not_abandoned(connection, &thread))
        });
        Ok(read.await??)
    }

    /// Whether a start goes on though something holds its worker, as what does is its own, or its to wait for in Up next. It
    /// waits here otherwise: what an older worker runs that no lead here holds any more is stopped, and the thread says who
    /// holds it once that has lasted a moment. Away for longer than a reconnect takes, the start gives up, saying why and where
    /// to see more.
    async fn held_goes_on(
        &self,
        execution: &Execution,
        waiting: Waiting<'_>,
        hold: Hold,
        said: &mut Option<String>,
    ) -> Result<bool, SessionError> {
        let Waiting {
            starts,
            awaited,
            waited,
            to_gate,
        } = waiting;
        let thread_id = starts.asked.thread_id.as_str();
        let (project_id, worker_id) = (awaited.project_id.as_str(), awaited.worker_id.as_str());
        if let WorkerHold::Away { never } = hold.hold
            && waited >= self.times.worker_wait.away
        {
            let (own, project, worker) = (
                execution.clone(),
                project_id.to_owned(),
                worker_id.to_owned(),
            );
            let name = on_disk(move || called(&own, &project, &worker)).await;
            let words = away_words(&name.unwrap_or_default(), never);
            return Err(SessionFailed::said(&starts.asked.agent_id, words).into());
        }
        let holder: Option<(String, String)> = match hold.folder_id {
            None => None,
            Some(folder) => {
                let read = move |connection: &Connection| {
                    let of = "SELECT t.id, t.title FROM folders w JOIN tasks t ON t.id = w.task_id WHERE w.id = ?1";
                    first(connection, of, [folder], |row| {
                        Ok((row.get(0)?, row.get(1)?))
                    })
                };
                self.reads.run(Lane::Interactive, read).await?
            }
        };
        let holder = holder.map(|(task, title)| match task == awaited.task_id {
            true => WorkerHolder::Own,
            false => WorkerHolder::Other(title),
        });
        // Its own task's folder, open there for its live session or a command the person ran: the start joins it.
        if holder == Some(WorkerHolder::Own) {
            let open = awaited.folder.as_ref().is_some_and(|(_, worktree)| {
                execution.holds_open(There {
                    worker_id,
                    project_id,
                    worktree,
                })
            });
            if open || self.on(thread_id).is_some() {
                return Ok(true);
            }
        }
        let is_busy = hold.hold == WorkerHold::Busy;
        // Another task's run, where Busy gates starts: the lead waits for it in Up next, not here.
        let another = matches!(holder, Some(WorkerHolder::Other(_)));
        if to_gate && self.around.gates_starts() && is_busy && another {
            return Ok(true);
        }
        starts.waiting.open();
        // Held by a run no lead here holds any more: the worker is asked to stop it, and confirms it, or reconciles it.
        if is_busy && execution.settle(worker_id) {
            tracing::info!(
                thread = thread_id,
                worker = worker_id,
                "Stopping a worker run no lead holds"
            );
        }
        if waited >= self.times.worker_wait.say_after {
            let (own, kind) = (execution.clone(), hold.hold);
            let of = (project_id.to_owned(), worker_id.to_owned());
            let words = on_disk(move || wait_words(&own, &of.0, &of.1, &kind, holder.as_ref()));
            let words = words
                .await
                .filter(|words| said.as_ref() != Some(&words.title));
            if let Some(words) = words {
                *said = Some(words.title.clone());
                tracing::info!(
                    thread = thread_id,
                    worker = worker_id,
                    "Waiting for the worker"
                );
                let (at, worker) = (at_thread(project_id, thread_id), worker_id.to_owned());
                let kept = self.ledger.write(None, move |writing| {
                    say_waiting(writing, &at, &worker, words)
                });
                kept.await?;
            }
        }
        Ok(false)
    }

    /// Whether a task's lead starts now, as Busy says: what lets its worker go for others once the start ends; or, where the
    /// worker runs others, what the start answers, the agent it was asked for kept for when it may, and the thread saying so.
    /// Under the thread's lock.
    pub(super) async fn passes_gate(
        &self,
        starts: &Starts,
        task_id: &str,
        project_id: &str,
        call: &StartCall,
    ) -> Result<Result<super::ports::Place, &'static str>, SessionError> {
        let thread_id = starts.asked.thread_id.as_str();
        // Asked for another agent since what was kept was read, as the window does while it waits: read again, under this lock,
        // so what was asked last starts.
        if let Some(seen) = &starts.again
            && self.kept(thread_id).await? != *seen
        {
            return Ok(Err(PICK_CHANGED));
        }
        let gate = self.around.start_gate(task_id, thread_id).await;
        // Stopped as it was let through, it keeps nothing to start later either.
        call.still_wanted(&starts.asked.agent_id)?;
        match gate {
            Err(held) => {
                if starts.again.is_none() {
                    let asked = starts.asked.clone();
                    let kept = (self.ledger).write(None, move |writing| keep_ask(writing, &asked));
                    kept.await?;
                }
                self.say_held_by(thread_id, project_id, held).await?;
                Ok(Err(WAITS))
            }
            Ok(place) => {
                // Only what this start takes up goes: asked for now, it is the newest; started again, what it read.
                let only = starts.again.clone();
                if only != Some(None) {
                    let thread = thread_id.to_owned();
                    let dropped = self.ledger.write(None, move |writing| {
                        drop_ask(writing, &thread, only.flatten().as_ref())
                    });
                    dropped.await?;
                }
                Ok(Ok(place))
            }
        }
    }

    /// Whether a thread's task runs on a worker: its lead's start there may wait for it.
    pub(super) async fn is_on_worker(&self, thread_id: &str) -> Result<bool, ReadError> {
        let (device, thread) = (self.instance.device_id.clone(), thread_id.to_owned());
        let read = self.reads.run(Lane::Interactive, move |connection| {
            awaited(connection, &device, &thread)
        });
        Ok(self.workers.is_some() && read.await?.is_some())
    }

    /// What the thread's start kept as it waited.
    pub(super) async fn kept(&self, thread_id: &str) -> Result<Option<KeptAsk>, ReadError> {
        let thread = thread_id.to_owned();
        let read = (self.reads).run(Lane::Interactive, move |connection| {
            kept_ask(connection, &thread)
        });
        read.await
    }

    /// Says in the thread that its lead waits for its worker, which others hold: once for as long as it waits, so its message
    /// isn't unsent.
    async fn say_held_by(
        &self,
        thread_id: &str,
        project_id: &str,
        held: HeldBy,
    ) -> Result<(), SessionError> {
        let Some(on) = &self.workers else {
            return Ok(());
        };
        let HeldBy {
            worker_id,
            task_id,
            hold,
        } = held;
        let read = self.reads.run(Lane::Interactive, move |connection| {
            let title = "SELECT title FROM tasks WHERE id = ?1";
            first(connection, title, [task_id], |row| row.get(0))
        });
        let holder = read.await?.map(WorkerHolder::Other);
        let (execution, project, worker) = (
            on.openings.execution.clone(),
            project_id.to_owned(),
            worker_id.clone(),
        );
        let words =
            on_disk(move || wait_words(&execution, &project, &worker, &hold, holder.as_ref()));
        let Some(words) = words.await else {
            return Ok(());
        };
        let at = at_thread(project_id, thread_id);
        let said = self.ledger.write(None, move |writing| {
            let is_said = writing.read(|connection| {
                says_it(connection, &at.thread_id, &worker_id, &words.title).map_err(ActError::from)
            })?;
            if !is_said {
                say_waiting(writing, &at, &worker_id, words)?;
            }
            Ok::<_, ActError>(())
        });
        Ok(said.await?)
    }

    /// Calls off a lead's start that waits for its worker in Up next, as a stop does a wait for it: what it was asked for goes,
    /// it waits no more, and the thread says it was stopped, so what waited shows as unsent. Whether one waited.
    pub(super) async fn call_off_held(&self, thread_id: &str) -> Result<bool, ActError> {
        if self.on(thread_id).is_some() {
            return Ok(false);
        }
        let agents = self.agents.clone();
        let thread = thread_id.to_owned();
        let called_off = self.ledger.write(None, move |writing| {
            let read = writing.read(|connection| {
                let row: Option<(String, String, Option<String>)> = first(
                    connection,
                    "SELECT project_id, task_id, waits_for_place FROM threads WHERE id = ?1 AND kind = 'task'",
                    [&thread],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )?;
                let Some((project_id, task_id, waits)) = row else {
                    return Ok::<_, ActError>(None);
                };
                let asked = kept_ask(connection, &thread)?.and_then(|kept| kept.asked(&thread));
                if asked.is_none() && (waits.is_none() || worker_of(connection, &task_id)?.is_none())
                {
                    return Ok(None);
                }
                let last = "SELECT agent_id FROM provider_sessions WHERE thread_id = ?1 ORDER BY started_at DESC, rowid DESC LIMIT 1";
                let asked = match asked {
                    Some(asked) => Some(asked),
                    None => first(connection, last, [&thread], |row| {
                        Ok(Asked {
                            agent_id: row.get(0)?,
                            ..Asked::default()
                        })
                    })?,
                };
                Ok(Some((project_id, asked)))
            })?;
            let Some((project_id, asked)) = read else {
                return Ok(false);
            };
            drop_ask(writing, &thread, None)?;
            writing.run(
                sql!("UPDATE threads SET waits_for_place = NULL WHERE id = ?1"),
                [&thread],
            )?;
            let Some(asked) = asked else {
                return Ok(true);
            };
            let name = agents.agent(&asked.agent_id);
            let name = name.map_or_else(|_| asked.agent_id.clone(), |agent| agent.name.clone());
            let content = althar_rt_store::content! { Notice;
                "source" => "runtime",
                "severity" => "error",
                "title" => format!("{name} couldn't start."),
                "description" => STOPPED_WAITING,
                "startFailed" => fields! {
                    "agentId" => asked.agent_id,
                    "model" => asked.model.map_or(Json::Null, Json::from),
                    "effort" => asked.effort.map_or(Json::Null, Json::from),
                },
            };
            add_item(writing, &at_thread(&project_id, &thread), &content)?;
            Ok::<_, ActError>(true)
        });
        called_off.await
    }
}

/// A start that waits, as it looks at what holds its worker.
struct Waiting<'a> {
    starts: &'a Starts,
    awaited: &'a Awaited,
    waited: Duration,
    to_gate: bool,
}
