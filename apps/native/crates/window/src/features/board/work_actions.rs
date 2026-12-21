//! What the person does from a dock, on the board or the home (`useWorkActions`): answer a call, accept a pull request
//! by merging it, push what the lead committed, merge work that ended on its branch here, open its pull request, send
//! the work back to its lead with a note, or settle a finished task that isn't a change (Done) or keep it for later.
//! Each says what went wrong, if it did. Each that settles a card in one press is kept on this computer as so
//! (DEV-173), to count what Needs you held that wasn't a decision.
//!
//! Done, Keep and Abandon move the card from the press, held over it in the window's store until what the press caused
//! arrives; one the runtime answered without moving comes back, saying so. The others' cards stay busy from the press
//! until its answer.
//!
//! Each action marks its card before it returns, so the press shows in the frame it is made; what it gives back is the
//! rest of it, which its caller runs on its scope and which says whether it went through.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, Waker};

use althar_client::{Failed, Press, Workspace, command_id, refusal_of};
use althar_contract::{
    AbandonTaskPayload, AlwaysScope, AnswerPayload, AnswerPayloadDecision, AnswerStuckPayload,
    AnswerStuckPayloadAnswer, ApiError, BoardTask, Disposition, FixAfterMergePayload,
    FixWithCoordinatorPayload, GetCoordinatorPayload, GetThreadPayload, KeepTaskForLaterPayload,
    LeaveAfterMergePayload, MarkTaskDonePayload, MergeHerePayload, MergeHerePayloadHead,
    OnePressAction, OpenChangePayload, PushPayload, ResolveConflictsNowPayload, ResumeTaskPayload,
    SendPayload, SettledWithOnePressPayload, ShipPayload, StartSessionPayload, TaskAction,
    TaskPhase, calls,
};
use althar_store::store::{Edit, ListenerId, Press as StorePress, Shown};
use althar_store::wire::ObjectKind;
use althar_words::words;
use futures_lite::future::{BoxedLocal, FutureExt};
use jiff::Timestamp;
use serde_json::Value;

use super::lanes::Task;
use crate::data::merges::{Merge, Merges, ShownTask};
use crate::model::{Scope, State};
use crate::shared::calls::unmoved_why;
use crate::shared::composer::plan_it::plan_it;
use crate::shared::merges::merge_here::heads_of;

/// Which of a task's actions failed last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Push,
    Merge,
    Ship,
    Other,
}

/// What went wrong with a task's last push or merge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionFailure {
    pub action: Action,
    pub message: String,
}

/// What an action marks its task busy with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    MergingHere,
    Sending,
    Opening,
    Pushing,
    Shipping,
    AnsweringAfterMerge,
    Settling,
    Resolving,
}

/// What is under way, and what failed, as the cards read it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marks {
    pub error: Option<String>,
    /// What last failed for each task, which action it was, and why, for its own card to say; a task's is cleared when
    /// it is tried again, and no other's.
    pub failed: HashMap<String, ActionFailure>,
    /// Merging here is this screen's; a pull request's merge is the window's, wherever it was pressed.
    pub merging_here: HashSet<String>,
    /// The tasks a note is on its way back to.
    pub sending: HashSet<String>,
    /// The tasks whose pull requests are being opened.
    pub opening: HashSet<String>,
    /// The tasks whose commits are being pushed.
    pub pushing: HashSet<String>,
    /// The tasks being shipped: what waits on their branch, reviewed first where their plan says, then sent up.
    pub shipping: HashSet<String>,
    /// The tasks whose review after a merge the person is answering, Fix it or Leave it.
    pub answering_after_merge: HashSet<String>,
    /// The tasks being marked done or kept for later.
    pub settling: HashSet<String>,
    /// The tasks whose conflict the lead is being asked to resolve, by the person's Resolve now.
    pub resolving: HashSet<String>,
}

impl Marks {
    fn of(&mut self, mark: Mark) -> &mut HashSet<String> {
        match mark {
            Mark::MergingHere => &mut self.merging_here,
            Mark::Sending => &mut self.sending,
            Mark::Opening => &mut self.opening,
            Mark::Pushing => &mut self.pushing,
            Mark::Shipping => &mut self.shipping,
            Mark::AnsweringAfterMerge => &mut self.answering_after_merge,
            Mark::Settling => &mut self.settling,
            Mark::Resolving => &mut self.resolving,
        }
    }
}

/// Where Done and Keep for later move a card: settled, or kept for later, as the runtime's card then says; and,
/// abandoned, that it was: Settled says so, not Done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Moved {
    Settled { abandoned: bool },
    Kept,
}

impl Moved {
    fn phase(self) -> TaskPhase {
        match self {
            Moved::Settled { .. } => TaskPhase::Settled,
            Moved::Kept => TaskPhase::Kept,
        }
    }
}

/// A card as a press that settles it, or keeps it for later, shows it: moved there from the press, until the workspace
/// says it.
fn moved_to(to: Moved, at: &str, card: &Shown) -> Option<Shown> {
    if !card.has_task() {
        return Some(card.clone());
    }
    card.with(|json| {
        let settled = matches!(to, Moved::Settled { .. });
        json.insert("settled".into(), Value::Bool(settled));
        if let Some(Value::Object(task)) = json.get_mut("task") {
            task.insert("phase".into(), Value::String(to.phase().as_str().into()));
            if to == (Moved::Settled { abandoned: true }) {
                task.insert("state".into(), Value::String("abandoned".into()));
            }
            if settled {
                task.insert("settledAt".into(), Value::String(at.to_owned()));
            }
        }
    })
    .ok()
    .map(Arc::new)
}

/// Now, as JavaScript's `toISOString` says it: the time of day, which the scope's clock, counting from when the app
/// started, doesn't keep.
fn now_iso() -> String {
    Timestamp::now()
        .strftime("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

/// Whether the store still holds a press, by its command.
fn holds(workspace: &Workspace, command_id: &str) -> bool {
    let synced = workspace.synced();
    let snapshot = synced.snapshot();
    let held = synced.store().screens().presses_held();
    held.read(&snapshot).contains(command_id)
}

/// Done once the store lets go of a press: what it caused arrived, or it was taken back.
struct LetGo {
    workspace: Rc<Workspace>,
    command_id: String,
    listening: Option<ListenerId>,
    waker: Arc<Mutex<Option<Waker>>>,
}

impl Future for LetGo {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let this = self.get_mut();
        *this.waker.lock().unwrap_or_else(PoisonError::into_inner) = Some(cx.waker().clone());
        if this.listening.is_none() {
            let waker = this.waker.clone();
            this.listening = Some(this.workspace.synced().subscribe(Box::new(move |_| {
                if let Some(waker) = waker.lock().unwrap_or_else(PoisonError::into_inner).take() {
                    waker.wake();
                }
            })));
        }
        if holds(&this.workspace, &this.command_id) {
            Poll::Pending
        } else {
            Poll::Ready(())
        }
    }
}

impl Drop for LetGo {
    fn drop(&mut self) {
        if let Some(id) = self.listening.take() {
            self.workspace.synced().unsubscribe(id);
        }
    }
}

/// Once a press is let go, what caused it arrived or it was taken back: a card as the workspace then has it, if the
/// store holds it (`settledCard`).
pub async fn settled_card(workspace: &Rc<Workspace>, command_id: &str, id: &str) -> Option<Shown> {
    LetGo {
        workspace: workspace.clone(),
        command_id: command_id.to_owned(),
        listening: None,
        waker: Arc::default(),
    }
    .await;
    let synced = workspace.synced();
    let snapshot = synced.snapshot();
    let cards = synced.store().screens().cards_by_id(&[id.to_owned()]);
    cards.read(&snapshot).first().cloned().flatten()
}

struct Inner {
    workspace: Rc<Workspace>,
    scope: Scope,
    merges: Merges,
    marks: State<Marks>,
    /// The tasks shown, by which a merge that went through shows as merging until it reads so, and a card's call is
    /// counted where it was in Needs you as it was pressed.
    tasks: State<Vec<Task>>,
}

/// What the actions act on, and what is under way. Clones are the same.
#[derive(Clone)]
pub struct WorkActions(Rc<Inner>);

/// A press as an action makes it, given what it shows: the command's id, and the press under way, shown already.
type Act = Box<dyn FnOnce(Vec<Edit>) -> (String, BoxedLocal<Result<(), Failed>>)>;

impl WorkActions {
    /// The actions on `workspace`, its merges the window's (`merges`), so a merge pressed anywhere shows here.
    pub fn new(workspace: Rc<Workspace>, merges: Merges, scope: &Scope) -> WorkActions {
        WorkActions(Rc::new(Inner {
            workspace,
            scope: scope.clone(),
            merges,
            marks: State::new(Marks::default(), scope),
            tasks: State::new(Vec::new(), scope),
        }))
    }

    /// The tasks shown now, as the screen read them.
    pub fn set_tasks(&self, tasks: Vec<Task>) {
        let same = self.0.tasks.read(|now| {
            now.len() == tasks.len() && now.iter().zip(&tasks).all(|(a, b)| Arc::ptr_eq(a, b))
        });
        if !same {
            self.0.tasks.set(tasks);
        }
    }

    pub fn marks(&self) -> Marks {
        self.0.marks.cloned()
    }

    pub fn error(&self) -> Option<String> {
        self.0.marks.read(|marks| marks.error.clone())
    }

    fn shown(&self) -> Vec<ShownTask> {
        self.0
            .tasks
            .read(|tasks| tasks.iter().map(|task| ShownTask::from(&**task)).collect())
    }

    /// The tasks being merged: their pull requests, wherever in the window Merge was pressed, or their branches here.
    pub fn merging(&self) -> HashSet<String> {
        let mut merging = self.0.merges.merging(&self.shown()).merging;
        self.0
            .marks
            .read(|marks| merging.extend(marks.merging_here.iter().cloned()));
        merging
    }

    /// Of those, the tasks going into their branch's merge queue, there from just after the press.
    pub fn queuing(&self) -> HashSet<String> {
        self.0.merges.merging(&self.shown()).queuing
    }

    /// What last failed for each task: a merge's as the window keeps it, under any other's of its own.
    pub fn failed(&self) -> HashMap<String, ActionFailure> {
        let mut failed: HashMap<String, ActionFailure> = self
            .0
            .merges
            .merging(&self.shown())
            .failed
            .into_iter()
            .map(|(task_id, message)| {
                (
                    task_id,
                    ActionFailure {
                        action: Action::Merge,
                        message,
                    },
                )
            })
            .collect();
        self.0.marks.read(|marks| {
            failed.extend(
                marks
                    .failed
                    .iter()
                    .map(|(id, failure)| (id.clone(), failure.clone())),
            )
        });
        failed
    }

    /// Says what went wrong reading what the actions act on.
    pub fn fail(&self, failure: &Failed) {
        let said = failure.words();
        self.0.marks.update(|marks| marks.error = Some(said));
    }

    pub fn dismiss_error(&self) {
        self.0.marks.update_if(|marks| marks.error.take().is_some());
    }

    /// Whether a task's card is in Needs you as it is pressed, as last shown: Done on one kept for later settles none
    /// there.
    fn in_needs(&self, task_id: &str) -> bool {
        self.0.tasks.read(|tasks| {
            tasks.iter().any(|task| {
                task.task_id == task_id
                    && matches!(task.phase, TaskPhase::Waiting | TaskPhase::Ready)
            })
        })
    }

    /// Kept by the way: what fails to keep it changes nothing the person sees. A task's press counts where its card was
    /// in Needs you before it was pressed (`from`); a call's always is.
    fn pressed(&self, from: bool, through: bool, press: SettledWithOnePressPayload) -> bool {
        if from && through {
            let kept = self
                .0
                .workspace
                .calls()
                .call::<calls::SettledWithOnePress>(press);
            self.0.scope.detach(async move {
                let _ = kept.await;
            });
        }
        through
    }

    fn one_press(task_id: &str, action: OnePressAction) -> SettledWithOnePressPayload {
        SettledWithOnePressPayload {
            action,
            task_id: Some(task_id.to_owned()),
            attention_id: None,
            command_id: command_id(),
            extra: Default::default(),
        }
    }

    /// Runs an action, marking the task busy with it meanwhile (each task on its own, so cards act side by side);
    /// whether it went through. Each is a press held over the store under its command's id until what it caused
    /// arrives, a change that names it, so the card is busy until it shows what the press did. One that moves its card
    /// at once (`to`) shows it moved from the press; one the runtime answered without moving comes back, saying so.
    fn busy(
        &self,
        mark: Mark,
        task_id: &str,
        act: Act,
        action: Action,
        to: Option<Moved>,
    ) -> BoxedLocal<bool> {
        let (this, task_id) = (self.clone(), task_id.to_owned());
        self.0.marks.update(|marks| {
            marks.of(mark).insert(task_id.clone());
            marks.error = None;
            marks.failed.remove(&task_id);
        });
        // One that moves its card shows it moved from the press, held over it in the store until what it caused
        // arrives.
        let edits = match to {
            None => Vec::new(),
            Some(to) => {
                let at = now_iso();
                vec![Edit::new(ObjectKind::Card, task_id.clone(), move |card| {
                    card.and_then(|card| moved_to(to, &at, card))
                })]
            }
        };
        let (command, sent) = act(edits);
        async move {
            let went: Result<(), Failed> = async {
                let mut lost = None;
                if let Err(failure) = sent.await {
                    // Refused, the store took it back; lost on the way, it holds it until the workspace says whether
                    // it ran.
                    if !holds(&this.0.workspace, &command) {
                        return Err(failure);
                    }
                    lost = Some(failure);
                }
                // As the workspace has it once the press is let go: one it didn't move comes back, saying so, or why
                // it was lost.
                let now = settled_card(&this.0.workspace, &command, &task_id).await;
                let task = now.as_ref().and_then(|card| card.task());
                if let (Some(to), Some(task)) = (to, task) {
                    let phase = task
                        .get("phase")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    if phase != to.phase().as_str() {
                        let pull_open = task
                            .get("change")
                            .and_then(|change| change.get("state"))
                            .and_then(Value::as_str)
                            == Some("open");
                        return Err(lost.unwrap_or_else(|| {
                            Failed::of(ApiError::new("Unchanged", unmoved_why(phase, pull_open)))
                        }));
                    }
                }
                // One that moves nothing says nothing of whether it ran: as lost.
                match (to, lost) {
                    (None, Some(lost)) => Err(lost),
                    _ => Ok(()),
                }
            }
            .await;
            let through = went.is_ok();
            this.0.marks.update(|marks| {
                if let Err(failure) = &went {
                    let message = failure.words();
                    marks.error = Some(message.clone());
                    marks
                        .failed
                        .insert(task_id.clone(), ActionFailure { action, message });
                }
                marks.of(mark).remove(&task_id);
            });
            through
        }
        .boxed_local()
    }

    /// A command of the workspace's, as a press sends it (`Workspace::press`): shown first, sent after.
    fn command<C>(&self, payload: impl FnOnce(String) -> C::Payload + 'static) -> Act
    where
        C: althar_contract::Call + 'static,
    {
        let workspace = self.0.workspace.clone();
        Box::new(move |edits| {
            let press = Press::<C>::new(|command_id| payload(command_id.to_owned()), |_| edits);
            (press.command_id().to_owned(), workspace.press(press))
        })
    }

    /// Done, Keep for later or Abandon: the card moved from the press, until what it caused arrives.
    fn settle(&self, task_id: &str, to: Moved, act: Act) -> BoxedLocal<bool> {
        self.busy(Mark::Settling, task_id, act, Action::Other, Some(to))
    }

    /// One whose card stays busy from the press, counted as one press where it was in Needs you.
    fn counted(
        &self,
        task_id: &str,
        action: OnePressAction,
        went: BoxedLocal<bool>,
    ) -> BoxedLocal<bool> {
        let (this, from) = (self.clone(), self.in_needs(task_id));
        let press = WorkActions::one_press(task_id, action);
        async move { this.pressed(from, went.await, press) }.boxed_local()
    }

    /// Resolve now: a task's conflict asked of its lead, whatever kept it from being asked; whether it went through.
    pub fn resolve_now(&self, task_id: &str) -> BoxedLocal<bool> {
        let id = task_id.to_owned();
        let act = self.command::<calls::ResolveConflictsNow>(move |command_id| {
            ResolveConflictsNowPayload {
                command_id,
                task_id: id,
                extra: Default::default(),
            }
        });
        let went = self.busy(Mark::Resolving, task_id, act, Action::Other, None);
        self.counted(task_id, OnePressAction::Resolve, went)
    }

    /// Settles a finished task that isn't a change as Done; whether it went through.
    pub fn mark_done(&self, task_id: &str) -> BoxedLocal<bool> {
        let id = task_id.to_owned();
        let act = self.command::<calls::MarkTaskDone>(move |command_id| MarkTaskDonePayload {
            command_id,
            task_id: id,
            extra: Default::default(),
        });
        let went = self.settle(task_id, Moved::Settled { abandoned: false }, act);
        self.counted(task_id, OnePressAction::Done, went)
    }

    /// Abandons a task, asked first by the caller: a plan up next that hasn't begun, from its row's menu; whether it
    /// went through. It moves at once; not a card of Needs you, so not a press kept as one.
    pub fn abandon(&self, task_id: &str) -> BoxedLocal<bool> {
        let id = task_id.to_owned();
        let act = self.command::<calls::AbandonTask>(move |command_id| AbandonTaskPayload {
            command_id,
            task_id: id,
            extra: Default::default(),
        });
        self.settle(task_id, Moved::Settled { abandoned: true }, act)
    }

    /// Takes a finished task that isn't a change out of Needs you, kept for later; whether it went through.
    pub fn keep(&self, task_id: &str) -> BoxedLocal<bool> {
        let id = task_id.to_owned();
        let act =
            self.command::<calls::KeepTaskForLater>(move |command_id| KeepTaskForLaterPayload {
                command_id,
                task_id: id,
                extra: Default::default(),
            });
        let went = self.settle(task_id, Moved::Kept, act);
        self.counted(task_id, OnePressAction::Keep, went)
    }

    /// Merges a ready task's repositories without a pull request into their default branches here, up to the heads the
    /// dock showed; whether it went through. Long work at git, its card busy from the press.
    pub fn merge_here(&self, task: &BoardTask) -> BoxedLocal<bool> {
        let (id, heads) = (task.task_id.clone(), heads_of(&task.here));
        let act = self.command::<calls::MergeHere>(move |command_id| MergeHerePayload {
            command_id,
            task_id: id,
            heads: heads
                .into_iter()
                .map(|head| MergeHerePayloadHead {
                    head: head.head,
                    repository: head.repository,
                    extra: Default::default(),
                })
                .collect(),
            extra: Default::default(),
        });
        self.busy(Mark::MergingHere, &task.task_id, act, Action::Other, None)
    }

    /// Pushes a task's branch to its pull request, up to the commit the person saw; whether it went through.
    pub fn push(&self, task_id: &str, head: &str, url: Option<&str>) -> BoxedLocal<bool> {
        let (id, head, url) = (task_id.to_owned(), head.to_owned(), url.map(str::to_owned));
        let act = self.command::<calls::Push>(move |command_id| PushPayload {
            command_id,
            task_id: id,
            head,
            url,
            extra: Default::default(),
        });
        let went = self.busy(Mark::Pushing, task_id, act, Action::Push, None);
        self.counted(task_id, OnePressAction::Push, went)
    }

    /// Ships what waits on a task's branch for Ship; whether Althar took it. Ship is the push the person's tweaks wait
    /// for: kept as one, as Push is.
    pub fn ship(&self, task_id: &str) -> BoxedLocal<bool> {
        let id = task_id.to_owned();
        let act = self.command::<calls::Ship>(move |command_id| ShipPayload {
            command_id,
            task_id: id,
            change: None,
            route: None,
            extra: Default::default(),
        });
        let went = self.busy(Mark::Shipping, task_id, act, Action::Ship, None);
        self.counted(task_id, OnePressAction::Push, went)
    }

    /// Fix it, on what a review after a merge found: the lead takes the findings, and its fix ships after the merged
    /// pull request.
    pub fn fix_after_merge(&self, task_id: &str) -> BoxedLocal<bool> {
        let id = task_id.to_owned();
        let act = self.command::<calls::FixAfterMerge>(move |command_id| FixAfterMergePayload {
            command_id,
            task_id: id,
            url: None,
            extra: Default::default(),
        });
        let went = self.busy(Mark::AnsweringAfterMerge, task_id, act, Action::Other, None);
        self.counted(task_id, OnePressAction::Resolve, went)
    }

    /// Leave it, on what a review after a merge found: the findings close.
    pub fn leave_after_merge(&self, task_id: &str) -> BoxedLocal<bool> {
        let id = task_id.to_owned();
        let act =
            self.command::<calls::LeaveAfterMerge>(move |command_id| LeaveAfterMergePayload {
                command_id,
                task_id: id,
                url: None,
                extra: Default::default(),
            });
        let went = self.busy(Mark::AnsweringAfterMerge, task_id, act, Action::Other, None);
        self.counted(task_id, OnePressAction::Done, went)
    }

    /// Merges a ready task's pull request at the head the person saw; whether it went through. The window's record of
    /// the merge shows it Merging from the press, wherever it was pressed (`data::merges`); its card says why it didn't
    /// merge, as the window keeps it.
    pub fn merge(
        &self,
        task_id: &str,
        head: &str,
        url: Option<&str>,
        bypass_queue: bool,
    ) -> BoxedLocal<bool> {
        self.0.marks.update(|marks| {
            marks.error = None;
            marks.failed.remove(task_id);
        });
        let from = self.in_needs(task_id);
        let went = self.0.merges.merging_of(
            self.0.workspace.calls(),
            Merge {
                task_id: task_id.to_owned(),
                head: head.to_owned(),
                url: url.map(str::to_owned),
                bypass_queue,
                how: None,
            },
        );
        let (this, press) = (
            self.clone(),
            WorkActions::one_press(task_id, OnePressAction::Merge),
        );
        async move {
            match went.await {
                Ok(()) => this.pressed(from, true, press),
                Err(why) => {
                    this.0.marks.update(|marks| marks.error = Some(why));
                    false
                }
            }
        }
        .boxed_local()
    }

    /// Sends a ready task back to its lead with a note, starting the lead again if it stopped; whether it went through.
    /// `one_press` where the note is the card's own, as Carry on's.
    pub fn send_back(&self, task: &BoardTask, note: &str, one_press: bool) -> BoxedLocal<bool> {
        let (this, task_id, thread_id, note) = (
            self.clone(),
            task.task_id.clone(),
            task.thread_id.clone(),
            note.to_owned(),
        );
        let from = self.in_needs(&task.task_id);
        let act: Act = {
            let (this, task_id) = (this.clone(), task_id.clone());
            Box::new(move |edits| {
                let command_id = command_id();
                let workspace = this.0.workspace.clone();
                let sending = command_id.clone();
                let send = async move {
                    let command_id = sending;
                    let calls = this.0.workspace.calls();
                    let send = |thread_id: String, body: String| {
                        calls.call::<calls::Send>(SendPayload {
                            body,
                            command_id: command_id.clone(),
                            disposition: Disposition::AfterCurrent,
                            thread_id,
                            canvas_comments: None,
                            comments: None,
                            dictated: None,
                            files: None,
                            images: None,
                            extra: Default::default(),
                        })
                    };
                    let head = calls
                        .call::<calls::GetThread>(GetThreadPayload {
                            thread_id: thread_id.clone(),
                            limit: Some(0),
                            ..Default::default()
                        })
                        .await?;
                    let restarting = head.session.as_ref().is_none_or(|session| !session.held);
                    // The lead as the thread has it now, not as the card was read: it may have changed since.
                    let lead = head.task.lead.as_ref().map(|lead| lead.agent_id.clone());
                    // A draft whose plan never came has no lead to carry on, and nothing to start: the coordinator is
                    // asked to plan it.
                    if head.task.state.as_str() == "draft"
                        && head.task.plan_id.is_none()
                        && lead.is_none()
                    {
                        let coordinator = calls
                            .call::<calls::GetCoordinator>(GetCoordinatorPayload {
                                project_id: head.project.id.clone(),
                                limit: Some(0),
                                ..Default::default()
                            })
                            .await?;
                        send(
                            coordinator.thread_id.clone(),
                            plan_it(&head.task.title, &head.task.slug),
                        )
                        .await?;
                        return Ok(());
                    }
                    // A thread the runtime no longer holds can't take it, its recorded session may be stale or dead,
                    // so the lead starts again on the agent that led it. A held thread takes the note itself: running,
                    // after the current turn; between turns, now. With no lead to start, the person is told why.
                    if restarting && lead.is_none() {
                        return Err(Failed::of(ApiError::new(
                            "NoLead",
                            words().app.projects.work_actions.no_lead,
                        )));
                    }
                    send(thread_id.clone(), note).await?;
                    // Stopped in the middle of its step, the task carries that step on, as its own screen does: its
                    // run goes on too, so nothing reads it as stopped while its lead works, and its time runs from
                    // now.
                    if head.task.actions.contains(&TaskAction::Resume) {
                        calls
                            .call::<calls::ResumeTask>(ResumeTaskPayload {
                                task_id,
                                command_id: althar_client::command_id(),
                                agent_id: None,
                                effort: None,
                                model: None,
                                extra: Default::default(),
                            })
                            .await?;
                    } else if let Some(agent_id) = lead.filter(|_| restarting) {
                        let started = calls
                            .call::<calls::StartSession>(StartSessionPayload {
                                thread_id,
                                agent_id,
                                command_id: althar_client::command_id(),
                                effort: None,
                                model: None,
                                extra: Default::default(),
                            })
                            .await;
                        if let Err(failure) = started {
                            // Another start took over after the read: the queued note will go to that session.
                            let running = refusal_of(failure.error())
                                .is_some_and(|refusal| refusal.name == "SessionRunning");
                            if !running {
                                // The note stays queued: say so, and why the lead didn't start.
                                let why = words()
                                    .app
                                    .projects
                                    .work_actions
                                    .queued_not_started(&failure.words());
                                this.0.marks.update(|marks| marks.error = Some(why));
                            }
                        }
                    }
                    Ok(())
                }
                .boxed_local();
                let sent = workspace.synced().press(
                    StorePress {
                        command_id: command_id.clone(),
                        edits,
                    },
                    send,
                );
                (command_id, sent)
            })
        };
        let went = self.busy(Mark::Sending, &task_id, act, Action::Other, None);
        if one_press {
            let press = WorkActions::one_press(&task_id, OnePressAction::CarryOn);
            async move { this.pressed(from, went.await, press) }.boxed_local()
        } else {
            went
        }
    }

    /// Opens the pull request of a task whose work ended on its branch.
    pub fn open_change(&self, task_id: &str) -> BoxedLocal<bool> {
        let id = task_id.to_owned();
        let act = self.command::<calls::OpenChange>(move |command_id| OpenChangePayload {
            command_id,
            task_id: id,
            extra: Default::default(),
        });
        self.busy(Mark::Opening, task_id, act, Action::Other, None)
    }

    /// Answers a call; with `always`, kept in the project's rules by that scope. Whether it went through. The card
    /// shows the answer from the press; this says whether it went through.
    pub fn answer(
        &self,
        attention_id: &str,
        allow: bool,
        reason: Option<&str>,
        always: Option<AlwaysScope>,
    ) -> BoxedLocal<bool> {
        let written = reason.is_some();
        let sent = self
            .0
            .workspace
            .calls()
            .call::<calls::Answer>(AnswerPayload {
                attention_id: attention_id.to_owned(),
                decision: if allow {
                    AnswerPayloadDecision::Allow
                } else {
                    AnswerPayloadDecision::Reject
                },
                reason: reason.map(str::to_owned),
                always,
                command_id: command_id(),
                extra: Default::default(),
            });
        let press = SettledWithOnePressPayload {
            action: if allow {
                OnePressAction::Allow
            } else {
                OnePressAction::Reject
            },
            attention_id: Some(attention_id.to_owned()),
            task_id: None,
            command_id: command_id(),
            extra: Default::default(),
        };
        let this = self.clone();
        async move {
            match sent.await {
                // Answered as it stands, with nothing written: one press.
                Ok(_) => written || this.pressed(true, true, press),
                Err(failure) => {
                    this.fail(&failure);
                    false
                }
            }
        }
        .boxed_local()
    }

    pub fn answer_stuck(
        &self,
        attention_id: &str,
        answer: AnswerStuckPayloadAnswer,
    ) -> BoxedLocal<()> {
        let sent = self
            .0
            .workspace
            .calls()
            .call::<calls::AnswerStuck>(AnswerStuckPayload {
                attention_id: attention_id.to_owned(),
                answer,
                command_id: command_id(),
                extra: Default::default(),
            });
        let this = self.clone();
        async move {
            if let Err(failure) = sent.await {
                this.fail(&failure);
            }
        }
        .boxed_local()
    }

    pub fn fix_with_coordinator(&self, attention_id: &str) -> BoxedLocal<bool> {
        let sent =
            self.0
                .workspace
                .calls()
                .call::<calls::FixWithCoordinator>(FixWithCoordinatorPayload {
                    attention_id: attention_id.to_owned(),
                    command_id: command_id(),
                    extra: Default::default(),
                });
        let this = self.clone();
        async move {
            match sent.await {
                Ok(_) => true,
                Err(failure) => {
                    this.fail(&failure);
                    false
                }
            }
        }
        .boxed_local()
    }
}
