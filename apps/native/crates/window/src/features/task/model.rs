//! A task's view model (the renderer's `features/task/useTask.ts`): its conversation, as every thread with a composer has
//! it (`shared::conversation`), and what is the task's own: answering its calls, and steering its course, start its plan
//! now, stop it, resume it, abandon it, reopen it, ship it.
//!
//! Its items are the store's, read as the contract's; its head is the conversation's. What a press shows of the task is
//! held over the head as read until a head read after its answer is in (`shows`), so a read from before never takes it
//! back. What its lead is saying and what its commands print are heard while it shows, and held apart.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use althar_client::reads::{Watch, keys};
use althar_client::{Failed, Hearing, Workspace};
use althar_contract::{
    AgentModels, AgentStatus, AlwaysScope, Call, HeardEventStreamingKind, HeardLiveLaneEvent,
    ReadOutputPayload, SessionSummary, ShipRoute, ShipStop, ShipUnderWay, Status, TaskAction,
    TaskPhase, ThreadGoalSetBy, ThreadItem, ThreadSnapshot, ThreadSnapshotTask, calls,
};
use althar_store::screens::Thread;
use althar_store::store::Shown as Kept;
use althar_words::words;
use futures_lite::future::{BoxedLocal, FutureExt};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::goal::{GoalChange, next_goal};
use crate::model::{Scope, State};
use crate::shared::calls::unmoved_why;
use crate::shared::composer::attachments::{Attachments, Outgoing, Said};
use crate::shared::composer::comments::Comments;
use crate::shared::composer::crops::MemoryCrops;
use crate::shared::composer::drafts::{Drafts, draft_key};
use crate::shared::conversation::composer::{Composer, Queued as QueuedMessage};
use crate::shared::conversation::lead::{Choose, Lead};
use crate::shared::conversation::model::command;
use crate::shared::conversation::picks::Picks;
use crate::shared::conversation::{Conversation, ConversationOf, start_of};
use crate::shared::items::handed::OutputSoFar;
use crate::shared::items::images::Previews;
use crate::shared::items::model::{
    Accepting, Sendings, Session, id_of, reading_locally_of, reading_now, with_heads_own,
};
use crate::shared::items::outputs::{Outputs, Read as OutputRead, printed};
use crate::shared::items::streamed::{About, StreamedWords, streaming};
use crate::shared::models::agents::can_pick;
use crate::shared::models::model_names::ModelNames;
use crate::shared::models::{Choice, upcoming_on};
use crate::shared::thread::blocks::{ThreadSource, streaming_in_order};
use crate::shared::thread::lines::fold_lines::fold_lines;
use crate::shared::thread::model::StreamedKind;
use crate::shared::thread::rounds::{RoundBlock, rounds_of};
use crate::shared::thread::turn_time::turns_by_id;
use crate::shared::words::{ago, clock};
use crate::state::Saved;

/// The task's own presses that show as busy, each by its key.
pub mod presses {
    pub const UNDO: &str = "undo";
    pub const ABANDON: &str = "abandon";
    pub const ATTACH: &str = "attach";
    pub const FILE_ISSUES: &str = "file-issues";
    /// Any other: what it changes is read again, and nothing shows it as working.
    pub const ACT: &str = "act";
}

/// The presses on its outputs, by key (`outputs/actions.ts`).
pub mod doing {
    pub const SHIP: &str = "ship";
    pub const ACCEPT: &str = "accept";
    pub const PUSH: &str = "push";
    pub const MARK_READY: &str = "mark-ready";
    pub const OPEN_CHANGE: &str = "open-change";
    pub const MERGE_HERE: &str = "merge-here";
    pub const PUSH_HERE: &str = "push-here";
    pub const PUSH_BRANCH: &str = "push-branch";
    pub const FIX_AFTER_MERGE: &str = "fix-after-merge";
    pub const LEAVE_AFTER_MERGE: &str = "leave-after-merge";
    pub const MARK_DONE: &str = "mark-done";
    pub const KEEP: &str = "keep";
    pub const PUSH_FROM_WORKER: &str = "push-from-worker";
}

type Change = Rc<dyn Fn(&mut ThreadSnapshotTask)>;

/// What a press shows of the task before the runtime says so, and the setting it changes: once a press is confirmed, an
/// earlier one of the same setting still waiting for its answer shows no more, as the later is what the person wants.
#[derive(Clone)]
struct Showing {
    id: u64,
    setting: Option<&'static str>,
    show: Change,
}

/// What the window keeps for every task's composer: their drafts, the comments gathered, and what it sent.
#[derive(Clone)]
pub struct Composing {
    pub drafts: Drafts,
    pub comments: Comments,
    pub previews: Rc<RefCell<Previews>>,
    pub sendings: Rc<RefCell<Sendings>>,
}

impl Composing {
    pub fn new(saved: &Saved, scope: &Scope) -> Composing {
        let drafts = Drafts::new(saved, scope);
        Composing {
            comments: Comments::new(saved, &drafts, MemoryCrops::new(), scope),
            drafts,
            previews: Rc::default(),
            sendings: Rc::default(),
        }
    }
}

/// A thread's items as the contract has them, each read once for its object.
#[derive(Default)]
struct Items {
    made: HashMap<String, (Kept, Option<ThreadItem>)>,
    of: Option<Arc<Thread>>,
    all: Rc<Vec<ThreadItem>>,
}

impl Items {
    fn read(&mut self, thread: &Arc<Thread>) -> bool {
        if self.of.as_ref().is_some_and(|was| Arc::ptr_eq(was, thread)) {
            return false;
        }
        let mut made = HashMap::with_capacity(thread.items.len());
        let mut all = Vec::with_capacity(thread.items.len());
        for object in &thread.items {
            let kept = match self.made.remove(object.id()) {
                Some(kept) if Arc::ptr_eq(&kept.0, object) => kept,
                _ => {
                    let item = object
                        .item()
                        .and_then(|item| serde_json::from_value(item.clone()).ok());
                    (object.clone(), item)
                }
            };
            all.extend(kept.1.clone());
            made.insert(object.id().to_owned(), kept);
        }
        self.made = made;
        self.all = Rc::new(all);
        self.of = Some(thread.clone());
        true
    }
}

/// A task's view model.
pub struct TaskModel {
    workspace: Rc<Workspace>,
    thread_id: String,
    scope: Scope,
    conversation: Conversation<ThreadSnapshot>,
    lead: Lead,
    composer: Composer<ThreadSnapshot>,
    images: Attachments,
    composing: Composing,
    draft: String,
    status: Watch<Status>,
    models: Watch<Vec<AgentModels>>,
    items: RefCell<Items>,
    heard: Rc<Heard>,
    shows: State<Vec<Showing>>,
    pressed: Cell<u64>,
    ship_pressed: State<Option<ShipUnderWay>>,
    shown: Cell<bool>,
    seen: Cell<bool>,
    _live: Hearing,
    rewatched: u64,
}

/// What is heard now of the thread, apart from its items.
struct Heard {
    streamed: RefCell<StreamedWords>,
    outputs: RefCell<Outputs>,
    /// Its commands running, as last read.
    running: Cell<bool>,
}

impl Drop for TaskModel {
    fn drop(&mut self) {
        self.workspace.feed().unrewatched(self.rewatched);
    }
}

fn session_of(session: Option<&SessionSummary>) -> Option<Session<'_>> {
    session.map(|session| Session {
        turn_running: session.turn_running,
        held: session.held,
        state: &session.state,
    })
}

impl TaskModel {
    pub fn new(
        workspace: Rc<Workspace>,
        thread_id: &str,
        composing: &Composing,
        scope: &Scope,
    ) -> TaskModel {
        let conversation = Conversation::new(
            workspace.clone(),
            ConversationOf {
                head: keys::thread(thread_id),
                thread_id: Some(thread_id.to_owned()),
                pick_starts: true,
            },
            scope,
            false,
        );
        let choose: Choose = {
            let conversation = conversation.clone();
            Rc::new(move |choice| conversation.choose(choice))
        };
        let lead = Lead::new(scope, choose);
        let draft = draft_key::task(thread_id);
        let images = Attachments::new(&draft, &composing.drafts, composing.previews.clone(), scope);
        let composer = Composer::new(
            &draft,
            &composing.drafts,
            images.clone(),
            &composing.comments,
            composing.previews.clone(),
            lead.clone(),
            conversation.clone(),
            Picks::new(workspace.clone(), scope),
            scope,
        );
        let told = |scope: &Scope| {
            let scope = scope.clone();
            move || scope.changed()
        };
        let status = workspace.reads().watch(&keys::status(), false, told(scope));
        let models = workspace.reads().watch(&keys::models(), false, told(scope));
        let heard = Rc::new(Heard {
            streamed: RefCell::new(StreamedWords::new()),
            outputs: RefCell::new(Outputs::new()),
            running: Cell::new(false),
        });
        let live = {
            let (heard, scope, thread) = (heard.clone(), scope.clone(), thread_id.to_owned());
            workspace.live().listen(move |event| match event {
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
                        &jiff::Timestamp::now().to_string(),
                    );
                    scope.changed();
                }
                HeardLiveLaneEvent::Output(event) if event.thread_id == thread => {
                    heard.outputs.borrow_mut().heard(
                        &thread,
                        &event.item_id,
                        &event.text,
                        event.dropped.get(),
                    );
                    scope.changed();
                }
                _ => {}
            })
        };
        // A watch that broke may have missed the rest of a message, and what a command printed.
        let rewatched = {
            let (heard, scope) = (heard.clone(), scope.clone());
            workspace.feed().rewatched(move || {
                heard.streamed.borrow().forget();
                scope.changed();
            })
        };
        TaskModel {
            conversation,
            lead,
            composer,
            images,
            composing: composing.clone(),
            draft,
            status,
            models,
            items: RefCell::default(),
            heard,
            shows: State::new(Vec::new(), scope),
            pressed: Cell::new(0),
            ship_pressed: State::new(None, scope),
            shown: Cell::new(false),
            seen: Cell::new(false),
            _live: live,
            rewatched,
            thread_id: thread_id.to_owned(),
            workspace,
            scope: scope.clone(),
        }
    }

    /// It shows, or no longer does: hidden, it hears nothing, and what it held of what streamed goes, as it may miss the
    /// rest.
    pub fn set_shown(&self, shown: bool) {
        self.shown.set(shown);
        self.conversation.set_shown(shown);
        self.status.set_shown(shown);
        self.models.set_shown(shown);
        if !shown {
            self.heard.streamed.borrow().forget();
            self.seen.set(false);
        }
    }

    /// Reads the thread's items as the store has them now: whether they moved. What streams is caught up with them, and a
    /// command that began to run is read for what it printed before it was listened to.
    pub fn read(&self, thread: &Arc<Thread>) -> bool {
        let moved = self.items.borrow_mut().read(thread);
        let items = self.items.borrow().all.clone();
        let head = self.conversation.head();
        let running = head
            .as_ref()
            .and_then(|head| head.session.as_ref())
            .is_some_and(|session| session.turn_running);
        if moved || running != self.heard.running.get() {
            self.heard.running.set(running);
            self.heard.streamed.borrow_mut().show(
                Some(&self.thread_id),
                &items,
                None,
                head.as_ref().and_then(|head| head.conversation_version),
            );
            let reads =
                self.heard
                    .outputs
                    .borrow_mut()
                    .show(Some(&self.thread_id), &items, running);
            self.read_outputs(reads);
        }
        // Its screen open, the task is seen: when, kept.
        if self.shown.get()
            && !self.seen.get()
            && let Some(head) = &head
        {
            self.seen.set(true);
            let seeing = self
                .conversation
                .call::<calls::SeeTask>(json!({ "taskId": head.task.id }));
            self.scope.detach(async move {
                let _ = seeing.await;
            });
        }
        moved
    }

    fn read_outputs(&self, reads: Vec<OutputRead>) {
        for read in reads {
            let calls = self.workspace.calls().clone();
            let (heard, scope) = (self.heard.clone(), self.scope.clone());
            self.scope.detach(async move {
                let answer = calls
                    .call::<calls::ReadOutput>(ReadOutputPayload {
                        thread_id: read.thread_id.clone(),
                        item_id: read.item_id.clone(),
                        ..ReadOutputPayload::default()
                    })
                    .await;
                // Nothing to read yet, or the call ended meanwhile: what streams, or what was kept, shows it.
                if let Ok(output) = answer {
                    heard.outputs.borrow_mut().read_landed(
                        &read,
                        &output.text,
                        output.dropped.get(),
                    );
                    scope.changed();
                }
            });
        }
    }

    pub fn thread_id(&self) -> &str {
        &self.thread_id
    }

    pub fn workspace(&self) -> &Rc<Workspace> {
        &self.workspace
    }

    pub fn conversation(&self) -> &Conversation<ThreadSnapshot> {
        &self.conversation
    }

    pub fn lead(&self) -> &Lead {
        &self.lead
    }

    pub fn composing(&self) -> &Composing {
        &self.composing
    }

    pub fn composer(&self) -> &Composer<ThreadSnapshot> {
        &self.composer
    }

    pub fn images(&self) -> &Attachments {
        &self.images
    }

    /// The draft of its composer, by its key.
    pub fn draft(&self) -> &str {
        &self.draft
    }

    /// The thread's head, with what the presses under way show of it.
    pub fn head(&self) -> Option<Rc<ThreadSnapshot>> {
        let head = self.conversation.head()?;
        self.shows.read(|shows| {
            if shows.is_empty() {
                return Some(head.clone());
            }
            let mut shown = (*head).clone();
            for one in shows {
                (one.show)(&mut shown.task);
            }
            Some(Rc::new(shown))
        })
    }

    /// Its items, oldest first, with the head's own among them, those the person took back marked so.
    pub fn items(&self) -> Rc<Vec<ThreadItem>> {
        let items = self.items.borrow().all.clone();
        let own = self
            .conversation
            .head()
            .map(|head| {
                with_heads_own(
                    &mut self.composing.sendings.borrow_mut(),
                    &items,
                    &head.items,
                )
            })
            .filter(|with| with.len() != items.len());
        let items = own.map(Rc::new).unwrap_or(items);
        let withdrawn = items
            .iter()
            .any(|item| self.conversation.withdrawn(id_of(item)));
        if !withdrawn {
            return items;
        }
        Rc::new(
            items
                .iter()
                .flat_map(|item| {
                    if self.conversation.withdrawn(id_of(item)) {
                        crate::shared::items::model::taken_back(
                            std::slice::from_ref(item),
                            id_of(item),
                        )
                    } else {
                        vec![item.clone()]
                    }
                })
                .collect(),
        )
    }

    /// Agents that could lead: signed in, or that don't say; none until they are read.
    pub fn agents(&self) -> Option<Vec<AgentStatus>> {
        let status = self.status.data()?;
        Some(
            status
                .agents
                .iter()
                .filter(|agent| can_pick(agent))
                .cloned()
                .collect(),
        )
    }

    pub fn models(&self) -> Option<Rc<Vec<AgentModels>>> {
        self.models.data()
    }

    /// The naming of models and efforts, as they are known now.
    pub fn names(&self) -> ModelNames {
        let models = self.models.data();
        let status = self.status.data();
        ModelNames::new(
            models.as_ref().map(|models| models.as_slice()),
            status.as_ref().map(|status| status.agents.as_slice()),
        )
    }

    /// Who what the person says starts, where no lead is on the thread: the one picked, else the task's last lead while it
    /// can lead, else the agent that last spoke, else the first; none with every one signed out.
    pub fn chosen(&self, head: &ThreadSnapshot, items: &[ThreadItem]) -> Option<Choice> {
        if let Some(picked) = self.lead.picked(head.session.as_ref()) {
            return Some(picked);
        }
        let agents = self.agents();
        let can_lead = |id: &str| {
            agents
                .as_ref()
                .is_none_or(|agents| agents.iter().any(|agent| agent.id == id))
        };
        if let Some(last) = head
            .task
            .lead
            .as_ref()
            .filter(|lead| can_lead(&lead.agent_id))
        {
            return Some(Choice::new(&last.agent_id, last.model.as_deref(), None));
        }
        let agents = agents?;
        let spoke = items.iter().rev().find_map(|item| match item {
            ThreadItem::AgentTextItem(said) => said.agent_id.clone(),
            ThreadItem::ToolCallItem(call) => call.agent_id.clone(),
            _ => None,
        });
        agents
            .iter()
            .find(|agent| Some(&agent.id) == spoke.as_ref())
            .or(agents.first())
            .map(|agent| Choice::new(&agent.id, None, None))
    }

    /// The agent what the person says goes to: one picked to take over, else the lead on it, else the one it would start.
    pub fn receiving(&self, head: &ThreadSnapshot, items: &[ThreadItem]) -> Option<String> {
        let session = head.session.as_ref();
        self.lead
            .waiting(session)
            .map(|choice| choice.agent_id)
            .or_else(|| {
                session
                    .filter(|session| session.held)
                    .map(|session| session.agent_id.clone())
            })
            .or_else(|| self.chosen(head, items).map(|choice| choice.agent_id))
    }

    /// Who leads it as the picker says it: who leads or will, else who the person's words would start.
    pub fn choice(&self, head: &ThreadSnapshot, items: &[ThreadItem]) -> Option<Choice> {
        self.lead
            .leading(head.session.as_ref())
            .or_else(|| self.chosen(head, items))
    }

    /// The model its lead is on: as just picked, or chosen for its next turn, where it is the same agent's.
    pub fn lead_model(&self, session: &SessionSummary) -> Option<String> {
        self.lead
            .moving()
            .or_else(|| upcoming_on(session))
            .filter(|next| next.agent_id == session.agent_id)
            .and_then(|next| next.model)
            .or_else(|| session.model.clone())
    }

    fn accepting(head: &ThreadSnapshot) -> Option<Accepting> {
        head.accepting
            .as_ref()
            .and_then(|accepting| match accepting.as_str() {
                "now" => Some(Accepting::Now),
                "queued" => Some(Accepting::Queued),
                _ => None,
            })
    }

    /// What waits its turn, as its composer's queue shows it.
    pub fn queued(&self, head: &ThreadSnapshot, items: &[ThreadItem]) -> Vec<QueuedMessage> {
        let sendings = self.composing.sendings.borrow();
        let session = session_of(head.session.as_ref());
        let accepting = Self::accepting(head);
        let kept = head.task.queued.is_some() || head.task.waits.is_some();
        let shown = sendings.queue_shown(session, self.conversation.pending(), accepting, items);
        sendings
            .queued_of(items, shown, reading_locally_of(session, accepting, kept))
            .into_iter()
            .map(|queued| QueuedMessage {
                id: queued.id,
                text: queued.text,
                said: Said {
                    pictures: queued.pictures,
                    files: queued.files,
                    dictated: queued.dictated,
                    comments: (!queued.comments.is_empty()).then_some(queued.comments),
                },
            })
            .collect()
    }

    /// Its thread in rounds, as of `now`, with what its lead is saying and what its commands print, each run of small
    /// lines as one.
    pub fn rounds(
        &self,
        head: &ThreadSnapshot,
        items: &[ThreadItem],
        now: jiff::Timestamp,
    ) -> Vec<RoundBlock> {
        let task = &head.task;
        let session = session_of(head.session.as_ref());
        let accepting = Self::accepting(head);
        let pending = self.conversation.pending();
        let kept = task.queued.is_some() || task.waits.is_some();
        let heard = self.heard.streamed.borrow().hearing().read();
        let words_heard = streaming_in_order(&streaming(&heard, items));
        let so_far: HashMap<String, OutputSoFar> =
            printed(&self.heard.outputs.borrow().hearing().read(), items)
                .into_iter()
                .collect();
        let turns = turns_by_id(head.turns.as_deref());
        let sendings = self.composing.sendings.borrow();
        let unsent = items.iter().any(|item| match item {
            ThreadItem::UserMessageItem(message) => message
                .input
                .as_ref()
                .is_some_and(|input| input.unsent == Some(true)),
            _ => false,
        });
        let earlier = self.earlier();
        let source = ThreadSource {
            items,
            turn_running: session.is_some_and(|session| session.turn_running),
            worktree: task.worktree.as_deref(),
            queue: Some(sendings.queue_shown(session, pending, accepting, items)),
            outputs: Some(&so_far),
            turn_started: head
                .session
                .as_ref()
                .and_then(|session| session.turn_started_at.as_deref()),
            // What the person asked for, which opens the thread, is what the lead's first turn answers.
            opened_at: task
                .started_at
                .as_deref()
                .filter(|_| task.request.is_some() && !earlier),
            // What no agent is on its way to read isn't being read, unless the person just sent it again.
            reading: (pending || !unsent) && reading_now(session, pending, kept, accepting),
            resending: pending,
            reading_locally: reading_locally_of(session, accepting, kept),
            turn_ended: head
                .session
                .as_ref()
                .and_then(|session| session.turn_ended_at.as_deref()),
            earlier_at: None,
            turns: Some(&turns),
            sendings: Some(&sendings),
        };
        let mut thread: Vec<RoundBlock> = super::opening::opening_of(head, earlier, now)
            .into_iter()
            .collect();
        thread.extend(rounds_of(
            &source,
            &words_heard,
            &|iso| ago(iso, now),
            &now.to_string(),
        ));
        // Held for the connection, its last line says what it waits for; what stops it on this computer is its card's.
        let waiting = task
            .reconnects
            .as_ref()
            .filter(|held| held.local.is_none())
            .map(|held| {
                crate::shared::models::agents::reconnects_words(held, |iso| clock(iso, now))
            });
        fold_lines(thread, items, waiting.as_deref())
    }

    /// The thread has earlier items the store doesn't hold.
    pub fn earlier(&self) -> bool {
        self.items
            .borrow()
            .of
            .as_ref()
            .is_some_and(|thread| !thread.held.whole)
    }

    /// Something of its thread moves by itself: a turn, a run, or what the person sent on its way.
    pub fn moves(&self, head: &ThreadSnapshot) -> bool {
        super::standing::ticking(head)
            || self.conversation.pending()
            || head
                .session
                .as_ref()
                .is_some_and(|session| session.state == "starting")
            || head
                .task
                .launches
                .iter()
                .any(|launch| launch.ended.is_none())
    }

    // The presses.

    fn next_press(&self) -> u64 {
        let id = self.pressed.get() + 1;
        self.pressed.set(id);
        id
    }

    /// Runs a call as a press, under way by `which`, showing `show` of the task from now until a head read after its answer
    /// is in, or it is refused: whether it went.
    fn press(
        &self,
        which: &'static str,
        show: Option<(Option<&'static str>, Change)>,
        send: impl Future<Output = Result<(), Failed>> + 'static,
    ) -> BoxedLocal<bool> {
        let id = self.next_press();
        let setting = show.as_ref().and_then(|(setting, _)| *setting);
        let shows_any = show.is_some();
        if let Some((setting, show)) = show {
            self.shows
                .update(|shows| shows.push(Showing { id, setting, show }));
        }
        let shows = self.shows.clone();
        // A refused one is taken back as its answer is in, before the head is read again.
        let taking = shows.clone();
        let acting = self.conversation.act(which, async move {
            let sent = send.await;
            if sent.is_err() && shows_any {
                taking.update(|shows| shows.retain(|one| one.id != id));
            }
            sent
        });
        async move {
            let went = acting.await;
            if shows_any {
                shows.update(|shows| {
                    shows.retain(|one| {
                        one.id != id
                            && !(went && setting.is_some() && one.setting == setting && one.id < id)
                    });
                });
            }
            went
        }
        .boxed_local()
    }

    /// A command on the task, by its id, once its head is read.
    fn on_task<C: Call>(
        &self,
        which: &'static str,
        show: Option<(Option<&'static str>, Change)>,
        more: Value,
    ) -> BoxedLocal<bool>
    where
        C::Payload: DeserializeOwned,
        C::Success: 'static,
    {
        let Some(head) = self.conversation.head() else {
            return async { false }.boxed_local();
        };
        let mut payload = json!({ "taskId": head.task.id });
        if let (Value::Object(all), Value::Object(more)) = (&mut payload, more) {
            all.extend(more);
        }
        let call = self.conversation.call::<C>(payload);
        self.press(which, show, call)
    }

    /// Lets a press run to its end, whether or not the screen stays.
    fn go(&self, press: BoxedLocal<bool>) {
        self.conversation.go(press);
    }

    fn told<C: Call>(&self, more: Value)
    where
        C::Payload: DeserializeOwned,
        C::Success: 'static,
    {
        self.go(self.on_task::<C>(presses::ACT, None, more));
    }

    fn goal_shown(
        change: GoalChange,
        by: Option<ThreadGoalSetBy>,
    ) -> Option<(Option<&'static str>, Change)> {
        Some((
            Some("goal"),
            Rc::new(move |task: &mut ThreadSnapshotTask| {
                task.goal = next_goal(task.goal.as_ref(), &change, by.clone());
            }),
        ))
    }

    /// Says something to the lead. With no lead working, `start` names the one to start: the message is its first turn. A
    /// task stopped in the middle of its step resumes with it; an abandoned one is reopened first. Whether Althar has it.
    pub fn send(
        &self,
        body: &str,
        now: bool,
        start: Option<Choice>,
        outgoing: Outgoing,
    ) -> BoxedLocal<bool> {
        let Some(head) = self.conversation.head() else {
            return async { false }.boxed_local();
        };
        let after = self.last_sequence();
        let task_id = head.task.id.clone();
        let reopens = head.task.actions.contains(&TaskAction::Reopen);
        let resumes = head.task.actions.contains(&TaskAction::Resume);
        let conversation = self.conversation.clone();
        let first = reopens
            .then(|| conversation.call::<calls::ReopenTask>(json!({ "taskId": task_id.clone() })));
        let thread_id = self.thread_id.clone();
        // Queued first, so the lead that starts reads it in its first turn rather than after one of its own.
        let then: Option<BoxedLocal<Result<(), Failed>>> = start.map(|start| {
            let conversation = conversation.clone();
            async move {
                // Reopened, it stands where it was, which only the runtime knows: read again.
                let resumes = if reopens {
                    conversation.read_head().await;
                    conversation
                        .head()
                        .is_some_and(|head| head.task.actions.contains(&TaskAction::Resume))
                } else {
                    resumes
                };
                if resumes {
                    conversation
                        .call::<calls::ResumeTask>(json!({
                            "taskId": task_id, "agentId": start.agent_id, "model": start.model,
                            "effort": start.effort,
                        }))
                        .await
                } else {
                    conversation
                        .call::<calls::StartSession>(start_of(&thread_id, &start, None))
                        .await
                }
            }
            .boxed_local()
        });
        self.conversation
            .say_with(body, now, after, &outgoing, first, then)
    }

    /// The sequence of its last item, which what the person says is shown after.
    pub fn last_sequence(&self) -> f64 {
        self.items
            .borrow()
            .all
            .last()
            .map_or(0.0, crate::shared::items::model::sequence_of)
    }

    pub fn set_goal(
        &self,
        change: GoalChange,
        start: Option<&Choice>,
        restore: impl FnOnce() + 'static,
    ) {
        let control = match &change {
            GoalChange::Set(objective) => json!({ "action": "set", "objective": objective }),
            GoalChange::Edit(objective) => json!({ "action": "edit", "objective": objective }),
            GoalChange::Pause => json!({ "action": "pause" }),
            GoalChange::Resume => json!({ "action": "resume" }),
            GoalChange::Clear => json!({ "action": "clear" }),
        };
        let mut payload = json!({ "threadId": self.thread_id, "control": control });
        if let Some(start) = start {
            let mut lead = start_of(&self.thread_id, start, None);
            if let Value::Object(lead) = &mut lead {
                lead.remove("threadId");
            }
            payload["lead"] = lead;
        }
        let call = self.conversation.call::<calls::SetThreadGoal>(payload);
        let press = self.press(
            presses::ACT,
            Self::goal_shown(change, Some(ThreadGoalSetBy::Person)),
            call,
        );
        self.scope.detach(async move {
            if !press.await {
                restore();
            }
        });
    }

    /// Interrupted, its goal pauses, as the runtime pauses it.
    pub fn interrupt(&self) {
        let call = self
            .conversation
            .call::<calls::Interrupt>(json!({ "threadId": self.thread_id }));
        self.go(self.press(
            presses::ACT,
            Self::goal_shown(GoalChange::Pause, None),
            call,
        ));
    }

    /// Stops the task: every agent on it, until it is resumed.
    pub fn stop(&self) {
        self.go(self.on_task::<calls::StopTask>(
            presses::ACT,
            Self::goal_shown(GoalChange::Pause, None),
            json!({}),
        ));
    }

    pub fn resume(&self) {
        self.told::<calls::ResumeTask>(json!({}));
    }

    pub fn reopen(&self) {
        self.told::<calls::ReopenTask>(json!({}));
    }

    pub fn skip_review(&self) {
        self.told::<calls::SkipReview>(json!({}));
    }

    /// Makes it a change in one move: a reviewer on, and its pull request ending.
    pub fn make_change(&self) {
        self.told::<calls::ShapeTask>(json!({ "preset": "Change" }));
    }

    pub fn save_preset(&self, name: &str) {
        self.told::<calls::SavePreset>(json!({ "name": name }));
    }

    pub fn rename(&self, title: &str) {
        let shown = title.to_owned();
        self.go(self.on_task::<calls::RenameTask>(
            presses::ACT,
            Some((
                Some("title"),
                Rc::new(move |task: &mut ThreadSnapshotTask| task.title = shown.clone()),
            )),
            json!({ "title": title }),
        ));
    }

    /// Whether its lead resolves conflicts on its own, otherwise than its project says; none goes back to the project.
    pub fn set_resolve_conflicts(&self, on: Option<bool>) {
        self.go(self.on_task::<calls::SetTaskResolveConflicts>(
            presses::ACT,
            Some((
                Some("resolveConflicts"),
                Rc::new(move |task: &mut ThreadSnapshotTask| task.resolve_conflicts.task = on),
            )),
            json!({ "resolveConflicts": on }),
        ));
    }

    /// Resolve now: its conflict with its default branch asked of its lead, whatever kept it from being asked. Why it
    /// waits goes at once.
    pub fn resolve_conflicts_now(&self) {
        self.go(self.on_task::<calls::ResolveConflictsNow>(
            presses::ACT,
            Some((
                None,
                Rc::new(|task: &mut ThreadSnapshotTask| {
                    task.handed_back = None;
                    task.conflict_unsent = None;
                    task.conflict_unchecked = None;
                }),
            )),
            json!({}),
        ));
    }

    /// Allows everything its agents ask, short of what its project never allows, or takes it back.
    pub fn set_allow_everything(&self, on: bool) {
        self.go(self.on_task::<calls::SetTaskAllowEverything>(
            presses::ACT,
            Some((
                Some("allowEverything"),
                Rc::new(move |task: &mut ThreadSnapshotTask| task.allow_everything.task = on),
            )),
            json!({ "allowEverything": on }),
        ));
    }

    /// Puts the task on Scratch, or on the board.
    pub fn shelve(&self, scratch: bool) {
        self.go(self.on_task::<calls::ShelveTask>(
            presses::ACT,
            Some((
                Some("shelf"),
                Rc::new(move |task: &mut ThreadSnapshotTask| task.scratch = Some(scratch)),
            )),
            json!({ "shelf": scratch.then_some("scratch") }),
        ));
    }

    pub fn start_plan(&self, plan_id: &str) {
        let call = self
            .conversation
            .call::<calls::StartPlan>(json!({ "planId": plan_id }));
        self.go(self.press(presses::ACT, None, call));
    }

    pub fn hold_plan(&self, plan_id: &str) {
        let call = self
            .conversation
            .call::<calls::HoldPlan>(json!({ "planId": plan_id }));
        self.go(self.press(presses::ACT, None, call));
    }

    pub fn move_to_front(&self) {
        self.told::<calls::MoveInLine>(json!({ "to": 0 }));
    }

    /// Starts it now, held back though it is: it shows as no longer waiting at once.
    pub fn start_anyway(&self) {
        self.go(self.on_task::<calls::StartAnyway>(
            presses::ACT,
            Some((
                None,
                Rc::new(|task: &mut ThreadSnapshotTask| task.queued = None),
            )),
            json!({}),
        ));
    }

    pub fn stop_background(&self, thread_id: Option<&str>, id: &str) {
        let call = self.conversation.call::<calls::StopBackground>(
            json!({ "threadId": thread_id.unwrap_or(&self.thread_id), "id": id }),
        );
        self.go(self.press(presses::ACT, None, call));
    }

    pub fn clear_background(&self, id: &str) {
        let call = self
            .conversation
            .call::<calls::ClearBackground>(json!({ "threadId": self.thread_id, "id": id }));
        self.go(self.press(presses::ACT, None, call));
    }

    /// Runs one of the project's runnables in its worktree, its default without one.
    pub fn run_project(&self, runnable_id: Option<&str>) {
        let Some(head) = self.conversation.head() else {
            return;
        };
        let mut payload = json!({
            "projectId": head.project.id, "taskId": head.task.id, "threadId": self.thread_id,
        });
        if let Some(id) = runnable_id {
            payload["runnableId"] = json!(id);
        }
        let call = self.conversation.call::<calls::RunProject>(payload);
        self.go(self.press(presses::ACT, None, call));
    }

    pub fn join_changes(&self, change: &str) {
        self.told::<calls::JoinChanges>(json!({ "change": change }));
    }

    pub fn drop_change(&self, change: &str) {
        self.told::<calls::DropChange>(json!({ "change": change }));
    }

    pub fn trust_bot(&self, login: &str) {
        self.told::<calls::TrustBot>(json!({ "login": login }));
    }

    pub fn stop_listening(&self, url: &str) {
        self.told::<calls::StopListening>(json!({ "url": url }));
    }

    pub fn stop_waiting(&self, on: &str) {
        self.told::<calls::StopWaiting>(json!({ "on": on }));
    }

    pub fn reopen_blocker(&self, task_id: &str) {
        let call = self
            .conversation
            .call::<calls::ReopenTask>(json!({ "taskId": task_id }));
        self.go(self.press(presses::ACT, None, call));
    }

    /// Answers a call; with `always`, the answer is kept in the project's rules by that scope: whether it went through.
    pub fn answer(
        &self,
        attention_id: &str,
        allow: bool,
        reason: Option<&str>,
        always: Option<AlwaysScope>,
    ) -> BoxedLocal<bool> {
        let mut payload = json!({
            "attentionId": attention_id, "decision": if allow { "allow" } else { "reject" },
        });
        if let Some(reason) = reason.filter(|reason| !reason.is_empty()) {
            payload["reason"] = json!(reason);
        }
        if let Some(always) = always {
            payload["always"] = json!(always);
        }
        let call = self.conversation.call::<calls::Answer>(payload);
        self.press(presses::ACT, None, call)
    }

    /// Answers a step that needs the person, as the contract says an answer: whether it went through.
    pub fn answer_stuck(&self, attention_id: &str, answer: Value) -> BoxedLocal<bool> {
        let call = self
            .conversation
            .call::<calls::AnswerStuck>(json!({ "attentionId": attention_id, "answer": answer }));
        self.press(presses::ACT, None, call)
    }

    /// Asks its coordinator to fix what stops a step on this computer: whether it was asked.
    pub fn fix_with_coordinator(&self, attention_id: &str) -> BoxedLocal<bool> {
        let call = self
            .conversation
            .call::<calls::FixWithCoordinator>(json!({ "attentionId": attention_id }));
        self.press(presses::ACT, None, call)
    }

    /// The person's answer to what Althar asked before a Local task takes their checkout.
    pub fn answer_checkout(&self, attention_id: &str, answer: &str) {
        let call = self.conversation.call::<calls::AnswerCheckout>(
            json!({ "attentionId": attention_id, "answer": answer }),
        );
        self.go(self.press(presses::ACT, None, call));
    }

    /// Hands its step held for a usage limit to another agent, rather than waiting for the reset.
    pub fn hand_over_held(&self, agent_id: &str, account_id: Option<&str>, model: Option<&str>) {
        let mut to = json!({ "agentId": agent_id });
        if let Some(account) = account_id {
            to["accountId"] = json!(account);
        }
        if let Some(model) = model {
            to["model"] = json!(model);
        }
        self.told::<calls::HandOverHeld>(to);
    }

    /// Settles it, or keeps it for later, shown at once as its card will be; one the runtime answered without moving says
    /// why.
    fn settle(&self, done: bool, which: &'static str) {
        let Some(head) = self.conversation.head() else {
            return;
        };
        let wanted = if done {
            TaskPhase::Settled
        } else {
            TaskPhase::Kept
        };
        let payload = json!({ "taskId": head.task.id });
        let call = if done {
            self.conversation.call::<calls::MarkTaskDone>(payload)
        } else {
            self.conversation.call::<calls::KeepTaskForLater>(payload)
        };
        let conversation = self.conversation.clone();
        self.go(self.press(
            which,
            Some((
                Some("phase"),
                Rc::new(move |task: &mut ThreadSnapshotTask| task.phase = Some(wanted)),
            )),
            async move {
                call.await?;
                // Not moved: read afresh after the answer, never what is held, and say why.
                conversation.read_head().await;
                let Some(after) = conversation.head() else {
                    return Ok(());
                };
                if after.task.phase == Some(wanted) {
                    return Ok(());
                }
                let open = after
                    .task
                    .changes
                    .iter()
                    .any(|one| one.state.as_str() == "open");
                let phase = after.task.phase.as_ref().map_or("", |phase| phase.as_str());
                Err(Failed::said(unmoved_why(phase, open)))
            },
        ));
    }

    /// Settles it as Done, where it finished and isn't a change.
    pub fn mark_done(&self) {
        self.settle(true, doing::MARK_DONE);
    }

    /// Takes it out of Needs you as it is, kept for later.
    pub fn keep(&self) {
        self.settle(false, doing::KEEP);
    }

    /// Settles it without its change; its worktree and branch stay. A merged one settles without the commits after its
    /// pull request. Then closes on their hosts the pull requests the person left on, each with its branch where they said:
    /// whether it was abandoned.
    pub fn abandon(&self, close: Vec<ToClose>) -> BoxedLocal<bool> {
        let Some(head) = self.conversation.head() else {
            return async { false }.boxed_local();
        };
        let id = head.task.id.clone();
        let payload = json!({ "taskId": id });
        // Merged, the runtime offers leaving out what came after in its place: the person abandons either way.
        let call = if head.task.actions.contains(&TaskAction::LeaveOut) {
            self.conversation.call::<calls::LeaveOutCommits>(payload)
        } else {
            self.conversation.call::<calls::AbandonTask>(payload)
        };
        let calls = self.workspace.calls().clone();
        let abandoned = Rc::new(Cell::new(false));
        let done = abandoned.clone();
        let press = self.press(presses::ABANDON, None, async move {
            call.await?;
            done.set(true);
            let text = &words().app.task.use_task;
            let mut said = Vec::new();
            // One at a time, each on its own: one its host refuses doesn't keep the next open.
            for one in close {
                let payload = command::<calls::ClosePullRequest>(json!({
                    "taskId": id, "url": one.url, "deleteBranch": one.delete_branch,
                }))?;
                match calls.call::<calls::ClosePullRequest>(payload).await {
                    Ok(closed) => {
                        if let Some(why) = closed.branch {
                            said.push(text.branch_kept(&one.name, &why));
                        }
                    }
                    Err(failed) => said.push(text.still_open(&one.name, &failed.words())),
                }
            }
            if said.is_empty() {
                Ok(())
            } else {
                Err(Failed::said(&said.join(" ")))
            }
        });
        async move {
            press.await;
            abandoned.get()
        }
        .boxed_local()
    }

    /// Attaches it to an open pull request it didn't open, by its link or number.
    pub fn attach(&self, pull_request: &str, start: bool) -> BoxedLocal<bool> {
        self.on_task::<calls::AttachPullRequest>(
            presses::ATTACH,
            None,
            json!({ "pullRequest": pull_request, "start": start }),
        )
    }

    /// Its Ship as pressed here, under way at once, until a read has it under way, or it failed.
    pub fn ship_pressed(&self) -> Option<ShipUnderWay> {
        self.ship_pressed.read(Clone::clone)
    }

    /// Ships what waits on its branch for Ship, on its own route: its review first where the route has one, then the
    /// commits go up, as far as the route goes.
    pub fn ship(&self) {
        let route: Option<ShipRoute> = self.conversation.head().and_then(|head| {
            head.task
                .ship_route
                .as_ref()
                .map(|route| route.route.clone())
        });
        if let Some(route) = route {
            let at = if route.review {
                ShipStop::Review
            } else {
                ShipStop::Push
            };
            self.ship_pressed.set(Some(ShipUnderWay {
                at,
                route,
                waiting: None,
                extra: Default::default(),
            }));
        }
        let press = self.on_task::<calls::Ship>(doing::SHIP, None, json!({}));
        let pressed = self.ship_pressed.clone();
        self.scope.detach(async move {
            press.await;
            pressed.set(None);
        });
    }

    fn after_merge(&self) -> Value {
        self.conversation
            .head()
            .and_then(|head| {
                head.task
                    .after_merge
                    .as_ref()
                    .map(|after| after.url.clone())
            })
            .map_or_else(|| json!({}), |url| json!({ "url": url }))
    }

    /// Fix it, on what its review after a merge found.
    pub fn fix_after_merge(&self) {
        self.go(self.on_task::<calls::FixAfterMerge>(
            doing::FIX_AFTER_MERGE,
            None,
            self.after_merge(),
        ));
    }

    /// Leave it: the findings close, and stay in the thread.
    pub fn leave_after_merge(&self) {
        self.go(self.on_task::<calls::LeaveAfterMerge>(
            doing::LEAVE_AFTER_MERGE,
            None,
            self.after_merge(),
        ));
    }

    /// Pushes the task's branch to its pull request, up to the commit the person saw.
    pub fn push(&self, head: &str, url: &str) {
        self.go(self.on_task::<calls::Push>(
            doing::PUSH,
            None,
            json!({ "head": head, "url": url }),
        ));
    }

    /// Marks each of these draft pull requests ready for review, in turn.
    pub fn mark_ready(&self, urls: &[String]) {
        let Some(head) = self.conversation.head() else {
            return;
        };
        let marking: Vec<_> = urls
            .iter()
            .map(|url| {
                self.conversation
                    .call::<calls::MarkReady>(json!({ "taskId": head.task.id, "url": url }))
            })
            .collect();
        self.go(self.press(doing::MARK_READY, None, async move {
            for one in marking {
                one.await?;
            }
            Ok(())
        }));
    }

    /// Opens the pull request of a task whose work ended on its branch.
    pub fn open_change(&self) {
        self.go(self.on_task::<calls::OpenChange>(doing::OPEN_CHANGE, None, json!({})));
    }

    /// Try again, where its worker's last push failed: shown gone at once, as the push it asks for would leave it.
    pub fn push_from_worker(&self) {
        self.go(self.on_task::<calls::PushFromWorker>(
            doing::PUSH_FROM_WORKER,
            Some((
                None,
                Rc::new(|task: &mut ThreadSnapshotTask| task.not_in_workspace = None),
            )),
            json!({}),
        ));
    }

    /// The person's answers to a question, by its call: what went wrong, in words, or none when it went through.
    pub fn answer_question(
        &self,
        attention_id: &str,
        answers: BTreeMap<String, althar_contract::FieldAnswer>,
    ) -> BoxedLocal<Option<String>> {
        self.conversation.answer_question(attention_id, answers)
    }

    /// What wants words from what is said of a command's kind, for the model picker.
    pub fn scope(&self) -> &Scope {
        &self.scope
    }
}

/// A pull request to close as the task is abandoned: its address, its name in the host's words, and whether its branch
/// goes too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToClose {
    pub url: String,
    pub name: String,
    pub delete_branch: bool,
}
