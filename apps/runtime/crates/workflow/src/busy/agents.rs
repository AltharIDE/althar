//! The agents' sessions, as the places have them: whose they are, whether they work, and a turn told there is a place for it.

use althar_rt_read::standing::line::Agent;
use althar_rt_read::standing::line::minding::{Out, Session};
use althar_rt_sessions::sessions::beside::Later;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::left_running::LeftRunning;
use althar_rt_sessions::sessions::running::Held;
use althar_rt_sessions::state::thread::ThreadContext;
use futures_util::future::BoxFuture;

/// A session on a task's thread, and its agent's process.
#[derive(Clone, Debug, Default)]
pub struct OnTask {
    pub session: Session,
    pub pid: Option<u32>,
}

impl OnTask {
    /// Whether it left something running.
    pub(super) fn has_left(&self) -> bool {
        self.session.left.iter().any(|left| left.ended.is_none())
    }
}

/// The sessions on tasks' threads.
pub trait Agents: Send + Sync {
    fn on_tasks(&self) -> Vec<OnTask>;

    /// There is a place for the turn a thread's session asked for one for.
    fn wake(&self, thread_id: &str);

    /// Lets a thread's session go where it is idle and nothing waits to be said to it, looked at under its thread's lock: whether it
    /// went. What is said to it after starts it again.
    fn retire_idle<'a>(&'a self, thread_id: &'a str, session_id: &'a str) -> BoxFuture<'a, bool>;

    /// Starts the agent last on a thread again; false where none ever was.
    fn start_last<'a>(&'a self, thread_id: &'a str) -> BoxFuture<'a, Result<bool, SessionError>>;
}

impl Agents for Later {
    fn on_tasks(&self) -> Vec<OnTask> {
        let Some(sessions) = self.sessions() else {
            return Vec::new();
        };
        let mut on_tasks: Vec<OnTask> = (sessions.on_tasks().into_iter())
            .map(|(task_id, running)| {
                let thread_id = running.thread_id().to_owned();
                let helps =
                    matches!(&running.thread, ThreadContext::Task(task) if task.helper.is_some());
                let now = running.now();
                let session = Session {
                    agent: Agent {
                        task_id,
                        review: matches!(running.thread, ThreadContext::Reviewer(_)),
                        helper: helps.then(|| thread_id.clone()),
                    },
                    in_turn: now.turn.is_some(),
                    takes_turns: !now.stopping && !now.handing_over && now.held.is_none(),
                    left: now.background.iter().map(LeftRunning::shown).collect(),
                    left_works: true,
                    next_lead: now.moves.next_lead.clone(),
                    out: (now.usage_out.clone())
                        .filter(|_| now.held == Some(Held::UsageLimit))
                        .map(|until| Out {
                            agent_id: running.agent.id.clone(),
                            account_id: running.account.id.clone(),
                            until,
                        }),
                    session_id: running.session_id.clone(),
                    of: running.agent.id.clone(),
                    thread_id,
                };
                OnTask {
                    session,
                    pid: running.process.as_ref().map(|process| process.pid),
                }
            })
            .collect();
        on_tasks.sort_by(|a, b| a.session.session_id.cmp(&b.session.session_id));
        on_tasks
    }

    fn wake(&self, thread_id: &str) {
        if let Some(sessions) = self.sessions() {
            sessions.wake(thread_id);
        }
    }

    fn retire_idle<'a>(&'a self, thread_id: &'a str, session_id: &'a str) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            match self.sessions() {
                Some(sessions) => sessions.retire_idle(thread_id, session_id).await,
                None => false,
            }
        })
    }

    fn start_last<'a>(&'a self, thread_id: &'a str) -> BoxFuture<'a, Result<bool, SessionError>> {
        Box::pin(async move {
            match self.sessions() {
                Some(sessions) => sessions.start_last(thread_id).await,
                None => Ok(false),
            }
        })
    }
}
