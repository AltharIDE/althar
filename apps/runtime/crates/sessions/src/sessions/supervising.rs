//! A session's end (`supervise`, packages/runtime/src/sessions/sessionConnections.ts): whichever way it goes, its process is
//! closed, how both ended is recorded in one transaction with the turns it left open, what follows is owed with it, and
//! whoever waits on it stops waiting: nothing is left holding the session, nor stopping it, for ever.

use std::sync::Arc;
use std::time::Duration;

use althar_agents::processes::ProcessExit;
use althar_kit::machine::groups::StopReport;
use althar_record::Writing;
use althar_rt_store::cards::touch_card;
use althar_rt_store::failures::Failure;
use althar_rt_store::follow_ups::{End, Owed, SessionEnd};
use althar_rt_store::items::{At, add_item};
use althar_rt_store::live::LiveEvent;
use althar_rt_store::reads::first;
use althar_rt_store::reserve::OutOfRoom as _;
use althar_rt_store::{ActError, Lane, ReadError, content};

use super::Core;
use super::keeping::{CutShort, end_turns, process_gone, session_ended};
use super::running::{Running, StopReason, StopRequest};
use crate::goals::rounds::block_goal_after_disconnect;
use crate::state::thread::ThreadContext;

/// How long a process that was stopped has to say how it went.
const EXIT_WITHIN: Duration = Duration::from_secs(3);
/// How long the turn of an agent that went by itself has to read what it said last.
const LAST_WORDS_WITHIN: Duration = Duration::from_secs(3);

/// Opens for whoever waits on a session's end as it is let go of, however its end went.
struct Ended(Arc<Running>);

impl Drop for Ended {
    fn drop(&mut self) {
        self.0.ended.open();
    }
}

/// How a session went.
struct Went {
    request: StopRequest,
    stop: Option<StopReport>,
    exit: Option<ProcessExit>,
}

/// What recording a session's end gave.
struct Recorded {
    owed: Option<Owed>,
    cut_short: CutShort,
}

impl Core {
    /// Watches over a session until it ends, by its own work in the sessions' scope: closed only once every session is.
    pub(super) fn supervise(self: &Arc<Self>, running: &Arc<Running>) {
        let (core, of) = (self.clone(), running.clone());
        self.background
            .run("Sessions.supervise", &self.closing, |looping| async move {
                let ended = Ended(of.clone());
                let request = tokio::select! {
                    biased;
                    asked = looping.take(&of.stop) => asked.unwrap_or(StopRequest::Lost),
                    _ = of.closed.wait() => StopRequest::Lost,
                };
                looping.round(core.ends(&of, request)).await;
                drop(ended);
            });
    }

    async fn ends(self: &Arc<Self>, running: &Arc<Running>, request: StopRequest) {
        running.now().stopping = true;
        {
            let mut all = self.running();
            let thread = running.thread_id();
            if all.get(thread).is_some_and(|on| Arc::ptr_eq(on, running)) {
                all.remove(thread);
            }
        }
        running.revoke_tools();
        self.permissions.withdraw_all(&running.session_id).await;
        // What it asked the person stays for them: the answer goes to the agent on the thread next.
        self.questions.release(&running.session_id).await;
        // Gone by itself, what it said last is still being read: its turn reads to its end first, for as long as that takes one
        // whose output something it started holds open.
        if request == StopRequest::Lost {
            tokio::select! {
                _read = running.delivering.lock() => {}
                () = running.out_of_room() => {}
                () = tokio::time::sleep(LAST_WORDS_WITHIN) => {}
            }
        }
        let stop = self.let_go(running).await;
        // Its last turn's end is recorded before its own, unless that waits for room on the disk.
        let finished = tokio::select! {
            biased;
            finished = running.finishing.lock() => Some(finished),
            () = running.out_of_room() => None,
        };
        // A call it made as it went is withdrawn too, so none of them waits on a session that has ended.
        self.permissions.withdraw_all(&running.session_id).await;
        self.questions.release(&running.session_id).await;
        let exit = tokio::time::timeout(EXIT_WITHIN, running.closed.wait())
            .await
            .ok();
        let went = Arc::new(Went {
            request,
            stop,
            exit,
        });
        let recorded = match finished {
            None => None,
            Some(_finished) => match self
                .reserve
                .written(|| self.record_end(running, &went))
                .await
            {
                Err(error) if error.out_of_room() => None,
                recorded => Some(recorded),
            },
        };
        let told = recorded.is_none();
        let recorded = match recorded {
            Some(recorded) => recorded,
            None => {
                // The disk is full. It has ended all the same: whoever stops it, and whoever watches, is told now, and it is
                // recorded, after its turn's end, as soon as there is room.
                self.tell_ended(running, &went.request);
                running.ended.open();
                let _finished = running.finishing.lock().await;
                self.reserve.kept(|| self.record_end(running, &went)).await
            }
        };
        let lost = went.request == StopRequest::Lost;
        let cut_short = recorded.as_ref().is_ok_and(|recorded| recorded.cut_short.0);
        if lost && cut_short {
            self.say_lost(running, went.exit.as_ref()).await;
        }
        self.log_end(running, &went, lost && cut_short);
        if lost && cut_short {
            // By its agent and how its process ended: never what it wrote.
            self.failures.report(Failure {
                place: "agent".into(),
                agent: Some(running.agent.id.clone()),
                name: "AgentLost".into(),
                message: lost_words(&running.agent.id, went.exit.as_ref()),
            });
        }
        self.follow_end(running, &went.request, recorded);
        if !told {
            self.tell_ended(running, &went.request);
        }
        self.starts_on_what_was_said(running, &went.request, cut_short);
    }

    /// What was said to a session as it stopped is for an agent all the same, and so is what was said as its agent went by
    /// itself between turns: one starts again on it, as it would had it been said once the session had ended. Not where the
    /// person stopped it since, nor where a turn was cut short, whose thread offers the way on; and as the runtime closes, its
    /// next launch finds it (`recovering`). One let go of as it rested starts again by itself ([`super::resting`]).
    fn starts_on_what_was_said(
        self: &Arc<Self>,
        running: &Running,
        request: &StopRequest,
        cut_short: bool,
    ) {
        let ends = matches!(
            request,
            StopRequest::Lost | StopRequest::Completed(StopReason::Stopped(_))
        );
        let said = running.now().said;
        let Some(said) = said.filter(|said| ends && (said.stopping || !cut_short)) else {
            return;
        };
        let (thread_id, since) = (running.thread_id().to_owned(), said.stops);
        let (project_id, session_id) =
            (running.project_id().to_owned(), running.session_id.clone());
        if self.calls.stopped_since(&thread_id, since) {
            return;
        }
        let core = self.clone();
        // A stop from here calls it off, though it hasn't the thread yet.
        let (call, _) = self.calls.asked(&thread_id);
        let starting = async move {
            let _call = call;
            // Once whoever stopped it is done with the thread, as a conversation being forgotten still takes back what waited.
            core.locks.with_lock(&thread_id, async {}).await;
            // Read as it was all the same, or taken back, nothing waits for an agent.
            let waits = match core.waits_on(&thread_id).await {
                Ok(waits) => waits,
                Err(error) => {
                    tracing::warn!(%error, "Could not read what waits on a thread");
                    true
                }
            };
            if !waits {
                return;
            }
            match core.start_last(&thread_id, None, None, false, since).await {
                Err(error) if !error.is_stopped() && core.on(&thread_id).is_none() => {
                    tracing::warn!(%error, thread = thread_id, "Could not start an agent on what was said as the last one stopped");
                    // A session that was made says why it couldn't start.
                    if core.is_last(&thread_id, session_id).await {
                        core.say_waits(project_id, thread_id).await;
                    }
                }
                _ => {}
            }
        };
        self.background
            .fork("Sessions.startAgain", &self.closing, starting);
    }

    /// Records how the session and its process ended, the turns it leaves open, and what follows from it. Ended as the
    /// runtime closes, nothing is owed: its modules have stopped listening, and a restart carries it on itself.
    async fn record_end(
        &self,
        running: &Arc<Running>,
        went: &Arc<Went>,
    ) -> Result<Recorded, ActError> {
        let closing = went.request == StopRequest::Completed(StopReason::Shutdown);
        let end = end_of(running, &went.request);
        let (running, went) = (running.clone(), went.clone());
        let (keeper, follow_ups) = (self.keeper.clone(), self.follow_ups.clone());
        let written = self.ledger.write(None, move |writing| {
            if running.process.is_some() {
                process_gone(writing, &running.session_id, went.stop, went.exit.as_ref())?;
            }
            let lost = went.request == StopRequest::Lost;
            let cut_short = end_turns(writing, &keeper, &running, !lost)?;
            session_ended(writing, &keeper, &running, &went.request, went.stop)?;
            if lost {
                block_goal(writing, &running)?;
            }
            let owed = match closing {
                true => None,
                false => Some(follow_ups.owe(writing, running.project_id(), end)?),
            };
            Ok::<_, ActError>(Recorded { owed, cut_short })
        });
        written.await
    }

    /// Only an interrupted turn needs a warning and a way out: an idle disconnect lost no work.
    async fn say_lost(&self, running: &Running, exit: Option<&ProcessExit>) {
        let name = &running.agent.name;
        // Where Althar knows why, as when its worker came back without it, it says so.
        let title = match exit.and_then(|exit| exit.reason.as_deref()) {
            Some(reason) => format!("{name} stopped: {reason}"),
            None => format!("{name} stopped on its own."),
        };
        let description = match running.thread {
            ThreadContext::Task(_) => "Start the lead again to carry on.",
            ThreadContext::Coordinator(_) => "Say something to start it again.",
            ThreadContext::Reviewer(_) => "The review waits until the task resumes.",
        };
        let at = At {
            project_id: running.project_id().to_owned(),
            thread_id: running.thread_id().to_owned(),
            session_id: Some(running.session_id.clone()),
            delivery_id: None,
        };
        let content = content! { Notice;
            "source" => "runtime",
            "severity" => "error",
            "failure" => "agent_exited",
            "title" => title,
            "description" => description,
        };
        let kept = self.ledger.write(None, move |writing| {
            add_item(writing, &at, &content).map(drop)
        });
        let kept: Result<(), ActError> = kept.await;
        if let Err(error) = kept {
            tracing::warn!(%error, "Could not say in its thread that an agent stopped");
        }
    }

    fn log_end(&self, running: &Running, went: &Went, work_lost: bool) {
        let state = went.request.state();
        let (agent, session) = (running.agent.id.as_str(), running.session_id.as_str());
        let thread = running.thread_id();
        let exit_code = went.exit.as_ref().and_then(|exit| exit.code);
        let signal = went.exit.as_ref().and_then(|exit| exit.signal.as_deref());
        if work_lost {
            tracing::warn!(
                agent,
                session,
                thread,
                state,
                exit_code,
                signal,
                "Agent stopped"
            );
        } else {
            tracing::info!(
                agent,
                session,
                thread,
                state,
                exit_code,
                signal,
                "Agent stopped"
            );
        }
    }

    /// Gives what follows from it, once it is recorded. Where the record failed, nothing is owed, and it is given all the
    /// same.
    fn follow_end(
        self: &Arc<Self>,
        running: &Running,
        request: &StopRequest,
        recorded: Result<Recorded, ActError>,
    ) {
        let closing = *request == StopRequest::Completed(StopReason::Shutdown);
        let end = end_of(running, request);
        match recorded {
            Ok(Recorded {
                owed: Some(owed), ..
            }) => self.follow_ups.release(owed),
            Ok(_) => {}
            Err(error) => {
                tracing::error!(session = running.session_id, %error, "Could not record a session's end");
                if !closing {
                    self.follow_ups.unowed(&end);
                }
            }
        }
        // Its task is between agents a moment, under way: once that is over, its card is read again.
        if let Some(task) = running.thread.task_id().filter(|_| !closing) {
            self.touch_after(task.to_owned());
        }
    }

    /// Whether something said on a thread waits for an agent, and not for the person's own word.
    async fn waits_on(&self, thread_id: &str) -> Result<bool, ReadError> {
        let thread = thread_id.to_owned();
        let read = self.reads.run(Lane::Interactive, move |connection| {
            let waits = "SELECT 1 FROM user_inputs WHERE thread_id = ?1 AND state = 'queued' AND held_for_person = 0 LIMIT 1";
            first(connection, waits, [thread], |row| row.get::<_, i64>(0))
        });
        Ok(read.await?.is_some())
    }

    /// Whether no session was made on a thread since `session_id`.
    async fn is_last(&self, thread_id: &str, session_id: String) -> bool {
        let thread = thread_id.to_owned();
        let read = self.reads.run(Lane::Interactive, move |connection| {
            let last = "SELECT id FROM provider_sessions WHERE thread_id = ?1 ORDER BY started_at DESC, rowid DESC LIMIT 1";
            first(connection, last, [thread], |row| row.get::<_, String>(0))
        });
        read.await.is_ok_and(|last| last == Some(session_id))
    }

    /// Says on Live that it ended.
    fn tell_ended(&self, running: &Running, request: &StopRequest) {
        if let End::SessionEnded(end) = end_of(running, request) {
            self.live.tell(LiveEvent::SessionEnded(end));
        }
    }

    /// Reads a task's card again once its agent, or its lead's turn, has been gone a while.
    pub(super) fn touch_after(&self, task_id: String) {
        let (ledger, after) = (self.ledger.clone(), self.times.between_agents);
        self.background
            .run("Sessions.touchCard", &self.scope, |looping| async move {
                looping.sleep(after).await;
                let touching = async {
                    let kept = ledger.write(None, move |writing| touch_card(writing, &task_id));
                    if let Err(error) = kept.await {
                        tracing::debug!(%error, "A card couldn't be read again");
                    }
                };
                looping.round(touching).await;
            });
    }
}

fn block_goal(writing: &Writing<'_>, running: &Running) -> Result<(), ActError> {
    match &running.thread {
        ThreadContext::Task(task) if task.helper.is_none() => {
            block_goal_after_disconnect(writing, &task.thread_id, &running.session_id)
        }
        _ => Ok(()),
    }
}

/// A session's end, as Live says it and what follows from it is given it.
fn end_of(running: &Running, request: &StopRequest) -> End {
    End::SessionEnded(SessionEnd {
        thread_id: running.thread_id().to_owned(),
        session_id: running.session_id.clone(),
        state: request.state().to_owned(),
        reason: match request {
            StopRequest::Completed(reason) => Some(reason.as_str().to_owned()),
            _ => None,
        },
        stopped_by: match request {
            StopRequest::Completed(StopReason::Stopped(by)) => by.map(|by| by.as_str().to_owned()),
            _ => None,
        },
    })
}

/// An agent that went on its own, as a report says it (`agentLost`): each agent and way of ending is its own report.
fn lost_words(agent_id: &str, exit: Option<&ProcessExit>) -> String {
    let how = match exit {
        Some(exit) => {
            let code = exit.code.map_or("none".to_owned(), |code| code.to_string());
            let signal = exit.signal.as_deref().unwrap_or("none");
            format!("exit code {code}, signal {signal}")
        }
        None => "no exit seen".to_owned(),
    };
    format!("The {agent_id} agent stopped on its own: {how}.")
}
