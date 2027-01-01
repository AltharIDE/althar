//! A session started on a thread (`startLocked` and `start`, packages/runtime/src/sessions/sessions.ts): one at a time, by
//! the thread's lock, which it holds until the session has the thread or never will. What it needs is looked at first, its
//! row is made before anything of it runs, and it is briefed whole (ADR-005) whichever session it is on the thread.

use std::collections::HashSet;
use std::panic::AssertUnwindSafe;
use std::sync::{Arc, OnceLock};

use althar_kit::background::{Latch, Loop, Work, panic_said};
use althar_kit::errors::ErrorCode;
use althar_record::rusqlite::Connection;
use althar_rt_place::agents::accounts::Account;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError};

use futures_util::FutureExt as _;

use super::activating::Taking;
use super::calls::StartCall;
use super::connecting::Connecting;
use super::errors::{STOPPED_STARTING, SessionError, SessionFailed, panicked_starting};
use super::keeping::Starting as Begins;
use super::loading::{Loaded, Loading, in_live_project, not_abandoned};
use super::ports::Picking;
use super::worker_waits::{KeptAsk, PICK_CHANGED, WAITS};
use super::{Core, locked};
use crate::briefs::opening::Opening;
use crate::goals::runnable_goal;
use crate::input::waiting::given;
use crate::never_started::Unstarted;
use crate::stand_in::StandIn;
use crate::state::thread::{Brief, ThreadContext, Why};

/// A session asked for: on what, and of whom.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    pub thread_id: String,
    pub agent_id: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub account_id: Option<String>,
}

/// A start, with why it is made.
#[derive(Clone, Default)]
pub(super) struct Starts {
    pub asked: Asked,
    /// The session of an earlier launch whose queue it carries on.
    pub recovering: Option<String>,
    /// The goal it works toward, as its number was: it starts only while that holds.
    pub goal_revision: Option<i64>,
    /// Asked to go on with a turn that was cut short: a chat's start then goes on at once.
    pub goes_on: bool,
    /// Who it stands in for, as the session it starts again after did.
    pub stands_in: Option<StandIn>,
    /// The thread's stops as it was asked for (`Calls::asked`): one counted since starts nothing.
    pub since: u64,
    /// Started again from what the thread kept, not asked for now: waiting, it keeps nothing new. Within, the agent a start that
    /// waited for its worker was asked for, as it was read.
    pub again: Option<Option<KeptAsk>>,
    /// Handed the work as another agent stopped listing its model: a stop counted since starts nothing.
    pub handed_on: bool,
    /// Its session's id, once it is recorded.
    pub made: Arc<OnceLock<String>>,
    /// Open once a session of it is recorded, or its thread says why none is: a failure is said there already.
    pub recorded: Arc<Latch>,
    /// Open once it waits for its worker, which can take long: the person isn't kept waiting with it.
    pub waiting: Arc<Latch>,
    /// The loop it goes on in behind who asked: as it waits for its worker, nothing of it is under way.
    pub looping: Option<Loop>,
}

const GOAL_CHANGED: &str = "The goal changed before the lead started.";

/// Why nothing starts on a thread whose undo a crash left between the files and the record.
pub(super) fn undo_prepared(agent_id: &str) -> SessionFailed {
    SessionFailed {
        reason: "A chat undo recovery is still prepared.".to_owned(),
        ..SessionFailed::said(
            agent_id,
            "An interrupted chat undo needs recovery. Keep or move later file edits, then retry Undo from here before starting the agent.",
        )
    }
}

/// Whether an undo of the thread's is left between its files and its record.
pub(super) fn undo_is_prepared(
    connection: &Connection,
    thread_id: &str,
) -> Result<bool, ReadError> {
    let found: Option<i64> = first(
        connection,
        "SELECT 1 FROM turn_undo_recoveries WHERE thread_id = ?1 AND state = 'prepared' LIMIT 1",
        [thread_id],
        |row| row.get(0),
    )?;
    Ok(found.is_some())
}

/// What the person said that a turn took and gave back as its service was out of reach: kept on the input, it waits for
/// their own word, whatever starts or resumes the thread.
pub(super) fn held_for_person(
    connection: &Connection,
    thread_id: &str,
) -> Result<Vec<String>, ReadError> {
    let held = "SELECT id FROM user_inputs WHERE thread_id = ?1 AND state = 'queued' AND held_for_person = 1";
    rows(connection, held, [thread_id], |row| row.get(0))
}

/// Input a turn was dispatched with already: whether its agent has it can't be known, so it is never sent again by itself.
fn dispatched(connection: &Connection, thread_id: &str) -> Result<Vec<String>, ReadError> {
    let dispatched = format!(
        "SELECT i.id FROM user_inputs i WHERE i.thread_id = ?1 AND i.state IN ('queued', 'noted') AND {}",
        given()
    );
    rows(connection, &dispatched, [thread_id], |row| row.get(0))
}

/// The account a coordinator ran on before it rested, which it wakes on where it can.
fn slept_on(
    connection: &Connection,
    thread_id: &str,
    agent_id: &str,
) -> Result<Option<String>, ReadError> {
    let found: Option<Option<String>> = first(
        connection,
        "SELECT s.account_id FROM provider_sessions s
        WHERE s.id = (SELECT id FROM provider_sessions WHERE thread_id = ?1 ORDER BY started_at DESC, rowid DESC LIMIT 1)
          AND s.agent_id = ?2
          AND EXISTS (SELECT 1 FROM record_events f WHERE f.aggregate_type = 'provider_session' AND f.aggregate_id = s.id
            AND f.type = 'provider_session.stop_requested' AND json_extract(f.payload, '$.reason') = 'idle')",
        [thread_id, agent_id],
        |row| row.get(0),
    )?;
    Ok(found.flatten())
}

/// A brief being written, once it is.
async fn written(writing: Work<Result<Opening, ReadError>>) -> Result<Opening, SessionError> {
    let written = writing.join().await.done();
    let written = written.unwrap_or_else(|| {
        Err(ReadError::unreadable(
            "a brief",
            "Althar stopped as it was written",
        ))
    });
    Ok(written?)
}

impl Core {
    /// A session started where its model runs, the thread saying where that isn't where it was asked for: its id.
    pub(super) async fn start(self: &Arc<Self>, starts: Starts) -> Result<String, SessionError> {
        self.may_run.may_run(&starts.asked.thread_id).await?;
        let (asked, said) = self.routed(starts.asked.clone(), false).await?;
        let starts = Starts { asked, ..starts };
        let session = match self.start_on(starts.clone()).await {
            Err(SessionError::Failed(failed)) => {
                let again = |moved| self.start_on(moved).boxed();
                self.elsewhere_if_gone(&starts, *failed, &again).await?
            }
            other => other?,
        };
        if let Some(said) = said
            && session != PICK_CHANGED
        {
            self.say_routed(&starts.asked.thread_id, &session, &said)
                .await?;
        }
        Ok(session)
    }

    /// Starts one once the thread's lock is free, and says so in the thread where it made a session that never took it.
    pub(super) async fn start_locked(
        self: &Arc<Self>,
        starts: Starts,
    ) -> Result<String, SessionError> {
        let starting = async {
            let mut made = None;
            let started = AssertUnwindSafe(self.starts(&starts, &mut made).boxed()).catch_unwind();
            let started = started.await.unwrap_or_else(|panicked| {
                let failed = panicked_starting(&starts.asked.agent_id, &panic_said(&*panicked));
                Err(failed.into())
            });
            if let (Err(error), Some(unstarted)) = (&started, made)
                && !error.is_quit()
            {
                self.never_started.record(unstarted, error);
            }
            started
        };
        self.locks
            .with_lock(&starts.asked.thread_id, starting)
            .await
    }

    async fn starts(
        self: &Arc<Self>,
        starts: &Starts,
        made: &mut Option<Unstarted>,
    ) -> Result<String, SessionError> {
        let Asked {
            thread_id,
            agent_id,
            ..
        } = &starts.asked;
        if starts.handed_on && self.calls.stopped_since(thread_id, starts.since) {
            return Err(SessionFailed::stopped(agent_id, STOPPED_STARTING).into());
        }
        if let Some(on) = self.on(thread_id) {
            // A call may have resumed it before the launch's recovery took the lock: that already owns the queue.
            return match starts.recovering {
                Some(_) => Ok(on.session_id.clone()),
                None => Err(ErrorCode::SessionRunning.into()),
            };
        }
        // Under way from here: its stop calls it off, whatever it waits on, and answers without this lock.
        let call = self.calls.start(thread_id, starts.since);
        call.still_wanted(agent_id)?;
        if let Some(session) = &starts.recovering
            && !self.still_waits(thread_id, session).await?
        {
            return Ok(session.clone());
        }
        self.goal_holds(starts).await?;
        let thread = thread_id.clone();
        let read = self.reads.run(Lane::Interactive, move |connection| {
            in_live_project(connection, &thread)?;
            Ok::<_, ReadError>(not_abandoned(connection, &thread))
        });
        read.await??;
        let loaded = self.load_thread(thread_id, Loading::Start).await?;
        call.still_wanted(agent_id)?;
        // A lead whose worker has no room for it waits for it: it starts there once it has, with the agent asked for now.
        let _claim = match &loaded.thread {
            ThreadContext::Task(task) if starts.recovering.is_none() => {
                let gate = self.passes_gate(starts, &task.task_id, &task.project_id, &call);
                match gate.await? {
                    Ok(claim) => Some(claim),
                    Err(answer) => {
                        if answer == WAITS {
                            starts.waiting.open();
                        }
                        return Ok(answer.to_owned());
                    }
                }
            }
            _ => None,
        };
        let thread = thread_id.clone();
        let read = self.reads.run(Lane::Interactive, move |connection| {
            undo_is_prepared(connection, &thread)
        });
        if read.await? {
            return Err(undo_prepared(agent_id).into());
        }
        let agent = self.agents.agent(agent_id)?;
        let account = self.account_for(starts, &loaded, &agent.id).await?;
        let blocked = self
            .left_aside(thread_id, starts.recovering.is_some())
            .await?;
        call.still_wanted(agent_id)?;
        // The coordinator's brief reads the project's records and its copies, and nothing of the session: it is written while
        // the agent starts, which takes longer, so the person's first words to it wait for neither twice.
        let early = matches!(loaded.thread, ThreadContext::Coordinator(_));
        let mut writing = early.then(|| self.write_brief(loaded.thread.clone(), Why::Start, false));
        let session_id = self.begin(starts, &loaded, &agent.id, &account).await?;
        let _ = starts.made.set(session_id.clone());
        starts.recorded.open();
        let connecting = Connecting {
            loaded,
            session_id: session_id.clone(),
            agent,
            account,
            model: starts.asked.model.clone(),
            effort: starts.asked.effort.clone(),
        };
        *made = Some(connecting.unstarted());
        let connected = self.connect(&connecting, &call).await?;
        // Every session starts from a brief, even the first on a task. Stopped as it is written, it isn't waited for, and the
        // session never takes the thread.
        let thread = connecting.thread();
        let writing = writing.take();
        let goes_on = starts.goes_on;
        let writing =
            writing.unwrap_or_else(|| self.write_brief(thread.clone(), Why::Start, goes_on));
        let brief = match self.brief_to_take(starts, writing, &call).await {
            Ok(brief) => brief,
            Err(error) => {
                self.discard(connected, &error.to_string(), error.is_quit())
                    .await;
                return Err(error);
            }
        };
        let taking = Taking {
            brief: Brief {
                closing: match thread {
                    ThreadContext::Reviewer(_) => "Review the change.",
                    _ => "Start on the task.",
                }
                .to_owned(),
                only_for_goal: starts.goal_revision.is_some(),
                ..Brief::from(brief)
            },
            blocked,
            ..Taking::default()
        };
        let running = self.activate(connected, taking, call).await?;
        *made = None;
        locked(&self.retired).remove(thread_id);
        Ok(running.session_id.clone())
    }

    async fn brief_to_take(
        &self,
        starts: &Starts,
        writing: Work<Result<Opening, ReadError>>,
        call: &StartCall,
    ) -> Result<Opening, SessionError> {
        let agent_id = &starts.asked.agent_id;
        let brief = call.unless_off(agent_id, written(writing)).await?;
        self.goal_holds(starts).await?;
        Ok(brief)
    }

    /// Writes what a session starts with, by work of its own.
    pub(super) fn write_brief(
        self: &Arc<Self>,
        thread: ThreadContext,
        why: Why,
        goes_on: bool,
    ) -> Work<Result<Opening, ReadError>> {
        let core = self.clone();
        let writing = async move { core.briefs.opening_brief(&thread, &why, goes_on).await };
        self.background
            .fork("Sessions.writeBrief", &self.scope, writing)
    }

    /// A session's brief, written now, for one that waits for it.
    pub(super) async fn brief_of(
        self: &Arc<Self>,
        thread: ThreadContext,
        why: Why,
        goes_on: bool,
    ) -> Result<Opening, SessionError> {
        written(self.write_brief(thread, why, goes_on)).await
    }

    /// Fails where the goal it is started for changed since.
    async fn goal_holds(&self, starts: &Starts) -> Result<(), SessionError> {
        let Some(revision) = starts.goal_revision else {
            return Ok(());
        };
        let thread = starts.asked.thread_id.clone();
        let read = self.reads.run(Lane::Interactive, move |connection| {
            runnable_goal(connection, &thread)
        });
        if read.await?.is_some_and(|goal| goal.revision == revision) {
            return Ok(());
        }
        Err(SessionFailed::said(&starts.asked.agent_id, GOAL_CHANGED).into())
    }

    async fn account_for(
        &self,
        starts: &Starts,
        loaded: &Loaded,
        agent_id: &str,
    ) -> Result<Account, ActError> {
        let asked = &starts.asked;
        let coordinator = matches!(loaded.thread, ThreadContext::Coordinator(_));
        let slept = if coordinator && asked.account_id.is_none() {
            let (thread, agent) = (asked.thread_id.clone(), agent_id.to_owned());
            let read = move |connection: &Connection| slept_on(connection, &thread, &agent);
            self.reads.run(Lane::Interactive, read).await?
        } else {
            None
        };
        let picking = Picking {
            agent_id: agent_id.to_owned(),
            project_id: loaded.thread.project_id().to_owned(),
            thread_id: asked.thread_id.clone(),
            account_id: asked.account_id.clone(),
            prefer_account_id: slept,
            model: asked.model.clone(),
        };
        self.agents.pick(picking).await
    }

    /// The input the session leaves aside: what was held for the person, whoever starts it, as only their own word lets it go;
    /// and, carrying on an earlier launch's queue, what a turn of its took already.
    async fn left_aside(
        &self,
        thread_id: &str,
        recovering: bool,
    ) -> Result<Option<HashSet<String>>, ActError> {
        let thread = thread_id.to_owned();
        let read = self.reads.run(Lane::Interactive, move |connection| {
            let mut aside = held_for_person(connection, &thread)?;
            if recovering {
                aside.extend(dispatched(connection, &thread)?);
            }
            Ok::<_, ReadError>(aside)
        });
        let aside: HashSet<String> = read.await?.into_iter().collect();
        Ok((recovering || !aside.is_empty()).then_some(aside))
    }

    /// Records its session, still starting.
    pub(super) async fn begin(
        &self,
        starts: &Starts,
        loaded: &Loaded,
        agent_id: &str,
        account: &Account,
    ) -> Result<String, ActError> {
        let (keeper, thread) = (self.keeper.clone(), loaded.thread.clone());
        let (agent, account) = (agent_id.to_owned(), account.clone());
        let (model, effort) = (starts.asked.model.clone(), starts.asked.effort.clone());
        let stands_in = starts.stands_in.clone();
        let kept = self.ledger.write(None, move |writing| {
            keeper.create(
                writing,
                &Begins {
                    thread: &thread,
                    agent_id: &agent,
                    account: &account,
                    model: model.as_deref(),
                    effort: effort.as_deref(),
                    stands_in: stands_in.as_ref(),
                },
            )
        });
        kept.await
    }
}
