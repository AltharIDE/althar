//! What waits on the person, what its agent went on without, and what is being decided, as this launch holds them.

use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_agents::connection::PermissionDecision;
use althar_kit::background::Latch;
use althar_rules::always::{Always, TallyKind};
use althar_rules::context::RuleContext;
use tokio::sync::{OnceCell, oneshot};

use super::asked::Asked;

/// A request whose agent waits on the person.
pub(super) struct Waiting {
    pub asked: Arc<Asked>,
    /// What the rules read it in: a task's lead's, as only a lead waits on the person.
    pub rules: RuleContext,
    /// What an "always" answer would keep, as the call offered it: the words a scope keeps are these, never others found
    /// later.
    pub always: Always,
    /// Whether the session's sandbox holds it, so only what the project said itself keeps it.
    pub inside: bool,
    /// What it is counted as.
    pub kind: TallyKind,
    /// Tells its agent the answer: only the first does.
    tell: Mutex<Option<oneshot::Sender<PermissionDecision>>>,
}

fn locked<T>(kept: &Mutex<T>) -> MutexGuard<'_, T> {
    kept.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Waiting {
    pub fn new(
        asked: Arc<Asked>,
        rules: RuleContext,
        always: Always,
        inside: bool,
        kind: TallyKind,
    ) -> (Self, oneshot::Receiver<PermissionDecision>) {
        let (tell, told) = oneshot::channel();
        let waiting = Self {
            asked,
            rules,
            always,
            inside,
            kind,
            tell: Mutex::new(Some(tell)),
        };
        (waiting, told)
    }

    /// Tells its agent the answer, where nothing told it yet.
    pub fn tell(&self, decision: PermissionDecision) {
        if let Some(tell) = locked(&self.tell).take() {
            // Its agent may have gone meanwhile: the answer stands all the same.
            let _ = tell.send(decision);
        }
    }

    /// What the person allowed is let through by, once its agent makes it again: its task and exactly what it does.
    pub fn action(&self) -> Action {
        Action::of(&self.asked)
    }
}

/// An action of a task's, by its digest.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Action {
    task_id: Option<String>,
    digest: String,
}

impl Action {
    pub fn of(asked: &Asked) -> Self {
        Self {
            task_id: asked.context.task_id.clone(),
            digest: asked.digest.clone(),
        }
    }
}

/// A request being decided, from its first moment until its agent has the answer.
pub(super) struct Deciding {
    pub project_id: String,
    pub thread_id: String,
    pub session_id: String,
    pub request_id: String,
    /// Open once it is withdrawn: nothing of it is written from then on but that.
    pub stopped: Latch,
    /// Set once it was withdrawn: by the first to, whom the others wait for.
    pub withdrawn: OnceCell<()>,
}

#[derive(Default)]
struct Held {
    /// By their calls, in the order they opened.
    waiting: BTreeMap<String, Arc<Waiting>>,
    /// Requests whose agent went on without an answer: still open for the person.
    aside: HashSet<String>,
    /// What the person allowed after its agent went on without it, until the agent makes the call again.
    granted: HashSet<Action>,
    deciding: Vec<Arc<Deciding>>,
}

#[derive(Default)]
pub(super) struct State(Mutex<Held>);

impl State {
    /// Holds a request until it is answered, unless it was withdrawn: whether it does.
    pub fn wait(&self, attention_id: &str, waiting: Arc<Waiting>, deciding: &Deciding) -> bool {
        let mut held = locked(&self.0);
        // Looked at with what waits held, as whoever withdraws it does: it finds this, or this finds it withdrawn.
        if deciding.stopped.is_open() {
            return false;
        }
        held.waiting.insert(attention_id.to_owned(), waiting);
        true
    }

    pub fn waiting(&self, attention_id: &str) -> Option<Arc<Waiting>> {
        locked(&self.0).waiting.get(attention_id).cloned()
    }

    /// Those of a project, by their calls, in the order they opened.
    pub fn waiting_in(&self, project_id: &str) -> Vec<(String, Arc<Waiting>)> {
        let held = locked(&self.0);
        (held.waiting.iter())
            .filter(|(_, waiting)| waiting.asked.context.project_id == project_id)
            .map(|(id, waiting)| (id.clone(), waiting.clone()))
            .collect()
    }

    /// It waits no more.
    pub fn over(&self, attention_id: &str) {
        let mut held = locked(&self.0);
        held.waiting.remove(attention_id);
        held.aside.remove(attention_id);
    }

    /// Notes that its agent goes on without it.
    pub fn set_aside(&self, attention_id: &str) {
        locked(&self.0).aside.insert(attention_id.to_owned());
    }

    pub fn is_aside(&self, attention_id: &str) -> bool {
        locked(&self.0).aside.contains(attention_id)
    }

    pub fn grant(&self, action: Action) {
        locked(&self.0).granted.insert(action);
    }

    /// Forgets what the person allowed on a task while its agent went on, and what of a thread's still waits for them so.
    pub fn forget_allowed(&self, task_id: &str, thread_id: &str) {
        let mut held = locked(&self.0);
        held.granted
            .retain(|action| action.task_id.as_deref() != Some(task_id));
        let Held { waiting, aside, .. } = &mut *held;
        waiting.retain(|id, one| one.asked.context.thread_id != thread_id || !aside.remove(id));
    }

    /// Whether the person allowed it while its agent went on: once.
    pub fn take_granted(&self, action: &Action) -> bool {
        locked(&self.0).granted.remove(action)
    }

    pub fn decide(&self, deciding: Arc<Deciding>) {
        locked(&self.0).deciding.push(deciding);
    }

    pub fn decided(&self, request_id: &str) {
        locked(&self.0)
            .deciding
            .retain(|one| one.request_id != request_id);
    }

    pub fn deciding_of(&self, session_id: &str) -> Vec<Arc<Deciding>> {
        let held = locked(&self.0);
        let of = |one: &&Arc<Deciding>| one.session_id == session_id;
        held.deciding.iter().filter(of).cloned().collect()
    }

    /// The call a request waits by, where it holds its agent still.
    pub fn call_of(&self, request_id: &str) -> CallOf {
        let held = locked(&self.0);
        let call = (held.waiting.iter()).find(|(_, one)| one.asked.request_id == request_id);
        match call {
            None => CallOf::None,
            Some((id, _)) if held.aside.contains(id) => CallOf::Persons,
            Some((id, _)) => CallOf::Its(id.clone()),
        }
    }
}

/// The call a request opened, as its withdrawing finds it.
pub(super) enum CallOf {
    /// It opened none.
    None,
    /// Its agent went on without it: it is the person's to answer, whatever becomes of its session.
    Persons,
    /// It holds its agent.
    Its(String),
}
