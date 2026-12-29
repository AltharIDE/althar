//! What the parts beside the sessions ask of them: which agents are at work and on what, whether one may run on a thread,
//! and a thread kept without one while its folders go (`onTasks`, `quiet`, packages/runtime/src/sessions/sessions.ts).

use std::sync::{Arc, OnceLock, Weak};

use althar_rt_store::ActError;

use super::service::Sessions;
use super::{Core, Running};
use crate::input::files::SentFiles;

/// The sessions, for what is made before them and lasts as long as they do: held without keeping them, and none until they
/// are open, or once they are gone.
#[derive(Clone, Default)]
pub struct Later(Arc<OnceLock<Weak<Core>>>);

impl Later {
    /// The sessions, once they are open.
    pub fn sessions(&self) -> Option<Sessions> {
        self.0.get()?.upgrade().map(Sessions)
    }

    /// Whether the agent on a thread is in a turn.
    pub fn in_turn(&self, thread_id: &str) -> bool {
        let on = self.sessions().and_then(|sessions| sessions.on(thread_id));
        on.is_some_and(|on| on.in_turn())
    }
}

/// A thread no agent starts on while it is held.
pub struct Quiet {
    _over: tokio::sync::oneshot::Sender<()>,
}

impl Sessions {
    /// These sessions are the ones `later` waits for.
    pub fn are(&self, later: &Later) {
        let _ = later.0.set(Arc::downgrade(&self.0));
    }

    /// Whether an agent may run on a thread here: refused, by the part it needs, where this runtime can't follow what comes
    /// of its turns yet. For what is done before something is said to it, which is asked again as it is.
    pub async fn may_run(&self, thread_id: &str) -> Result<(), ActError> {
        self.0.may_run.may_run(thread_id).await
    }

    /// The files and folders sent with messages, as they are checked and copied.
    pub fn files(&self) -> &SentFiles {
        &self.0.files
    }

    /// The sessions on tasks' threads: their leads', their steps' and their helpers'.
    pub fn on_tasks(&self) -> Vec<(String, Arc<Running>)> {
        let all = self.all().into_iter();
        all.filter_map(|on| Some((on.thread.task_id()?.to_owned(), on)))
            .collect()
    }

    /// Whether something of a session's is still at work: its turn, or what it left running.
    pub fn is_at_work(&self, on: &Running) -> bool {
        let runs = on.now().background.iter().any(|left| left.ended.is_none());
        runs || on.in_turn()
    }

    /// Keeps agents off a thread for as long as what this gives is held; none where one is on it.
    pub async fn quiet(&self, thread_id: &str) -> Option<Quiet> {
        let (core, thread) = (self.0.clone(), thread_id.to_owned());
        let (said, asked) = tokio::sync::oneshot::channel();
        let holding = async move {
            let holds = async {
                if core.on(&thread).is_some() {
                    return;
                }
                let (over, let_go) = tokio::sync::oneshot::channel();
                if said.send(Quiet { _over: over }).is_ok() {
                    // It ends as what holds it is dropped.
                    let _ = let_go.await;
                }
            };
            core.locks.with_lock(&thread, holds).await;
        };
        let core = &self.0;
        core.background
            .fork("Sessions.quiet", &core.closing, holding);
        asked.await.ok()
    }
}
