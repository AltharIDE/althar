//! A conversation's view model (the renderer's `shared/conversation/useConversation.ts`), the one every thread with a
//! composer stands on: a task's (and so an aside's, and an artifact's chat), and a project's coordinator's. Each screen
//! keeps what is its own around it: a task its steps, outputs and Ship, the coordinator its plans and cleared view.
//!
//! What differs from the renderer is where the items are: the window's store holds them (althar-store's `Thread`
//! screen, held while the screen shows), and what the person says shows there at once, as a press on the store
//! (`Workspace::press`) whose message is the window's copy until the store's arrives. What else the thread is, its head
//! (the agent working, what waits, who leads), is a read beside the store ([`ConversationOf::head`]), read again after
//! every press is answered, so a press is under way from the moment it is pressed until a read begun after its answer is
//! in: the renderer's `confirm`.
//!
//! Every press here goes the same way ([`Conversation::act`]): the line over the composer is cleared, the press is under
//! way by its key, the call goes, what failed is said there in words (`Failed::words`), and the head is read again.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::{Rc, Weak};

use althar_client::reads::{Heard, Place, Read, Watch, touches};
use althar_client::{Failed, Hearing, Press, Workspace, command_id};
use althar_contract::{
    Call, ContextUse, CoordinatorSnapshot, CoordinatorSnapshotAccepting, FieldAnswer,
    HeardLiveLaneEvent, Lane, SendPayload, SessionSummary, SwitchAgentPayload, ThreadSnapshot,
    calls,
};
use futures_lite::future::{BoxedLocal, FutureExt};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::awaited::{Awaited, Awaiting, caught_up};
use super::on_its_way::{OnItsWay, message_on_its_way};
use crate::model::{Scope, State, Task};
use crate::shared::composer::attachments::{Outgoing, sent_with};
use crate::shared::models::{Choice, running_on, upcoming_on};

/// What the person sends, or hands over with: the one press `pending` is of.
pub const SEND: &str = "send";

/// Any other: under way by this key, which nothing shows.
pub const PRESS: &str = "act";

/// What every conversation's head has, a task's and the coordinator's alike (the renderer's `Talk`).
pub trait Head: 'static {
    fn thread_id(&self) -> &str;
    fn session(&self) -> Option<&SessionSummary>;
    /// The runtime's placement for a new message.
    fn accepting(&self) -> Option<&CoordinatorSnapshotAccepting>;
    /// Where it was read, in the workspace's order: its thread's items show with it once the store stands there too.
    fn cursor(&self) -> i64 {
        0
    }
    /// The task it is of, whose own card moves its head too, as a task it waits for does.
    fn task_id(&self) -> Option<&str> {
        None
    }
    /// Whether a change to this place moves it, though it belongs to no thread, as its project's name or rules, or what
    /// the project runs, which every thread of it says.
    fn stands_at(&self, _place: &Place) -> bool {
        false
    }
    /// The head with what happens now in it, where it says that and this moves it: what its agent and Althar leave
    /// running, how full its agent's context is.
    fn heard(&self, _event: &HeardLiveLaneEvent) -> Option<Self>
    where
        Self: Sized,
    {
        None
    }
}

/// A session with what happens now on its thread in it: how full its agent's context is, and what it left running.
fn session_heard(
    session: Option<&SessionSummary>,
    thread_id: &str,
    event: &HeardLiveLaneEvent,
) -> Option<SessionSummary> {
    let mut next = session?.clone();
    match event {
        HeardLiveLaneEvent::Context(event) if event.thread_id == thread_id => {
            next.context = Some(ContextUse {
                used: event.used,
                size: event.size,
                ..ContextUse::default()
            });
        }
        HeardLiveLaneEvent::Background(event) if event.thread_id == thread_id => {
            next.background = event.background.clone();
        }
        _ => return None,
    }
    Some(next)
}

impl Head for ThreadSnapshot {
    fn thread_id(&self) -> &str {
        &self.thread_id
    }
    fn session(&self) -> Option<&SessionSummary> {
        self.session.as_ref()
    }
    fn accepting(&self) -> Option<&CoordinatorSnapshotAccepting> {
        self.accepting.as_ref()
    }
    fn cursor(&self) -> i64 {
        self.cursor
    }
    fn task_id(&self) -> Option<&str> {
        Some(&self.task.id)
    }
    fn stands_at(&self, place: &Place) -> bool {
        matches!(place, Place::Threads(project) if *project == self.project.id)
    }
    fn heard(&self, event: &HeardLiveLaneEvent) -> Option<ThreadSnapshot> {
        // What Althar runs of the project, whole each time: this task's, which the pill over the composer shows.
        if let HeardLiveLaneEvent::Launches(event) = event {
            if event.project_id != self.project.id {
                return None;
            }
            let mut next = self.clone();
            next.task.launches = event
                .launches
                .iter()
                .filter(|launch| launch.task_id.as_ref() == Some(&self.task.id))
                .cloned()
                .collect();
            return Some(next);
        }
        let session = session_heard(self.session.as_ref(), &self.thread_id, event)?;
        Some(ThreadSnapshot {
            session: Some(session),
            ..self.clone()
        })
    }
}

impl Head for CoordinatorSnapshot {
    fn thread_id(&self) -> &str {
        &self.thread_id
    }
    fn session(&self) -> Option<&SessionSummary> {
        self.session.as_ref()
    }
    fn accepting(&self) -> Option<&CoordinatorSnapshotAccepting> {
        self.accepting.as_ref()
    }
    fn cursor(&self) -> i64 {
        self.cursor
    }
    /// What is connected moves every coordinator's, too.
    fn stands_at(&self, place: &Place) -> bool {
        match place {
            Place::Coordinator(None) => true,
            Place::Threads(project) => *project == self.project.id,
            _ => false,
        }
    }
    fn heard(&self, event: &HeardLiveLaneEvent) -> Option<CoordinatorSnapshot> {
        // What Althar runs of the project, whole each time: Run's list, its count and what the header says of it.
        if let HeardLiveLaneEvent::Launches(event) = event {
            return (event.project_id == self.project.id).then(|| CoordinatorSnapshot {
                launches: event.launches.clone(),
                ..self.clone()
            });
        }
        let session = session_heard(self.session.as_ref(), &self.thread_id, event)?;
        Some(CoordinatorSnapshot {
            session: Some(session),
            ..self.clone()
        })
    }
}

/// A conversation as its screen has it: how its head is read, and what differs between screens.
pub struct ConversationOf<S> {
    /// Its head, without its items: a task's `GetThread` with no items, the coordinator's `GetCoordinator`.
    pub head: Read<S>,
    /// Its thread's id, where known before its head is read: a task's from the start, the coordinator's once it is read.
    pub thread_id: Option<String>,
    /// A model picked with no lead on the thread starts one on it, as a task's does; or waits for what the person says
    /// next, as the coordinator's does.
    pub pick_starts: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Talking {
    error: Option<String>,
    /// What failed, whose words the line says.
    failed: Option<Rc<Failed>>,
    /// The presses under way, by key, and how many of each.
    under: BTreeMap<Cow<'static, str>, usize>,
    /// Messages taken back from the queue, out of it from the press until a read of it says so.
    withdrawn: BTreeSet<String>,
    /// Messages on their way, by the command that sends them, which nothing can take back yet.
    sending: BTreeSet<String>,
    /// The last pick of who leads, until the read after it has landed.
    last_pick: Option<Choice>,
}

/// A conversation. Clones are the same.
pub struct Conversation<S: Head> {
    inner: Rc<Inner<S>>,
}

impl<S: Head> Clone for Conversation<S> {
    fn clone(&self) -> Self {
        Conversation {
            inner: self.inner.clone(),
        }
    }
}

struct Inner<S: Head> {
    workspace: Rc<Workspace>,
    of: ConversationOf<S>,
    head: Watch<S>,
    talking: State<Talking>,
    shown: Cell<bool>,
    /// The reads of its head its items wait for.
    awaited: Awaited,
    showing: RefCell<Showing<S>>,
    /// The changes heard are gathered a moment before its head is read for them.
    gathering: RefCell<Option<Task>>,
    /// Its listener on the feed, and on what happens now.
    hearing: Cell<Option<u64>>,
    _now: RefCell<Option<Hearing>>,
}

/// Which of its heads shows: one read again waits for the store to have its items as of when it was read.
struct Showing<S> {
    head: Option<Rc<S>>,
    /// The one that waits.
    waits: Option<Rc<S>>,
    /// How far the store is known to stand, or was waited for long enough.
    stands: i64,
    /// The wait under way is for one read here.
    until: i64,
}

impl<S: Head> Showing<S> {
    /// The head to show, `newest` the last read or pressed. What the person presses on the one that waits shows at once.
    fn of(&mut self, newest: Rc<S>) -> Rc<S> {
        let pressed = (self.waits.as_ref())
            .is_some_and(|waits| !Rc::ptr_eq(waits, &newest) && waits.cursor() == newest.cursor());
        let was = self.head.as_ref().filter(|was| {
            !pressed
                && was.thread_id() == newest.thread_id()
                && newest.cursor() > was.cursor().max(self.stands)
        });
        if let Some(was) = was {
            let was = was.clone();
            self.waits = Some(newest);
            return was;
        }
        self.waits = None;
        self.head = Some(newest.clone());
        newest
    }
}

impl<S: Head> Drop for Inner<S> {
    fn drop(&mut self) {
        if let Some(id) = self.hearing.take() {
            self.workspace.feed().unlisten(id);
        }
    }
}

/// How long changes are gathered before the head is read for them, in milliseconds.
pub const GATHER: u64 = 25;

/// A command's payload, with its command's id made by the window.
pub(crate) fn command<C: Call>(mut payload: Value) -> Result<C::Payload, Failed>
where
    C::Payload: DeserializeOwned,
{
    if let Value::Object(fields) = &mut payload {
        fields.insert("commandId".into(), Value::String(command_id()));
    }
    serde_json::from_value(payload).map_err(|_| Failed::not_sent())
}

impl<S: Head> Conversation<S> {
    pub fn new(
        workspace: Rc<Workspace>,
        of: ConversationOf<S>,
        scope: &Scope,
        shown: bool,
    ) -> Conversation<S> {
        let told = scope.clone();
        let head = workspace
            .reads()
            .watch(&of.head, shown, move || told.changed());
        let conversation = Conversation {
            inner: Rc::new(Inner {
                workspace,
                of,
                head,
                talking: State::new(Talking::default(), scope),
                shown: Cell::new(shown),
                awaited: Awaited::new(scope),
                showing: RefCell::new(Showing {
                    head: None,
                    waits: None,
                    stands: 0,
                    until: 0,
                }),
                gathering: RefCell::new(None),
                hearing: Cell::new(None),
                _now: RefCell::new(None),
            }),
        };
        conversation.hear();
        conversation
    }

    /// Hears what moves its head, while it shows: a change of its thread other than an item's, which the store has, or
    /// of its task's card, or of its project, read for once gathered; and what happens now in it, put in the head as it comes.
    fn hear(&self) {
        let heard_by = |inner: &Weak<Inner<S>>| {
            inner
                .upgrade()
                .filter(|inner| inner.shown.get())
                .map(|inner| Conversation { inner })
        };
        let weak = Rc::downgrade(&self.inner);
        let id = self.inner.workspace.feed().listen(move |heard| {
            let Heard::Changed { touching, .. } = heard else {
                return;
            };
            let Some(conversation) = heard_by(&weak) else {
                return;
            };
            let thread = conversation.thread_id();
            let own = thread.is_some()
                && touching.thread_id == thread
                && touching.aggregate_type != "thread_item";
            let card = touching.aggregate_type == "card"
                && conversation
                    .head()
                    .is_some_and(|head| head.task_id() == Some(touching.aggregate_id.as_str()));
            let project = || {
                let places = touches(touching);
                (conversation.head())
                    .is_some_and(|head| places.iter().any(|place| head.stands_at(place)))
            };
            if own || card || project() {
                conversation.gather();
            }
        });
        self.inner.hearing.set(Some(id));
        let weak = Rc::downgrade(&self.inner);
        let now = self.inner.workspace.live().listen(move |event| {
            let Some(conversation) = heard_by(&weak) else {
                return;
            };
            let inner = &conversation.inner;
            if let Some(next) = inner.head.data().and_then(|head| head.heard(event)) {
                inner
                    .workspace
                    .reads()
                    .set::<S>(&inner.of.head.key, move |_| Some(next));
                // Not a press: one that waits waits on, with it.
                let mut showing = inner.showing.borrow_mut();
                if showing.waits.is_some() {
                    showing.waits = inner.head.data();
                }
            }
        });
        *self.inner._now.borrow_mut() = Some(now);
    }

    /// Reads its head in a moment, once for the changes gathered meanwhile.
    fn gather(&self) {
        let mut gathering = self.inner.gathering.borrow_mut();
        if gathering.is_some() {
            return;
        }
        let scope = self.inner.talking.scope().clone();
        let weak = Rc::downgrade(&self.inner);
        let clock = scope.clone();
        // Its items wait from now for the head this moved, which the store may hear the items of before it is read.
        let awaiting = self.inner.awaited.begin();
        *gathering = Some(scope.spawn(async move {
            clock.sleep(GATHER).await;
            let Some(inner) = weak.upgrade() else { return };
            let done = inner.gathering.borrow_mut().take();
            // It runs to its end though it is no longer held.
            if let Some(done) = done {
                done.detach();
            }
            Conversation { inner }.read_awaited(awaiting).await;
        }));
    }

    /// Shown or hidden with its screen: hidden, its head goes behind, and is read again as it shows.
    pub fn set_shown(&self, shown: bool) {
        self.inner.shown.set(shown);
        self.inner.head.set_shown(shown);
    }

    /// The head as read, none before it is: read again, the one before it until the store has its items as of then too, so
    /// a turn never runs while what it took still waits in the queue.
    pub fn head(&self) -> Option<Rc<S>> {
        let newest = self.inner.head.data()?;
        let mut showing = self.inner.showing.borrow_mut();
        let head = showing.of(newest);
        let wait = (showing.waits.as_ref()).map(|waits| waits.cursor());
        if let Some(cursor) = wait.filter(|cursor| *cursor > showing.until) {
            showing.until = cursor;
            drop(showing);
            let standing = self.stands_at(head.thread_id(), cursor);
            self.inner.talking.scope().detach(standing);
        }
        Some(head)
    }

    /// Done once the store has the thread's items as of `cursor`, or was waited for long enough: a head read there shows.
    fn stands_at(&self, thread_id: &str, cursor: i64) -> BoxedLocal<()> {
        let scope = self.inner.talking.scope().clone();
        let weak = Rc::downgrade(&self.inner);
        let workspace = self.inner.workspace.clone();
        let thread_id = thread_id.to_owned();
        async move {
            caught_up(workspace, scope.clone(), thread_id, cursor).await;
            let Some(inner) = weak.upgrade() else { return };
            let mut showing = inner.showing.borrow_mut();
            if cursor > showing.stands {
                showing.stands = cursor;
                let waited = showing.waits.is_some();
                drop(showing);
                inner.awaited.stands();
                if waited {
                    scope.changed();
                }
            }
        }
        .boxed_local()
    }

    /// The thread's id, once known.
    pub fn thread_id(&self) -> Option<String> {
        self.head()
            .map(|head| head.thread_id().to_owned())
            .or_else(|| self.inner.of.thread_id.clone())
    }

    /// The session holding the thread, as its head was read.
    pub fn session(&self) -> Option<SessionSummary> {
        self.head().and_then(|head| head.session().cloned())
    }

    /// What went wrong, as the line over the composer says it: what was pressed, else why its head couldn't be read.
    pub fn error(&self) -> Option<String> {
        (self.inner.talking)
            .read(|talking| talking.error.clone())
            .or_else(|| self.inner.head.failed().map(|failed| failed.words()))
    }

    /// What failed, while the line still says it: what puts it right may be offered beside it.
    pub fn failed(&self) -> Option<Rc<Failed>> {
        let failed = (self.inner.talking).read(|talking| {
            let error = talking.error.clone()?;
            Some((error, talking.failed.clone()?))
        });
        failed
            .filter(|(error, failed)| *error == failed.words())
            .map(|(_, failed)| failed)
    }

    pub fn dismiss_error(&self) {
        self.inner
            .talking
            .update_if(|talking| talking.error.take().is_some());
    }

    /// No session is on its thread, as its head says.
    pub fn session_absent(&self) -> bool {
        self.head().is_some_and(|head| head.session().is_none())
    }

    /// What the person said is on its way, or the agent it starts: until the thread's head is read again after it.
    pub fn pending(&self) -> bool {
        self.busy().contains(SEND)
    }

    /// The presses under way, by key: a kind of press, with what it is on where there are several (a pull request).
    pub fn busy(&self) -> BTreeSet<Cow<'static, str>> {
        self.inner
            .talking
            .read(|talking| talking.under.keys().cloned().collect())
    }

    /// A message taken back from the queue, out of it until a read says so.
    pub fn withdrawn(&self, item_id: &str) -> bool {
        self.inner
            .talking
            .read(|talking| talking.withdrawn.contains(item_id))
    }

    /// A message still on its way, by its command: nothing takes it back yet.
    pub fn is_sending(&self, item_id: &str) -> bool {
        self.inner
            .talking
            .read(|talking| talking.sending.contains(item_id))
    }

    /// Reads the head again, at once: done once it is in.
    pub fn read_head(&self) -> BoxedLocal<()> {
        self.read_awaited(self.inner.awaited.begin())
    }

    /// What its items wait for: they never show new work under the head before it.
    pub fn awaited(&self) -> &Awaited {
        &self.inner.awaited
    }

    fn read_awaited(&self, awaiting: Awaiting) -> BoxedLocal<()> {
        let reads = self.inner.workspace.reads().clone();
        let read = self.inner.of.head.clone();
        let conversation = self.clone();
        async move {
            // A read under way may have begun before what moved it.
            if let Ok(head) = reads.fetch_since(&read, Lane::Immediate).await {
                conversation
                    .stands_at(head.thread_id(), head.cursor())
                    .await;
            }
            drop(awaiting);
        }
        .boxed_local()
    }

    fn mark(&self, which: Cow<'static, str>, by: isize) {
        self.inner.talking.update(|talking| {
            let count = talking.under.entry(which.clone()).or_default();
            *count = count.saturating_add_signed(by);
            if *count == 0 {
                talking.under.remove(&which);
            }
        });
    }

    /// Says what went wrong, over the composer.
    pub fn fail(&self, failed: &Failed) {
        let words = failed.words();
        let failed = Rc::new(failed.clone());
        self.inner.talking.update(|talking| {
            talking.error = Some(words);
            talking.failed = Some(failed);
        });
    }

    /// Runs a call as a press: the line cleared and the press under way by `which` before this returns, the call sent
    /// behind it, what failed said, and the head read again; under way until that read is in. Whether it went.
    pub fn act(
        &self,
        which: impl Into<Cow<'static, str>>,
        call: impl Future<Output = Result<(), Failed>> + 'static,
    ) -> BoxedLocal<bool> {
        let which = which.into();
        self.inner.talking.update(|talking| talking.error = None);
        self.mark(which.clone(), 1);
        let conversation = self.clone();
        async move {
            let went = match call.await {
                Ok(()) => true,
                Err(failed) => {
                    conversation.fail(&failed);
                    false
                }
            };
            conversation.read_head().await;
            conversation.mark(which, -1);
            went
        }
        .boxed_local()
    }

    /// A call of the workspace's, as a press's send.
    pub(crate) fn call<C: Call>(&self, payload: Value) -> BoxedLocal<Result<(), Failed>>
    where
        C::Payload: DeserializeOwned,
        C::Success: 'static,
    {
        let calls = self.inner.workspace.calls().clone();
        async move {
            let payload = command::<C>(payload)?;
            calls.call::<C>(payload).await.map(|_| ())
        }
        .boxed_local()
    }

    /// Runs `press` to its end on the scope, nothing holding it: a press goes whether or not its screen stays.
    pub fn go(&self, press: BoxedLocal<bool>) {
        self.inner.talking.scope().detach(async move {
            press.await;
        });
    }

    /// What the person says, shown at once after the thread's last item as the window's copy until the store's arrives,
    /// and gone again if Althar doesn't take it: whether it has it. `after` is the sequence of the last item held.
    pub fn say(&self, body: &str, now: bool, after: f64) -> BoxedLocal<bool> {
        self.say_with(body, now, after, &Outgoing::default(), None, None)
    }

    /// The same, with what goes with it (`outgoing`), `first` done before it goes, where a task is reopened for it, and
    /// `then` once Althar has it, which starts the lead that reads it: one that doesn't start is said, and what was said
    /// waits in the queue for the next.
    pub fn say_with(
        &self,
        body: &str,
        now: bool,
        after: f64,
        outgoing: &Outgoing,
        first: Option<BoxedLocal<Result<(), Failed>>>,
        then: Option<BoxedLocal<Result<(), Failed>>>,
    ) -> BoxedLocal<bool> {
        let Some(thread_id) = self.thread_id() else {
            return async { false }.boxed_local();
        };
        let disposition = if now {
            "interrupt_and_continue"
        } else {
            "after_current"
        };
        let made = command::<calls::Send>(with_outgoing(
            json!({ "threadId": thread_id, "body": body, "disposition": disposition }),
            outgoing,
        ));
        let Ok(payload) = made else {
            return async { false }.boxed_local();
        };
        let thread = thread_id.clone();
        let words = body.to_owned();
        // Where the runtime says it will wait, or a turn runs, it is in the queue from its first frame.
        let head = self.head();
        let waits = !now
            && head.as_ref().is_some_and(|head| {
                head.session().is_some_and(|session| session.turn_running)
                    || head.accepting() == Some(&CoordinatorSnapshotAccepting::Queued)
            });
        crate::shared::items::model::trial_says(format!("SEND waits {waits} accepting {:?} session {:?}", head.as_ref().map(|h| h.accepting().map(|a| a.as_str().to_owned())), head.as_ref().map(|h| h.session().map(|s| (s.turn_running, s.held, s.state.clone())))));
        let sent = OnItsWay {
            queued: waits,
            interrupting: now
                && head
                    .and_then(|head| head.session().map(|session| session.turn_running))
                    .unwrap_or_default(),
            pictures: outgoing.pictures.clone(),
            files: outgoing.attached.clone(),
            // The time of day, which the runtime's clock, counting from the window's start, doesn't say.
            at: althar_words::clock::now().to_string(),
        };
        let press = Press::<calls::Send>::new(
            move |command_id| SendPayload {
                command_id: command_id.to_owned(),
                ..payload
            },
            move |command_id| {
                message_on_its_way(&thread, command_id, &words, after + 1.0, &sent)
                    .into_iter()
                    .collect()
            },
        );
        self.on_its_way(press, outgoing, first, then)
    }

    /// Sends a press that shows a message, under way until its answer is shown: whether Althar has the message, once
    /// `first` went.
    fn on_its_way<C: Call>(
        &self,
        press: Press<C>,
        outgoing: &Outgoing,
        first: Option<BoxedLocal<Result<(), Failed>>>,
        then: Option<BoxedLocal<Result<(), Failed>>>,
    ) -> BoxedLocal<bool> {
        let sending = press.command_id().to_owned();
        self.inner.talking.update(|talking| {
            talking.sending.insert(sending.clone());
        });
        let pressed = self.inner.workspace.press_after(first, press);
        let conversation = self.clone();
        let has = Rc::new(Cell::new(false));
        let taken = has.clone();
        let accepted = outgoing.on_accepted.clone();
        let acting = self.act(SEND, async move {
            let sent = pressed.await;
            conversation.inner.talking.update(|talking| {
                talking.sending.remove(&sending);
            });
            sent?;
            taken.set(true);
            if let Some(accepted) = accepted {
                accepted();
            }
            match then {
                Some(then) => then.await,
                None => Ok(()),
            }
        });
        async move {
            acting.await;
            has.get()
        }
        .boxed_local()
    }

    /// Says something now, interrupting the agent: after what it is doing, it reads this first.
    pub fn send_now(&self, body: &str, after: f64) -> BoxedLocal<bool> {
        self.say(body, true, after)
    }

    /// Takes back a message still waiting its turn: out of the queue at once, false for one still on its way. Where the
    /// agent already had it, it comes back as it was, the line says why, and `refused` is called.
    pub fn take_back(&self, item_id: &str, refused: impl FnOnce() + 'static) -> bool {
        if self.is_sending(item_id) {
            return false;
        }
        self.inner.talking.update(|talking| {
            talking.error = None;
            talking.withdrawn.insert(item_id.to_owned());
        });
        let taking = self.call::<calls::TakeBack>(json!({ "itemId": item_id }));
        let conversation = self.clone();
        let item = item_id.to_owned();
        self.inner.talking.scope().detach(async move {
            if let Err(failed) = taking.await {
                conversation.inner.talking.update(|talking| {
                    talking.withdrawn.remove(&item);
                });
                conversation.fail(&failed);
                refused();
            }
        });
        true
    }

    /// Sends a message waiting its turn now, interrupting the agent, with what it went with (`outgoing`): out of the queue
    /// and said again at once, taken back first, so one the agent already read is never said twice and stays where it was.
    /// Where Althar didn't take it after, `unsent` puts it back to send again.
    pub fn send_queued_now(
        &self,
        item_id: &str,
        body: &str,
        after: f64,
        outgoing: &Outgoing,
        unsent: impl FnOnce() + 'static,
    ) {
        if self.is_sending(item_id) || self.thread_id().is_none() {
            return;
        }
        self.inner.talking.update(|talking| {
            talking.error = None;
            talking.withdrawn.insert(item_id.to_owned());
        });
        let taking = self.call::<calls::TakeBack>(json!({ "itemId": item_id }));
        let taken = Rc::new(Cell::new(false));
        let first = {
            let (conversation, item, taken) = (self.clone(), item_id.to_owned(), taken.clone());
            async move {
                let went = taking.await;
                if went.is_ok() {
                    taken.set(true);
                } else {
                    conversation.inner.talking.update(|talking| {
                        talking.withdrawn.remove(&item);
                    });
                }
                went
            }
            .boxed_local()
        };
        let saying = self.say_with(body, true, after, outgoing, Some(first), None);
        self.inner.talking.scope().detach(async move {
            if !saying.await && taken.get() {
                unsent();
            }
        });
    }

    /// Hands the conversation to another agent with what the person says and what goes with it (`outgoing`): its first
    /// turn, after its brief, shown at once after `after` as a send is, never in the queue.
    pub fn hand_over(
        &self,
        choice: &Choice,
        body: &str,
        after: f64,
        outgoing: &Outgoing,
    ) -> BoxedLocal<bool> {
        let Some(thread_id) = self.thread_id() else {
            return async { false }.boxed_local();
        };
        let made = command::<calls::SwitchAgent>(with_outgoing(
            start_of(&thread_id, choice, Some(body)),
            outgoing,
        ));
        let Ok(payload) = made else {
            return async { false }.boxed_local();
        };
        let words = body.to_owned();
        let sent = OnItsWay {
            queued: false,
            interrupting: false,
            pictures: outgoing.pictures.clone(),
            files: outgoing.attached.clone(),
            at: althar_words::clock::now().to_string(),
        };
        let press = Press::<calls::SwitchAgent>::new(
            move |command_id| SwitchAgentPayload {
                command_id: command_id.to_owned(),
                ..payload
            },
            move |command_id| {
                message_on_its_way(&thread_id, command_id, &words, after + 1.0, &sent)
                    .into_iter()
                    .collect()
            },
        );
        self.on_its_way(press, outgoing, None, None)
    }

    /// Tries the agent's last turn again, where it failed: what the person said in it goes again. On its way as a send
    /// is.
    pub fn try_again(&self) {
        if let Some(thread_id) = self.thread_id() {
            let call = self.call::<calls::TryAgain>(json!({ "threadId": thread_id }));
            self.go(self.act(SEND, call));
        }
    }

    /// Has the agent compact its context, after what it was told before.
    pub fn compact(&self) {
        self.go(self.compacts());
    }

    /// The same: whether it went through.
    pub fn compacts(&self) -> BoxedLocal<bool> {
        let Some(thread_id) = self.thread_id() else {
            return async { false }.boxed_local();
        };
        let call = self.call::<calls::CompactContext>(json!({ "threadId": thread_id }));
        self.act(PRESS, call)
    }

    /// Puts the agent on the model and effort chosen (the lead's `choose`): whether it was taken, for the picker to go
    /// back to what it was if not. While the agent holds the thread, or another session takes it over, the choice moves
    /// the lead from what it was last picked to, else what the runtime holds for its next turn, else what it is on; one
    /// the runtime no longer holds is started, where the screen's picks start one.
    pub fn choose(&self, choice: Choice) -> BoxedLocal<bool> {
        self.inner.talking.update(|talking| talking.error = None);
        let conversation = self.clone();
        async move {
            let session = conversation.session();
            let thread = conversation.thread_id();
            let last = conversation
                .inner
                .talking
                .read(|talking| talking.last_pick.clone());
            let moved = match (&thread, &session) {
                (Some(thread), Some(session)) if session.held || session.handover == Some(true) => {
                    let from = last
                        .clone()
                        .or_else(|| upcoming_on(session))
                        .unwrap_or_else(|| running_on(session));
                    let holding = last.unwrap_or_else(|| running_on(session));
                    conversation
                        .inner
                        .talking
                        .update(|talking| talking.last_pick = Some(choice.clone()));
                    conversation.move_to(thread, &from, &choice, &holding).await
                }
                (Some(thread), _) if conversation.inner.of.pick_starts => {
                    conversation
                        .call::<calls::StartSession>(start_of(thread, &choice, None))
                        .await
                }
                _ => Ok(()),
            };
            let taken = match moved {
                Ok(()) => true,
                Err(failed) => {
                    conversation.fail(&failed);
                    false
                }
            };
            // The runtime has it as who leads next, or the lead as it was: read now, so the picker is told by the thread.
            conversation.read_head().await;
            conversation.inner.talking.update_if(|talking| {
                let last = talking.last_pick.as_ref() == Some(&choice);
                if last {
                    talking.last_pick = None;
                }
                last
            });
            taken
        }
        .boxed_local()
    }

    /// Puts a running thread on what the person chose (`moveTo`): another agent takes over by a switch; the same agent
    /// again keeps its session and is moved to the model and effort picked. Each call names its agent.
    async fn move_to(
        &self,
        thread: &str,
        current: &Choice,
        next: &Choice,
        holding: &Choice,
    ) -> Result<(), Failed> {
        let agent = &next.agent_id;
        if *agent != current.agent_id && *agent != holding.agent_id {
            return self
                .call::<calls::SwitchAgent>(start_of(thread, next, None))
                .await;
        }
        // Back from another agent waiting to take over: what is picked now takes its place, all of it.
        let back = *agent != current.agent_id;
        let model = next
            .model
            .clone()
            .or_else(|| back.then(|| holding.model.clone()).flatten());
        let effort = next
            .effort
            .clone()
            .or_else(|| back.then(|| holding.effort.clone()).flatten());
        if back && model.is_none() && effort.is_none() {
            self.call::<calls::SetAgent>(json!({ "threadId": thread, "agentId": agent }))
                .await?;
        }
        if let Some(model) = model.filter(|model| back || Some(model) != current.model.as_ref()) {
            self.call::<calls::SetModel>(
                json!({ "threadId": thread, "agentId": agent, "model": model }),
            )
            .await?;
        }
        if let Some(effort) =
            effort.filter(|effort| back || Some(effort) != current.effort.as_ref())
        {
            self.call::<calls::SetEffort>(
                json!({ "threadId": thread, "agentId": agent, "effort": effort }),
            )
            .await?;
        }
        Ok(())
    }

    /// Answers the agent's question: what went wrong, in words, or none when it went through.
    pub fn answer_question(
        &self,
        attention_id: &str,
        answers: BTreeMap<String, FieldAnswer>,
    ) -> BoxedLocal<Option<String>> {
        let call = self.call::<calls::AnswerQuestion>(
            json!({ "attentionId": attention_id, "answers": answers }),
        );
        async move { call.await.err().map(|failed| failed.words()) }.boxed_local()
    }

    /// Files an issue the agent drafted, as its card showed it (`revision`); `at_once` says to the agent, once this one
    /// went, that the rest are filed at once.
    pub fn file_issue_draft(&self, draft_id: &str, revision: Option<i64>, at_once: bool) {
        let mut payload = json!({ "draftId": draft_id });
        if let Some(revision) = revision {
            payload["revision"] = json!(revision);
        }
        let filing = self.call::<calls::FileIssueDraft>(payload);
        let preferring = (at_once).then(|| self.thread_id()).flatten().map(|thread| {
            self.call::<calls::PreferIssueCards>(json!({ "threadId": thread, "atOnce": true }))
        });
        self.go(self.act(PRESS, async move {
            filing.await?;
            if let Some(preferring) = preferring {
                preferring.await?;
            }
            Ok(())
        }));
    }

    /// Changes an issue drafted: done once the runtime has it, or said why not.
    pub fn change_issue_draft(
        &self,
        draft_id: &str,
        title: &str,
        body: &str,
        labels: &[String],
    ) -> BoxedLocal<bool> {
        let call = self.call::<calls::ChangeIssueDraft>(
            json!({ "draftId": draft_id, "title": title, "body": body, "labels": labels }),
        );
        self.act(PRESS, call)
    }

    pub fn discard_issue_draft(&self, draft_id: &str) {
        let call = self.call::<calls::DiscardIssueDraft>(json!({ "draftId": draft_id }));
        self.go(self.act(PRESS, call));
    }

    /// Changes a review its lead drafted of someone else's pull request, as `edit` says: its verdict, its summary, or
    /// comments of it, kept or reworded.
    pub fn change_review_draft(&self, draft_id: &str, mut edit: Value) -> BoxedLocal<bool> {
        edit["draftId"] = json!(draft_id);
        self.act(PRESS, self.call::<calls::ChangeReviewDraft>(edit))
    }

    /// Posts a review as its card showed it (`revision`), which Althar refuses where it changed since. With the
    /// `automation` that drafted it, its next reviews post themselves, once this one went.
    pub fn post_review(&self, draft_id: &str, revision: Option<i64>, automation: Option<&str>) {
        let mut post = json!({ "draftId": draft_id });
        if let Some(revision) = revision {
            post["revision"] = json!(revision);
        }
        let post = self.call::<calls::PostReviewDraft>(post);
        let then = automation.map(|id| {
            self.call::<calls::SetAutomationPostsReviews>(json!({ "automationId": id, "on": true }))
        });
        self.go(self.act(PRESS, async move {
            post.await?;
            match then {
                Some(then) => then.await,
                None => Ok(()),
            }
        }));
    }

    pub fn discard_review(&self, draft_id: &str) {
        let call = self.call::<calls::DiscardReviewDraft>(json!({ "draftId": draft_id }));
        self.go(self.act(PRESS, call));
    }

    /// Applies changes to an issue the agent or Althar proposed.
    pub fn apply_issue_changes(&self, changes_id: &str) {
        let call = self.call::<calls::ApplyIssueChanges>(json!({ "changesId": changes_id }));
        self.go(self.act(PRESS, call));
    }

    pub fn discard_issue_changes(&self, changes_id: &str) {
        let call = self.call::<calls::DiscardIssueChanges>(json!({ "changesId": changes_id }));
        self.go(self.act(PRESS, call));
    }

    /// From an issue card: issues filed and changed at once from now on, or each on a card first, said to the agent.
    pub fn prefer_issue_cards(&self, at_once: bool) {
        if let Some(thread) = self.thread_id() {
            let call = self
                .call::<calls::PreferIssueCards>(json!({ "threadId": thread, "atOnce": at_once }));
            self.go(self.act(PRESS, call));
        }
    }

    /// Stops a run whose card is in the thread.
    pub fn stop_launch(&self, id: &str) {
        let call = self.call::<calls::StopLaunch>(json!({ "id": id }));
        self.go(self.act(PRESS, call));
    }

    /// Clears a run that ended from the thread.
    pub fn clear_launch(&self, id: &str) {
        let call = self.call::<calls::ClearLaunch>(json!({ "id": id }));
        self.go(self.act(PRESS, call));
    }
}

/// What starts an agent on a thread as chosen (`startOf`); without a model or effort, the agent's own. With `body`,
/// what the person says goes with it, as its first turn.
pub fn start_of(thread_id: &str, choice: &Choice, body: Option<&str>) -> Value {
    let mut start = json!({ "threadId": thread_id, "agentId": choice.agent_id });
    if let Some(model) = &choice.model {
        start["model"] = json!(model);
    }
    if let Some(effort) = &choice.effort {
        start["effort"] = json!(effort);
    }
    if let Some(body) = body {
        start["body"] = json!(body);
    }
    start
}

/// A send's payload with what goes with it: its images, files, comments and its being dictated, each only where it has
/// any.
pub fn with_outgoing(mut payload: Value, outgoing: &Outgoing) -> Value {
    let with = sent_with(Some(outgoing));
    if !with.images.is_empty() {
        payload["images"] = json!(with.images);
    }
    if !with.files.is_empty() {
        payload["files"] = json!(with.files);
    }
    if with.dictated {
        payload["dictated"] = json!(true);
    }
    if !with.comments.is_empty() {
        payload["comments"] = json!(with.comments);
    }
    if !with.canvas_comments.is_empty() {
        payload["canvasComments"] = json!(with.canvas_comments);
    }
    payload
}
