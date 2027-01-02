//! A thread's items as its screen reads them, with what is heard of it now (the renderer's `useThreadHeard`, and the
//! items `useConversation` gives): each item the store holds read once for its object, the words its agent is saying and
//! what its commands print, heard while it shows and held apart from its items.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use althar_client::{Calls, Hearing, Workspace};
use althar_contract::{
    HeardEventStreamingKind, HeardLiveLaneEvent, ReadOutputPayload, SessionSummary, ThreadItem,
    calls,
};
use althar_store::screens::Thread;
use althar_store::store::Shown as Kept;

use super::model::{Conversation, Head};
use crate::model::Scope;
use crate::shared::composer::comments::{Comments, Hearing as HearsComments};
use crate::shared::composer::crops;
use crate::shared::composer::drafts::{Drafts, Listening};
use crate::shared::composer::unstarted_send::UnstartedSend;
use crate::shared::items::handed::OutputSoFar;
use crate::shared::items::images::Previews;
use crate::shared::items::model::{
    Sendings, Session, id_of, sequence_of, taken_back, with_heads_own,
};
use crate::shared::items::outputs::{Outputs, Read as OutputRead, printed};
use crate::shared::items::streamed::{About, StreamedWords, streaming};
use crate::shared::thread::blocks::{Streaming, streaming_in_order};
use crate::shared::thread::model::StreamedKind;
use crate::state::Saved;

/// What the window keeps for a conversation's composer: its drafts, the comments gathered, and what it sent.
#[derive(Clone)]
pub struct Composing {
    pub drafts: Drafts,
    pub comments: Comments,
    pub previews: Rc<RefCell<Previews>>,
    pub sendings: Rc<RefCell<Sendings>>,
}

impl Composing {
    /// The window's, over what it keeps: the same for every conversation, as the renderer's modules hold it, so what one
    /// screen writes another shows, and a message refused after its screen was let go is there to come back to.
    pub fn of(saved: &Saved, scope: &Scope) -> Composing {
        let scope = Scope::new(scope.runtime().clone(), || {});
        saved.once(|| {
            let drafts = Drafts::of(saved, &scope);
            Composing {
                comments: Comments::new(saved, &drafts, crops::kept(saved), &scope),
                drafts,
                previews: Rc::default(),
                sendings: Rc::default(),
            }
        })
    }

    /// Tells `scope`, the composer's own, as the draft or the comments kept by `key` change.
    pub fn hear(&self, key: &str, scope: &Scope) -> Hears {
        let (words, comments) = (scope.clone(), scope.clone());
        Hears {
            _drafts: self.drafts.subscribe(key, move || words.changed()),
            _comments: self.comments.subscribe(key, move || comments.changed()),
        }
    }
}

/// What tells a composer to draw again as its draft or its comments change, wherever they do, until it is dropped.
pub struct Hears {
    _drafts: Listening,
    _comments: HearsComments,
}

/// A session, as what reads a thread's turns takes it.
pub fn session_of(session: Option<&SessionSummary>) -> Option<Session<'_>> {
    session.map(|session| Session {
        turn_running: session.turn_running,
        held: session.held,
        state: &session.state,
    })
}

/// A thread's items as the contract has them, each read once for its object: `made` says of which it was, and where it
/// is among `all`, none where it couldn't be read.
#[derive(Default)]
struct Items {
    made: HashMap<String, (Kept, Option<usize>)>,
    of: Option<Arc<Thread>>,
    all: Rc<Vec<ThreadItem>>,
}

impl Items {
    fn read(&mut self, thread: &Arc<Thread>) -> bool {
        if self.of.as_ref().is_some_and(|was| Arc::ptr_eq(was, thread)) {
            return false;
        }
        // Moved where no one holds those read before still, so a long thread is never kept twice.
        let (mut held, shown) = match Rc::try_unwrap(std::mem::take(&mut self.all)) {
            Ok(items) => (
                items.into_iter().map(Some).collect::<Vec<_>>(),
                Rc::default(),
            ),
            Err(items) => (Vec::new(), items),
        };
        let mut made = HashMap::with_capacity(thread.items.len());
        let mut all: Vec<ThreadItem> = Vec::with_capacity(thread.items.len());
        for object in &thread.items {
            let item = match self.made.remove(object.id()) {
                Some((of, at)) if Arc::ptr_eq(&of, object) => at.and_then(|at| {
                    (held.get_mut(at).and_then(Option::take)).or_else(|| shown.get(at).cloned())
                }),
                _ => object
                    .item()
                    .and_then(|item| serde_json::from_value(item.clone()).ok()),
            };
            let at = item.is_some().then_some(all.len());
            all.extend(item);
            made.insert(object.id().to_owned(), (object.clone(), at));
        }
        self.made = made;
        self.all = Rc::new(all);
        self.of = Some(thread.clone());
        true
    }
}

/// What is heard now of the thread, apart from its items.
struct Heard {
    streamed: RefCell<StreamedWords>,
    outputs: RefCell<Outputs>,
    /// Its commands running, as last read.
    running: Cell<bool>,
    shown: Cell<bool>,
}

/// A thread's items, and what is heard of it now.
/// The items last worked out of a thread's, the same while they say the same: what is drawn from them is made again only as
/// they move.
#[derive(Default)]
pub struct SameItems(RefCell<Rc<Vec<ThreadItem>>>);

impl SameItems {
    pub fn items(&self, now: Vec<ThreadItem>) -> Rc<Vec<ThreadItem>> {
        let mut kept = self.0.borrow_mut();
        if **kept != now {
            *kept = Rc::new(now);
        }
        kept.clone()
    }
}

pub struct LiveThread {
    workspace: Rc<Workspace>,
    thread_id: String,
    scope: Scope,
    items: RefCell<Items>,
    /// The presses under way as its items were last read.
    pressed: RefCell<Arc<Vec<String>>>,
    heard: Rc<Heard>,
    /// Listened to while it shows alone.
    live: RefCell<Option<Hearing>>,
    rewatched: u64,
    /// Its items as last shown, for what took the place of the window's own copies since.
    followed: RefCell<Rc<Vec<ThreadItem>>>,
    /// Those with its head's own among them, and with what the person took back marked so.
    with_own: SameItems,
    marked: SameItems,
    /// What was sent waits for a session to read it, and is in the queue again where none comes.
    unstarted: RefCell<Option<UnstartedSend>>,
    /// The moves of those it put back, not let go of yet.
    released: Rc<RefCell<Vec<String>>>,
}

impl Drop for LiveThread {
    fn drop(&mut self) {
        self.workspace.feed().unrewatched(self.rewatched);
    }
}

impl LiveThread {
    pub fn new(workspace: Rc<Workspace>, thread_id: &str, scope: &Scope) -> LiveThread {
        let heard = Rc::new(Heard {
            streamed: RefCell::new(StreamedWords::new()),
            outputs: RefCell::new(Outputs::new()),
            running: Cell::new(false),
            shown: Cell::new(false),
        });
        // A watch that broke may have missed the rest of a message, and what a command printed.
        let rewatched = {
            let (heard, scope, calls) = (heard.clone(), scope.clone(), workspace.calls().clone());
            workspace.feed().rewatched(move || {
                heard.streamed.borrow().forget();
                if heard.shown.get() {
                    let reads = heard.outputs.borrow_mut().rewatched();
                    read_outputs(&calls, &heard, &scope, reads);
                    scope.changed();
                }
            })
        };
        LiveThread {
            followed: RefCell::default(),
            with_own: SameItems::default(),
            marked: SameItems::default(),
            unstarted: RefCell::default(),
            released: Rc::default(),
            thread_id: thread_id.to_owned(),
            scope: scope.clone(),
            items: RefCell::default(),
            pressed: RefCell::default(),
            heard,
            live: RefCell::new(None),
            rewatched,
            workspace,
        }
    }

    /// It shows, or no longer does. Hidden it hears nothing, so nothing said there draws a screen nobody sees, and it lets
    /// go of what streamed, as it misses the rest; shown again, its running commands are read for what they printed
    /// meanwhile.
    pub fn set_shown(&self, shown: bool) {
        if self.heard.shown.replace(shown) == shown {
            return;
        }
        if !shown {
            *self.live.borrow_mut() = None;
            self.heard.streamed.borrow().forget();
            return;
        }
        let listening = {
            let (heard, scope, thread) = (
                self.heard.clone(),
                self.scope.clone(),
                self.thread_id.clone(),
            );
            self.workspace.live().listen(move |event| match event {
                HeardLiveLaneEvent::Streaming(event) if event.thread_id == thread => {
                    let kind = match event.kind {
                        HeardEventStreamingKind::AgentMessage => StreamedKind::AgentMessage,
                        HeardEventStreamingKind::AgentThought => StreamedKind::AgentThought,
                        // It shows as its item, once that lands.
                        _ => return,
                    };
                    heard.streamed.borrow().streaming(
                        &thread,
                        &event.item_id,
                        &event.text,
                        Some(About {
                            kind,
                            agent_id: event.agent_id.clone(),
                            sequence: event.sequence as f64,
                        }),
                        None,
                        &althar_words::clock::now().to_string(),
                    );
                    scope.streamed();
                }
                HeardLiveLaneEvent::Output(event) if event.thread_id == thread => {
                    heard.outputs.borrow_mut().heard(
                        &thread,
                        &event.item_id,
                        &event.text,
                        event.dropped.get(),
                    );
                    scope.streamed();
                }
                _ => {}
            })
        };
        *self.live.borrow_mut() = Some(listening);
        let reads = self.heard.outputs.borrow_mut().rewatched();
        self.read_outputs(reads);
    }

    /// Reads the thread's items with its head, so the two show as of one moment: what came since the head was asked for
    /// again waits for it. What the person presses never does: a press made since shows at once, with what came.
    pub fn read_with<S: Head>(
        &self,
        conversation: &Conversation<S>,
        thread: &Arc<Thread>,
        running: bool,
        version: Option<i64>,
    ) -> bool {
        let presses = self.workspace.synced().snapshot().presses.clone();
        let was = self.items.borrow().of.clone();
        let held = was.filter(|was| {
            !was.items.is_empty()
                && !Arc::ptr_eq(was, thread)
                && !presses
                    .iter()
                    .any(|press| !self.pressed.borrow().contains(press))
                && conversation.awaited().keeps_back()
        });
        if let Some(held) = held {
            return self.read(&held, running, version);
        }
        conversation.awaited().shown();
        *self.pressed.borrow_mut() = presses;
        self.read(thread, running, version)
    }

    /// Reads the thread's items as the store has them now: whether they moved. What streams is caught up with them, and a
    /// command that began to run is read for what it printed before it was listened to.
    pub fn read(&self, thread: &Arc<Thread>, running: bool, version: Option<i64>) -> bool {
        let moved = self.items.borrow_mut().read(thread);
        if moved || running != self.heard.running.get() {
            let items = self.items();
            self.heard.running.set(running);
            self.heard
                .streamed
                .borrow_mut()
                .show(Some(&self.thread_id), &items, None, version);
            let reads =
                self.heard
                    .outputs
                    .borrow_mut()
                    .show(Some(&self.thread_id), &items, running);
            self.read_outputs(reads);
        }
        moved
    }

    fn read_outputs(&self, reads: Vec<OutputRead>) {
        read_outputs(self.workspace.calls(), &self.heard, &self.scope, reads);
    }

    /// Its items, oldest first, as the store holds them.
    pub fn items(&self) -> Rc<Vec<ThreadItem>> {
        self.items.borrow().all.clone()
    }

    /// What the store's items say of what was sent: its copy took the window's place, or no session came to read it.
    fn follow<S: Head>(
        &self,
        conversation: &Conversation<S>,
        items: &Rc<Vec<ThreadItem>>,
        sendings: &mut Sendings,
    ) {
        let was = self.followed.replace(items.clone());
        if !Rc::ptr_eq(&was, items) {
            sendings.followed(&was, items);
        }
        // With no session nothing reads it, and a turn that runs may be another's; one idle or starting reads it next.
        let untaken = conversation
            .session()
            .is_none_or(|session| session.turn_running);
        // Read again, its head may have the session that was waited for.
        let released = self.released.take();
        if untaken {
            sendings.release(&released);
        }
        let mut unstarted = self.unstarted.borrow_mut();
        if !sendings.reads() && unstarted.is_none() {
            return;
        }
        (unstarted.get_or_insert_with(|| {
            let (head, released, scope) = (
                conversation.clone(),
                self.released.clone(),
                self.scope.clone(),
            );
            UnstartedSend::new(
                &self.scope,
                move || head.read_head(),
                move |moves| {
                    released.borrow_mut().extend(moves);
                    scope.changed();
                },
            )
        }))
        .see(untaken, items, sendings);
        if !sendings.reads() {
            *unstarted = None;
        }
    }

    /// Its items with the head's own among them, those the person took back marked so.
    pub fn shown<S: Head>(
        &self,
        conversation: &Conversation<S>,
        own: Option<&[ThreadItem]>,
        sendings: &mut Sendings,
    ) -> Rc<Vec<ThreadItem>> {
        let items = self.items();
        self.follow(conversation, &items, sendings);
        let with = own.and_then(|own| match with_heads_own(sendings, &items, own) {
            Cow::Borrowed(_) => None,
            Cow::Owned(with) => Some(self.with_own.items(with)),
        });
        let items = with.unwrap_or(items);
        if !items.iter().any(|item| conversation.withdrawn(id_of(item))) {
            return items;
        }
        self.marked.items(
            items
                .iter()
                .flat_map(|item| {
                    if conversation.withdrawn(id_of(item)) {
                        taken_back(std::slice::from_ref(item), id_of(item))
                    } else {
                        vec![item.clone()]
                    }
                })
                .collect(),
        )
    }

    /// The words its agent is saying that aren't an item yet, in order.
    pub fn streaming(&self, items: &[ThreadItem]) -> Streaming {
        let heard = self.heard.streamed.borrow().hearing().read();
        streaming_in_order(&streaming(&heard, items))
    }

    /// What its commands running have printed so far, by call.
    pub fn printed(&self, items: &[ThreadItem]) -> HashMap<String, OutputSoFar> {
        printed(&self.heard.outputs.borrow().hearing().read(), items)
            .into_iter()
            .collect()
    }

    /// The thread has earlier items the store doesn't hold.
    pub fn earlier(&self) -> bool {
        self.items
            .borrow()
            .of
            .as_ref()
            .is_some_and(|thread| !thread.held.whole)
    }

    /// The sequence of its last item, which what the person says is shown after.
    pub fn last_sequence(&self) -> f64 {
        self.items.borrow().all.last().map_or(0.0, sequence_of)
    }
}

/// Reads what each command printed so far, heard as it lands.
fn read_outputs(calls: &Calls, heard: &Rc<Heard>, scope: &Scope, reads: Vec<OutputRead>) {
    for read in reads {
        let calls = calls.clone();
        let (heard, telling) = (heard.clone(), scope.clone());
        scope.detach(async move {
            let answer = calls
                .call::<calls::ReadOutput>(ReadOutputPayload {
                    thread_id: read.thread_id.clone(),
                    item_id: read.item_id.clone(),
                    ..ReadOutputPayload::default()
                })
                .await;
            // Nothing to read yet, or the call ended meanwhile: what streams, or what was kept, shows it.
            if let Ok(output) = answer {
                heard
                    .outputs
                    .borrow_mut()
                    .read_landed(&read, &output.text, output.dropped.get());
                telling.streamed();
            }
        });
    }
}
