//! What is happening now, for whatever listens in this runtime (packages/runtime/src/store/instance/live.ts): it is not the
//! record, which is in the store, and one that missed something reads the store. So far what a session and its turns say, and
//! a call for the person: what else is said is added with the module that says it.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_agents::connection::SessionEvent;
use althar_kit::background::{Listeners, Listening};

use crate::drafts::Draft;
use crate::follow_ups::{AsideMade, CallClosed, PersonSaid, SessionEnd, TurnEnd, TurnStart};
use crate::presence::Present;

/// Who stopped a turn that was interrupted, as whoever stopped it names itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnStopper {
    /// The person.
    Person,
    /// Its task was stopped.
    TaskStop,
    /// It showed no life.
    Stall,
    /// Its agent repeated itself.
    Loop,
    /// The computer went offline.
    Connection,
}

impl TurnStopper {
    /// Its name, as a turn's end says it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Person => "person",
            Self::TaskStop => "task_stop",
            Self::Stall => "stall",
            Self::Loop => "loop",
            Self::Connection => "connection",
        }
    }
}

/// Whether what streams is said or thought.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamKind {
    /// `agent_message`.
    Message,
    /// `agent_thought`.
    Thought,
}

/// Something that just happened.
#[derive(Clone, Debug, PartialEq)]
pub enum LiveEvent {
    /// An agent said something, or did.
    Agent {
        /// The thread its session is on.
        thread_id: String,
        /// What it was.
        event: Arc<SessionEvent>,
    },
    /// A message or thought as far as it has streamed, whole each time, keyed by the thread item it will be.
    Streaming(Streaming),
    /// A command's output as far as it has come, as its last lines, keyed by its tool call's item.
    Output {
        /// Its thread.
        thread_id: String,
        /// Its tool call's item.
        item_id: String,
        /// The last lines.
        text: Arc<str>,
        /// How much came before them.
        dropped: usize,
    },
    /// What the session on a thread has left running, whole each time it changes.
    Background {
        /// Its thread.
        thread_id: String,
        /// Each, in the order they were started.
        background: Arc<[LeftShown]>,
    },
    /// Where a connection's person is looking now, or that it went ([`crate::presence`]).
    Presence(Present),
    /// The person's Althar account changed: who is signed in, or who they are. Nothing of it is here, as every client hears this:
    /// each reads it again.
    CloudAccount,
    /// The tasks a coordinator is drafting now, whole each time they change ([`crate::drafts`]).
    Drafting {
        /// Its thread.
        thread_id: String,
        /// Each, in the order their drafting began.
        drafts: Arc<[Draft]>,
    },
    /// A session took a thread.
    SessionStarted {
        /// The thread.
        thread_id: String,
        /// The session.
        session_id: String,
        /// Its agent.
        agent_id: String,
        /// The model it was started on, where one was named.
        model: Option<String>,
    },
    /// A session ended.
    SessionEnded(SessionEnd),
    /// The person's own message to a thread was accepted, whichever way it is delivered: their word at the moment they send
    /// it, not when a turn picks it up.
    PersonSaid(PersonSaid),
    /// An aside was made a task while its lead waited only for that.
    AsideMade(AsideMade),
    /// A turn began: `by_person` where it carries something shown in the thread, not only what Althar wrote, and
    /// `persons_word` where it carries words the person sent from a window or a paired device. A socket's message is shown,
    /// and is none of their word.
    TurnStarted(TurnStart),
    /// A turn ended.
    TurnEnded(TurnEnd),
    /// A call waits on the person.
    AttentionNeeded(CallOpened),
    /// It closed: answered, or withdrawn.
    AttentionClosed(CallClosed),
}

/// A message or thought as far as it has streamed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Streaming {
    /// Its thread.
    pub thread_id: String,
    /// The item it will be.
    pub item_id: String,
    /// Where the thread places it.
    pub sequence: i64,
    /// Whether it is said or thought.
    pub kind: StreamKind,
    /// The agent whose it is.
    pub agent_id: String,
    /// All of it so far.
    pub text: Arc<str>,
}

/// A command an agent left running, as a client is told of it (packages/runtime/src/workspace/launches/leftRunning.ts).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LeftShown {
    /// The agent's id for it.
    pub id: String,
    /// The whole command.
    pub command: String,
    /// What the agent says it does, where that isn't the command itself.
    pub name: Option<String>,
    /// The command as a line shows it: without the `cd` before it or the plumbing after.
    pub label: String,
    /// Where it answers, once its output says.
    pub url: Option<String>,
    /// When it was started.
    pub started_at: String,
    /// When it ended, where it did by itself, and its exit code where that is known.
    pub ended: Option<(String, Option<i64>)>,
}

/// A call for the person, opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallOpened {
    /// Its thread.
    pub thread_id: String,
    /// The call: an `attention_request`.
    pub attention_id: String,
    /// What it is about, in a line.
    pub title: String,
    /// Why it needs them.
    pub reason: String,
}

/// What is happening now, said to each that listens. Cloning it shares it.
#[derive(Clone, Default)]
pub struct Live(Arc<Inner>);

#[derive(Default)]
struct Inner {
    heard: Listeners<LiveEvent>,
    /// What is being drafted now, each thread's latest that still has drafts.
    drafting: Mutex<BTreeMap<String, Arc<[Draft]>>>,
}

impl Live {
    /// None listening yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Says it to each listening now.
    pub fn tell(&self, event: LiveEvent) {
        // Kept before it is said, so who begins to listen meanwhile has it one way or the other.
        if let LiveEvent::Drafting { thread_id, drafts } = &event {
            let mut drafting = self.drafts();
            if drafts.is_empty() {
                drafting.remove(thread_id);
            } else {
                drafting.insert(thread_id.clone(), drafts.clone());
            }
        }
        self.0.heard.tell(event);
    }

    /// All that is said from now on, in a queue of the listener's own.
    pub fn listen(&self) -> Listening<LiveEvent> {
        self.0.heard.listen()
    }

    /// What is being drafted now: a window that starts watching in the middle of a turn is told it at once, rather than only
    /// at the next change, which may be long in coming.
    pub fn drafting(&self) -> Vec<LiveEvent> {
        let drafting = self.drafts();
        let now = drafting
            .iter()
            .map(|(thread_id, drafts)| LiveEvent::Drafting {
                thread_id: thread_id.clone(),
                drafts: drafts.clone(),
            });
        now.collect()
    }

    fn drafts(&self) -> MutexGuard<'_, BTreeMap<String, Arc<[Draft]>>> {
        self.0
            .drafting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}
