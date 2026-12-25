//! What the person does with a project's asides (the renderer's `useAsideMoves` and `useAsides`; the rules they stand on are
//! [`asides`](super::asides)'s): clearing one and making one a task, shown at once and held over the board until what they
//! caused arrives, back with a line saying why where they didn't go through; and which conversation the coordinator's pane
//! shows, and the starting of a new one.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::future::poll_fn;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Poll, Waker};

use althar_client::reads::keys;
use althar_client::{Failed, Workspace, command_id};
use althar_contract::{
    BoardSnapshot, BoardTask, Call, CardObject, Lane, PlanStep, PlanStepKey, TaskPhase, ThreadItem,
    ThreadSnapshot, calls,
};
use althar_store::store::{Edit, Press as StorePress, Shown};
use althar_store::wire::{KeptObject, ObjectKind};
use futures_lite::future::{BoxedLocal, FutureExt, zip};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::asides::{
    AsideOpen, Move, Moved, aside_words, asides_text, left_scratch, moved_aside, opens_in_place,
    same_lead, waits_to_start,
};
use crate::features::board::lanes::Task;
use crate::features::board::work_actions::settled_card;
use crate::model::{Scope, State};
use crate::shared::composer::attachments::{Outgoing, SentWith, sent_with};
use crate::shared::conversation::model::{command, with_outgoing};
use crate::shared::items::model::{Message, Sendings};
use crate::shared::tasks::aside_title;

/// An aside's card as a move shows it, over what the store has of it; none where it is gone.
fn moved_card(shown: Move, card: &Shown) -> Option<Shown> {
    let read: CardObject = serde_json::from_value(card.to_json()).ok()?;
    let moved = serde_json::to_value(moved_aside(shown, &read)?).ok()?;
    KeptObject::from_json(moved).ok().map(Arc::new)
}

#[derive(Clone, Debug, Default)]
struct Moving {
    /// The asides being moved, by id, from the press until the store lets it go.
    moving: HashSet<String>,
    failed: Option<String>,
}

/// The person's moves on asides. Clones are the same.
#[derive(Clone)]
pub struct AsideMoves {
    workspace: Rc<Workspace>,
    scope: Scope,
    said: State<Moving>,
}

/// What takes back what else a press showed, where the runtime doesn't make it.
type Refused = Box<dyn FnOnce()>;

impl AsideMoves {
    pub fn new(workspace: Rc<Workspace>, scope: &Scope) -> AsideMoves {
        AsideMoves {
            workspace,
            scope: scope.clone(),
            said: State::new(Moving::default(), scope),
        }
    }

    pub fn moving(&self) -> HashSet<String> {
        self.said.read(|said| said.moving.clone())
    }

    pub fn failed(&self) -> Option<String> {
        self.said.read(|said| said.failed.clone())
    }

    pub fn dismiss(&self) {
        self.said.update(|said| said.failed = None);
    }

    /// Says why an aside's own start didn't go through, as a move's failure is said.
    pub fn start_failed(&self, why: &str) {
        self.said
            .update(|said| said.failed = Some(asides_text().start_failed(why)));
    }

    pub fn clear(&self, tasks: Vec<Moved>, board: Option<&BoardSnapshot>) {
        if tasks.is_empty() {
            return;
        }
        self.dismiss();
        for task in tasks {
            // Cleared before it began, waiting for its checkout, it is held on the board: shown so from the press.
            let shown = match waits_to_start(&task, board) {
                true => Move::Hold,
                false => Move::Clear,
            };
            self.go(Move::Clear, shown, task, None);
        }
    }

    /// Makes one a task; `refused`, where the runtime doesn't, takes back what else the press showed.
    pub fn make_task(&self, task: Moved, refused: impl FnOnce() + 'static) {
        self.dismiss();
        self.go(Move::Task, Move::Task, task, Some(Box::new(refused)));
    }

    fn send<C>(&self, payload: Value) -> BoxedLocal<Result<(), Failed>>
    where
        C: Call + 'static,
        C::Payload: DeserializeOwned,
        C::Success: 'static,
    {
        send::<C>(&self.workspace, payload)
    }

    fn go(&self, act: Move, shown: Move, task: Moved, refused: Option<Refused>) {
        let id = command_id();
        let clears = act == Move::Clear;
        let mut edit = Edit::new(ObjectKind::Card, &task.task_id, move |card| {
            card.and_then(|card| moved_card(shown, card))
        });
        // A clear shows in steps, its card worked out again once its lead stops: held until it has.
        if clears {
            edit = edit.until(left_scratch);
        }
        let mut payload = json!({ "commandId": id, "taskId": task.task_id });
        let send = if clears {
            self.send::<calls::MarkTaskDone>(payload)
        } else {
            payload["shelf"] = Value::Null;
            self.send::<calls::ShelveTask>(payload)
        };
        self.said
            .update(|said| said.moving.insert(task.task_id.clone()));
        let press = StorePress {
            command_id: id.clone(),
            edits: vec![edit],
        };
        let sent = self.workspace.synced().press(press, send);
        let (workspace, state) = (self.workspace.clone(), self.said.clone());
        self.scope.detach(async move {
            let text = asides_text();
            let why = async {
                let lost = match sent.await {
                    Ok(()) => None,
                    // Refused, the store took it back; lost on the way, it holds it until the workspace says whether it ran.
                    Err(failed) => {
                        let synced = workspace.synced();
                        let held = synced.store().screens().presses_held();
                        if !held.read(&synced.snapshot()).contains(&id) {
                            return Some(failed.words());
                        }
                        Some(failed)
                    }
                };
                // As the workspace has it once the press is let go, by its task's state: a clear it answered leaves the aside on
                // Scratch where something of it opened meanwhile, and a move lost on the way that it never made does too.
                let card = settled_card(&workspace, &id, &task.task_id).await?;
                let card: CardObject = serde_json::from_value(card.to_json()).ok()?;
                let task = card.task?;
                let stays = task.scratch == Some(true)
                    && match clears {
                        true => task.state == "open",
                        false => lost.is_some(),
                    };
                stays.then(|| {
                    lost.map_or_else(|| text.still_open.to_owned(), |failed| failed.words())
                })
            }
            .await;
            let title = text.named(&task.title);
            let back = why.is_some();
            state.update(|said| {
                said.moving.remove(&task.task_id);
                if let Some(why) = why {
                    said.failed = Some(match clears {
                        true => text.clear_failed(&title, &why),
                        false => text.task_failed(&title, &why),
                    });
                }
            });
            if let Some(refused) = refused.filter(|_| back) {
                refused();
            }
        });
    }
}

fn send<C>(workspace: &Workspace, payload: Value) -> BoxedLocal<Result<(), Failed>>
where
    C: Call + 'static,
    C::Payload: DeserializeOwned,
    C::Success: 'static,
{
    let calls = workspace.calls().clone();
    async move {
        let payload = serde_json::from_value(payload).map_err(|_| Failed::not_sent())?;
        calls.call::<C>(payload).await.map(|_| ())
    }
    .boxed_local()
}

/// A start under way: its thread once it lands, or none where it couldn't start.
#[derive(Default)]
pub(crate) struct Start {
    landed: RefCell<Option<Option<String>>>,
    waiting: RefCell<Vec<Waker>>,
}

impl Start {
    pub(crate) fn land(&self, thread: Option<String>) {
        *self.landed.borrow_mut() = Some(thread);
        for waker in self.waiting.take() {
            waker.wake();
        }
    }

    pub(crate) async fn thread(&self) -> Option<String> {
        poll_fn(|context| match &*self.landed.borrow() {
            Some(thread) => Poll::Ready(thread.clone()),
            None => {
                self.waiting.borrow_mut().push(context.waker().clone());
                Poll::Pending
            }
        })
        .await
    }
}

/// The first words of a new one on their way: as they go, what they are called by, how they show meanwhile, and what goes with
/// them.
struct First {
    said: String,
    title: String,
    items: Vec<ThreadItem>,
    sending: String,
    outgoing: Outgoing,
}

/// Whether nothing goes with the words.
fn plain(outgoing: &Outgoing) -> bool {
    sent_with(Some(outgoing)) == SentWith::default()
}

/// What an aside is called: by the person's own words, else by what goes in their place.
fn titled_by(own: &str, words: &str, outgoing: &Outgoing) -> String {
    let named = || {
        let picture = outgoing.pictures.first().and_then(|one| one.name.clone());
        picture.or_else(|| Some(outgoing.attached.first()?.name.clone()))
    };
    [aside_title(own), aside_title(words)]
        .into_iter()
        .find(|title| !title.is_empty())
        .or_else(named)
        .unwrap_or_default()
}

/// The words just said in a new one, shown until its thread has them.
#[derive(Clone, Debug)]
struct SaidHere {
    task_id: String,
    title: String,
    items: Vec<ThreadItem>,
}

#[derive(Clone, Debug)]
struct Pane {
    opened: AsideOpen,
    /// The one whose first words just went from here: first among the pills until the board has its first exchange.
    sent: Option<String>,
    said: Option<SaidHere>,
    /// The lead the person picked for a new one, in its composer, after +: its own, never the coordinator's.
    picked: Option<(String, PlanStep)>,
}

/// What the asides are read from, as their screen has it now.
#[derive(Clone, Default)]
pub struct Seen {
    /// Who leads a new one, unless the person picks another for it: the coordinator's composer's pick.
    pub lead: Option<PlanStep>,
    pub board: Option<Rc<BoardSnapshot>>,
    /// The board's chats on Scratch.
    pub scratch: Vec<Task>,
    /// Every task on the board, as the person's moves leave it, to tell one that left Scratch.
    pub tasks: Vec<Task>,
}

/// Where a press on an aside takes the person.
#[derive(Clone)]
pub struct AsideWays {
    /// To a task, by its thread.
    pub on_task: Rc<dyn Fn(&str)>,
    /// Taken to a task that wasn't made after all: back here, where they are still on it, to the aside and why.
    pub on_task_refused: Rc<dyn Fn(&str)>,
}

struct Inner {
    workspace: Rc<Workspace>,
    scope: Scope,
    project_id: String,
    moves: AsideMoves,
    ways: AsideWays,
    pane: State<Pane>,
    seen: RefCell<Seen>,
    saying: RefCell<HashSet<String>>,
    /// Each one started here, as its start lands; and the lead it started on.
    starts: RefCell<HashMap<String, Rc<Start>>>,
    leads: RefCell<HashMap<String, PlanStep>>,
    sendings: RefCell<Sendings>,
}

/// Which conversation the coordinator's pane shows, and the starting of new asides. Clones are the same.
#[derive(Clone)]
pub struct AsidesModel(Rc<Inner>);

/// Why the first words of an aside didn't go: there was nowhere for them, or the runtime refused.
#[derive(Debug)]
pub enum Unsaid {
    Nowhere,
    Failed(Failed),
}

impl From<Failed> for Unsaid {
    fn from(failed: Failed) -> Unsaid {
        Unsaid::Failed(failed)
    }
}

impl AsidesModel {
    pub fn new(
        workspace: Rc<Workspace>,
        project_id: &str,
        ways: AsideWays,
        scope: &Scope,
    ) -> AsidesModel {
        AsidesModel(Rc::new(Inner {
            moves: AsideMoves::new(workspace.clone(), scope),
            workspace,
            scope: scope.clone(),
            project_id: project_id.to_owned(),
            ways,
            pane: State::new(
                Pane {
                    opened: AsideOpen::Coordinator,
                    sent: None,
                    said: None,
                    picked: None,
                },
                scope,
            ),
            seen: RefCell::default(),
            saying: RefCell::default(),
            starts: RefCell::default(),
            leads: RefCell::default(),
            sendings: RefCell::default(),
        }))
    }

    pub fn moves(&self) -> &AsideMoves {
        &self.0.moves
    }

    /// What they are read from now. The one just sent keeps its place until the board has its first exchange, or it leaves
    /// Scratch: cleared, or made work. Then it is let go, for good: the board's reads never bring back a pill for it.
    pub fn see(&self, seen: Seen) {
        let moving = self.0.moves.moving();
        self.0.pane.update_if(|pane| {
            let Some(sent) = &pane.sent else {
                return false;
            };
            let task = seen.tasks.iter().find(|one| &one.task_id == sent);
            let done = moving.contains(sent)
                || task.is_some_and(|task| !opens_in_place(task) || task.latest.is_some());
            if done {
                pane.sent = None;
            }
            done
        });
        *self.0.seen.borrow_mut() = seen;
    }

    fn task(&self, task_id: &str) -> Option<Task> {
        let seen = self.0.seen.borrow();
        seen.tasks
            .iter()
            .find(|one| one.task_id == task_id)
            .cloned()
    }

    /// An aside as the board has it, which a pill and a move are of: on Scratch, or one that waits on the person, which is
    /// still an aside though the board lists it under Needs you. None until the board has read it.
    fn held(&self, task_id: &str) -> Option<Task> {
        let seen = self.0.seen.borrow();
        seen.scratch
            .iter()
            .find(|one| one.task_id == task_id)
            .or_else(|| {
                (seen.tasks.iter()).find(|one| one.task_id == task_id && opens_in_place(one))
            })
            .cloned()
    }

    /// What the pane shows: one that left Scratch, for the board or cleared, gives it back to the coordinator.
    pub fn open(&self) -> AsideOpen {
        let opened = self.0.pane.read(|pane| pane.opened.clone());
        let left = (opened.task_id())
            .and_then(|id| self.task(id))
            .is_some_and(|task| !opens_in_place(&task));
        if left { AsideOpen::Coordinator } else { opened }
    }

    fn set_open(&self, open: AsideOpen) {
        self.0.pane.update(|pane| pane.opened = open);
    }

    /// The one just started, first among the pills until the board has its first exchange.
    pub fn first(&self) -> Option<String> {
        match self.open() {
            AsideOpen::New { task_id, .. } => Some(task_id),
            _ => self.0.pane.read(|pane| pane.sent.clone()),
        }
    }

    /// What the one just started is titled, before the board says it.
    pub fn title(&self) -> Option<String> {
        let first = self.first()?;
        self.0.pane.read(|pane| {
            let said = pane.said.as_ref().filter(|said| said.task_id == first);
            said.map(|said| said.title.clone())
        })
    }

    /// The person's first words in the new one open, until its thread shows them.
    pub fn items(&self) -> Vec<ThreadItem> {
        let AsideOpen::New { task_id, .. } = self.open() else {
            return Vec::new();
        };
        self.0.pane.read(|pane| {
            let said = pane.said.as_ref().filter(|said| said.task_id == task_id);
            said.map(|said| said.items.clone()).unwrap_or_default()
        })
    }

    /// Who leads the new one open, as its picker shows: the person's pick for it, or else the coordinator's composer's. None
    /// while none is.
    pub fn lead(&self) -> Option<PlanStep> {
        let AsideOpen::New { task_id, .. } = self.open() else {
            return None;
        };
        self.0
            .pane
            .read(|pane| pane.picked.clone())
            .filter(|(id, _)| *id == task_id)
            .map(|(_, lead)| lead)
            .or_else(|| self.0.seen.borrow().lead.clone())
    }

    /// A pick in the new one's composer: its lead, for its first words; the coordinator's is left as it was.
    pub fn choose(&self, lead: PlanStep) {
        if let AsideOpen::New { task_id, .. } = self.open() {
            self.0
                .pane
                .update(|pane| pane.picked = Some((task_id, lead)));
        }
    }

    fn start(&self, task_id: String, quote: Option<String>) {
        let Some(lead) = self.0.seen.borrow().lead.clone() else {
            return;
        };
        self.set_open(AsideOpen::New {
            task_id: task_id.clone(),
            thread_id: None,
            quote,
        });
        self.0
            .leads
            .borrow_mut()
            .insert(task_id.clone(), lead.clone());
        let start = Rc::new(Start::default());
        self.0
            .starts
            .borrow_mut()
            .insert(task_id.clone(), start.clone());
        let made = self.start_task(json!({ "title": "", "taskId": task_id }), &lead);
        let model = self.clone();
        self.0.scope.detach(async move {
            let Ok((_, thread)) = made.await else {
                return start.land(None);
            };
            // Read while the person writes: the first words open a ready conversation, without a skeleton between composers.
            let reads = model.0.workspace.reads();
            reads.read_ahead(&keys::thread(&thread));
            model.0.pane.update(|pane| {
                if let AsideOpen::New {
                    task_id: open,
                    thread_id,
                    ..
                } = &mut pane.opened
                    && *open == task_id
                {
                    *thread_id = Some(thread.clone());
                }
            });
            start.land(Some(thread));
        });
    }

    /// Starts a chat in the project on `lead`: its task and its thread.
    fn start_task(
        &self,
        extra: Value,
        lead: &PlanStep,
    ) -> BoxedLocal<Result<(String, String), Failed>> {
        let mut payload = json!({
            "projectId": self.0.project_id,
            "steps": [lead],
            "chat": true,
        });
        if let (Value::Object(all), Value::Object(more)) = (&mut payload, extra) {
            all.extend(more);
        }
        let calls = self.0.workspace.calls().clone();
        async move {
            let payload = command::<calls::StartTask>(payload)?;
            let started = calls.call::<calls::StartTask>(payload).await?;
            Ok((started.id, started.thread_id))
        }
        .boxed_local()
    }

    /// The pill's +, or the coordinator's words asked about: a new aside, open, waiting for the person's words. One
    /// opened and left unsaid is opened again, rather than another.
    pub fn begin(&self, quote: Option<String>) {
        if let AsideOpen::New {
            task_id, thread_id, ..
        } = self.open()
        {
            return self.set_open(AsideOpen::New {
                task_id,
                thread_id,
                quote,
            });
        }
        let unsaid = {
            let seen = self.0.seen.borrow();
            (seen.scratch.iter())
                .find(|one| one.unsaid == Some(true) && one.phase != TaskPhase::Settled)
                .cloned()
        };
        match unsaid {
            Some(one) => self.set_open(AsideOpen::New {
                task_id: one.task_id.clone(),
                thread_id: Some(one.thread_id.clone()),
                quote,
            }),
            None => self.start(
                format!("task_{}", command_id().trim_start_matches("cmd_")),
                quote,
            ),
        }
    }

    /// A pill: the coordinator's conversation, by none, or an aside's. One that waits on the person opens here too, as its
    /// card's Answer opens it.
    pub fn pick(&self, task_id: Option<&str>) {
        if let AsideOpen::New { task_id: open, .. } = self.open()
            && task_id == Some(open.as_str())
        {
            return;
        }
        let one = task_id.and_then(|id| self.held(id));
        self.set_open(match one {
            None => AsideOpen::Coordinator,
            Some(one) if one.unsaid == Some(true) => AsideOpen::New {
                task_id: one.task_id.clone(),
                thread_id: Some(one.thread_id.clone()),
                quote: None,
            },
            Some(one) => AsideOpen::Aside {
                task_id: one.task_id.clone(),
                thread_id: one.thread_id.clone(),
            },
        });
    }

    pub fn back(&self) {
        self.set_open(AsideOpen::Coordinator);
    }

    pub fn drop_quote(&self) {
        self.0.pane.update(|pane| {
            if let AsideOpen::New { quote, .. } = &mut pane.opened {
                *quote = None;
            }
        });
    }

    /// Clears asides, by their ×s or "N older": they leave the pills at once, and the pane goes back to the coordinator where
    /// one was open. A new one, nothing said in it, is only closed: it waits, ready, for the next +.
    pub fn clear(&self, task_ids: &[String]) {
        if let Some(open) = self.open().task_id()
            && task_ids.iter().any(|id| id == open)
        {
            self.back();
        }
        let tasks = (task_ids.iter())
            .filter_map(|id| self.held(id))
            .filter(|one| one.unsaid != Some(true))
            .map(|one| Moved::from(&*one))
            .collect();
        let board = self.0.seen.borrow().board.clone();
        self.0.moves.clear(tasks, board.as_deref());
    }

    /// Whether the aside open can be made a task now: the board has it, so the press puts its card there at once.
    pub fn movable(&self) -> bool {
        match self.open() {
            AsideOpen::Aside { task_id, .. } => self.held(&task_id).is_some(),
            _ => false,
        }
    }

    /// Make it a task, whatever it is doing: it is work on the board at once, the pane goes back to the coordinator, and the
    /// person is taken to it. One whose card the board's read has dropped since is made one all the same.
    pub fn make_task(&self, task_id: &str) {
        let here = match self.open() {
            AsideOpen::Aside {
                task_id: open,
                thread_id,
            } if open == task_id => Some(thread_id),
            _ => None,
        };
        let held = self.held(task_id);
        let Some(thread_id) = (held.as_ref().map(|one| one.thread_id.clone())).or(here.clone())
        else {
            return;
        };
        let moved = held.map_or_else(
            || Moved {
                task_id: task_id.to_owned(),
                title: String::new(),
                waits_for_checkout: None,
            },
            |one: Task| Moved::from(&*one as &BoardTask),
        );
        if here.is_some() {
            self.back();
        }
        let (model, id, thread) = (self.clone(), task_id.to_owned(), thread_id.clone());
        self.0.moves.make_task(moved, move || {
            // The aside again, as it was, unless they opened another since.
            model.0.pane.update(|pane| {
                if pane.opened == AsideOpen::Coordinator {
                    pane.opened = AsideOpen::Aside {
                        task_id: id,
                        thread_id: thread.clone(),
                    };
                }
            });
            (model.0.ways.on_task_refused)(&thread);
        });
        (self.0.ways.on_task)(&thread_id);
    }

    /// The new aside open as `was` is another's now, started again: the one its words go to.
    fn is_now(&self, was: &str, (id, thread): &(String, String), lead: &PlanStep) {
        let start = Rc::new(Start::default());
        start.land(Some(thread.clone()));
        self.0.starts.borrow_mut().insert(id.clone(), start);
        self.0.leads.borrow_mut().insert(id.clone(), lead.clone());
        self.0.pane.update(|pane| {
            if let Some(said) = pane.said.as_mut().filter(|said| said.task_id == was) {
                said.task_id = id.clone();
            }
            if let AsideOpen::New {
                task_id, thread_id, ..
            } = &mut pane.opened
                && task_id == was
            {
                (*task_id, *thread_id) = (id.clone(), Some(thread.clone()));
            }
        });
    }

    /// Words, with what goes with them, to a thread whose lead was `was`, on `lead`, picked now: another agent takes the thread, another model or effort
    /// it.
    fn send_on(
        &self,
        thread_id: &str,
        body: &str,
        was: Option<PlanStep>,
        lead: &PlanStep,
        outgoing: &Outgoing,
    ) -> BoxedLocal<Result<(), Failed>> {
        let outgoing = outgoing.clone();
        let workspace = self.0.workspace.clone();
        let (thread_id, body, lead) = (thread_id.to_owned(), body.to_owned(), lead.clone());
        async move {
            let go = |mut payload: Value| {
                payload["threadId"] = json!(thread_id);
                payload["commandId"] = json!(command_id());
                payload
            };
            let effort = lead.effort.clone().flatten();
            if let Some(was) = was.filter(|was| !same_lead(was, &lead)) {
                if was.agent_id != lead.agent_id {
                    let mut payload = json!({ "agentId": lead.agent_id, "body": body });
                    if let Some(model) = &lead.model {
                        payload["model"] = json!(model);
                    }
                    if let Some(effort) = effort {
                        payload["effort"] = json!(effort);
                    }
                    let payload = with_outgoing(payload, &outgoing);
                    return send::<calls::SwitchAgent>(&workspace, go(payload)).await;
                }
                if let Some(model) = (lead.model.as_ref()).filter(|_| lead.model != was.model) {
                    send::<calls::SetModel>(&workspace, go(json!({ "model": model }))).await?;
                }
                if let Some(effort) = effort.filter(|_| lead.effort != was.effort) {
                    send::<calls::SetEffort>(&workspace, go(json!({ "effort": effort }))).await?;
                }
            }
            let payload = json!({ "body": body, "disposition": "after_current" });
            let payload = with_outgoing(payload, &outgoing);
            send::<calls::Send>(&workspace, go(payload)).await
        }
        .boxed_local()
    }

    /// The thread's items as the window holds them, changed; nothing where it holds none.
    fn change_items(
        &self,
        thread_id: &str,
        change: impl FnOnce(&mut Sendings, &[ThreadItem]) -> Vec<ThreadItem>,
    ) {
        let sendings = &self.0.sendings;
        (self.0.workspace.reads()).set::<ThreadSnapshot>(&keys::thread(thread_id).key, |now| {
            now.map(|now| ThreadSnapshot {
                items: change(&mut sendings.borrow_mut(), &now.items),
                ..now.clone()
            })
        });
    }

    /// The person's first words in the new aside, with what goes with them: to its thread, under what it quotes, naming it
    /// by what they wrote themselves (`titled`); it opens. The words show from the press.
    pub fn say(
        &self,
        body: &str,
        titled: &str,
        outgoing: &Outgoing,
    ) -> BoxedLocal<Result<(), Unsaid>> {
        let words = body.trim().to_owned();
        let (AsideOpen::New { task_id, quote, .. }, Some(lead)) = (self.open(), self.lead()) else {
            return async { Err(Unsaid::Nowhere) }.boxed_local();
        };
        if words.is_empty() && plain(outgoing)
            || !self.0.saying.borrow_mut().insert(task_id.clone())
        {
            return async { Err(Unsaid::Nowhere) }.boxed_local();
        }
        let said = aside_words(&words, quote.as_deref());
        let (sending, items) = self.0.sendings.borrow_mut().sending(
            &[],
            &Message {
                text: said.clone(),
                dictated: outgoing.dictated,
                pictures: outgoing.pictures.clone(),
                files: outgoing.attached.clone(),
                comments: outgoing.comments.clone(),
                ..Message::default()
            },
            &althar_words::clock::now().to_string(),
        );
        let title = titled_by(titled, &words, outgoing);
        self.0.pane.update(|pane| {
            pane.said = Some(SaidHere {
                task_id: task_id.clone(),
                title: title.clone(),
                items: items.clone(),
            });
        });
        let (model, outgoing) = (self.clone(), outgoing.clone());
        async move {
            let first = First {
                said,
                title,
                items,
                sending,
                outgoing,
            };
            let went = model.deliver(&task_id, &first, lead).await;
            model.0.saying.borrow_mut().remove(&task_id);
            if went.is_err() {
                model.0.pane.update(|pane| {
                    pane.said.take_if(|one| one.items == first.items);
                });
            }
            Ok(went?)
        }
        .boxed_local()
    }

    async fn deliver(&self, task_id: &str, first: &First, lead: PlanStep) -> Result<(), Failed> {
        let First {
            said,
            title,
            items,
            sending,
            outgoing,
        } = first;
        let start = self.0.starts.borrow().get(task_id).cloned();
        let thread = match (self.open(), start) {
            (
                AsideOpen::New {
                    thread_id: Some(thread),
                    task_id: open,
                    ..
                },
                _,
            ) if open == task_id => Some(thread),
            (_, Some(start)) => start.thread().await,
            _ => None,
        };
        let reads = self.0.workspace.reads().clone();
        // It couldn't start as + was pressed: once more, now, and what a start can't carry goes to it after, as it would have.
        let again = match &thread {
            None if !plain(outgoing) => {
                let made = self.start_task(json!({ "title": title }), &lead).await?;
                self.is_now(task_id, &made, &lead);
                Some(made)
            }
            _ => None,
        };
        let (task_id, thread) = match &again {
            Some((id, thread)) => (id.as_str(), Some(thread.clone())),
            None => (task_id, thread),
        };
        let Some(thread_id) = thread else {
            // The same, started with the words themselves.
            let extra = json!({ "title": title, "description": said });
            let (id, thread_id) = self.start_task(extra, &lead).await?;
            let _ = reads
                .fetch(&keys::thread(&thread_id), Lane::Immediate)
                .await;
            self.0.pane.update(|pane| {
                pane.sent = Some(id.clone());
                // Where they are still on it: they may have gone to another meanwhile.
                if let AsideOpen::New { task_id: open, .. } = &pane.opened
                    && open == task_id
                {
                    pane.opened = AsideOpen::Aside {
                        task_id: id,
                        thread_id,
                    };
                }
            });
            return Ok(());
        };
        // On the lead the composer has picked now: where it changed since +, the words go to that one, as a task's composer
        // hands over.
        let was = self.0.leads.borrow().get(task_id).cloned().or_else(|| {
            let task = self.held(task_id)?;
            let steps = &task.plan.as_ref()?.steps;
            (steps.iter())
                .find(|step| step.key == PlanStepKey::Implement)
                .cloned()
        });
        // The words go at once, not after its thread is read: the aside shows them meanwhile, and its thread, where the window
        // holds it, has them too; one it doesn't hold yet is read with them below.
        self.change_items(&thread_id, |sendings, now| sendings.merge_items(now, items));
        let rename = send::<calls::RenameTask>(
            &self.0.workspace,
            json!({ "commandId": command_id(), "taskId": task_id, "title": title }),
        );
        let (_, went) = zip(rename, self.send_on(&thread_id, said, was, &lead, outgoing)).await;
        if let Err(failed) = went {
            self.change_items(&thread_id, |sendings, now| {
                sendings.unsent(now, sending, said)
            });
            return Err(failed);
        }
        if let Some(accepted) = &outgoing.on_accepted {
            accepted();
        }
        // Its own copy stays until the stored one arrives. A failed read never sends it twice.
        let _ = reads
            .fetch(&keys::thread(&thread_id), Lane::Immediate)
            .await;
        self.0.leads.borrow_mut().insert(task_id.to_owned(), lead);
        self.0.pane.update(|pane| {
            pane.sent = Some(task_id.to_owned());
            if let AsideOpen::New { task_id: open, .. } = &pane.opened
                && open == task_id
            {
                pane.opened = AsideOpen::Aside {
                    task_id: task_id.to_owned(),
                    thread_id,
                };
            }
        });
        Ok(())
    }
}
