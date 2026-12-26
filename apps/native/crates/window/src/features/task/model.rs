//! A task's view model (the renderer's `features/task/useTask.ts`): its conversation, as every thread with a composer has
//! it (`shared::conversation`), and what is the task's own: answering its calls, and steering its course, start its plan
//! now, stop it, resume it, abandon it, reopen it, ship it.
//!
//! Its items are the store's, read as the contract's; its head is the conversation's. What a press shows of the task is
//! held over the head as read until a head read after its answer is in (`shows`), so a read from before never takes it
//! back. What its lead is saying and what its commands print are heard while it shows, and held apart.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use althar_client::reads::{Watch, keys};
use althar_client::{Failed, Workspace, command_id, refusal_of};
use althar_contract::{
    AgentModels, AgentStatus, AlwaysScope, AttachPullRequestPayload, Attachment, BoardTask, Call,
    ErrorCode, FileIssueDraftPayload, GetThreadPayload, ProjectWorker, SessionSummary, ShipRoute,
    ShipStop, ShipUnderWay, Status, TaskAction, TaskIssue, TaskPhase, ThreadGoalSetBy, ThreadItem,
    ThreadSnapshot, ThreadSnapshotTask, ThreadSnapshotTaskMovingSeen, ThreadSnapshotTaskPlacing,
    WorksIn, calls,
};
use althar_store::screens::Thread;
use althar_words::words;
use futures_lite::future::{BoxedLocal, FutureExt};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::changes::Changes;
use super::goal::{GoalChange, next_goal};
use super::issues::waiting_issues;
use super::outputs::{Outputs, to_ship};
use super::small_change::SmallChanges;
use super::turn_undo::TurnUndo;
use crate::data::boards::task_of;
use crate::data::models::{Models, Watching};
use crate::features::team::ChangeTeam;
use crate::model::{Scope, State};
use crate::shared::calls::unmoved_why;
use crate::shared::composer::attachments::{Attachments, Outgoing, Said};
use crate::shared::composer::comments::GatheredComment;
use crate::shared::composer::drafts::draft_key;
use crate::shared::computers::project_workers::ProjectWorkers;
pub use crate::shared::conversation::Composing;
use crate::shared::conversation::composer::{Composer, Queued as QueuedMessage};
use crate::shared::conversation::lead::{Choose, Lead};
use crate::shared::conversation::model::command;
use crate::shared::conversation::picks::Picks;
use crate::shared::conversation::{Conversation, ConversationOf, LiveThread, session_of, start_of};
use crate::shared::items::model::{Accepting, reading_locally_of, reading_now};
use crate::shared::models::agents::can_pick;
use crate::shared::models::model_names::ModelNames;
use crate::shared::models::{Choice, upcoming_on};
use crate::shared::thread::blocks::ThreadSource;
use crate::shared::thread::cards::Cards;
use crate::shared::thread::lines::fold_lines::fold_lines;
use crate::shared::thread::rounds::{Round, RoundAtWork, RoundBlock, rounds_at_work};
use crate::shared::thread::turn_time::turns_by_id;
use crate::shared::thread::writing::{Heard, Streams};
use crate::shared::unsent::Unsent;
use crate::shared::words::{ago, clock};

/// Where a task runs that isn't on one of the workspace's workers.
pub const WORKSPACE: &str = "workspace";

/// The task's own presses that show as busy, each by its key.
pub mod presses {
    pub const UNDO: &str = "undo";
    pub const ABANDON: &str = "abandon";
    pub const ATTACH: &str = "attach";
    pub const FILE_ISSUES: &str = "file-issues";
    pub const COMMENTS: &str = "send-comments";
    /// Any other: what it changes is read again, and nothing shows it as working.
    pub const ACT: &str = "act";
}

/// The presses on its outputs, by key (`outputs/actions.ts`).
pub mod doing {
    pub const SHIP: &str = "ship";
    pub const ACCEPT: &str = "accept";
    pub const OPEN_CHANGE: &str = "open-change";
    pub const MERGE_HERE: &str = "merge-here";
    pub const PUSH_HERE: &str = "push-here";
    pub const PUSH_BRANCH: &str = "push-branch";
    pub const FIX_AFTER_MERGE: &str = "fix-after-merge";
    pub const LEAVE_AFTER_MERGE: &str = "leave-after-merge";
    pub const MARK_DONE: &str = "mark-done";
    pub const KEEP: &str = "keep";
    pub const PUSH_FROM_WORKER: &str = "push-from-worker";
    pub const MARK_ALL_READY: &str = "mark-all-ready";

    /// Each of a task's pull requests is pushed, marked ready and brought up to on its own: a press on one leaves the
    /// others' as they are.
    pub fn push(url: &str) -> String {
        format!("push:{url}")
    }

    pub fn mark_ready(url: &str) -> String {
        format!("mark-ready:{url}")
    }

    pub fn bring_in(url: &str) -> String {
        format!("bring-in:{url}")
    }

    /// The pull request a push under way is of, by its key.
    pub fn pushed(which: &str) -> Option<&str> {
        which.strip_prefix("push:")
    }
}

type Change = Rc<dyn Fn(&mut ThreadSnapshotTask)>;

/// What a press changes, by name: an issue's part of the task by the issue too.
type Setting = Cow<'static, str>;

/// What a press shows of the task before the runtime says so, and the setting it changes: once a press is confirmed, an
/// earlier one of the same setting still waiting for its answer shows no more, as the later is what the person wants.
#[derive(Clone)]
struct Showing {
    id: u64,
    setting: Option<Setting>,
    show: Change,
}

/// A head as read, the presses shown of it, and the head with them.
type Showed = (Rc<ThreadSnapshot>, Vec<u64>, Rc<ThreadSnapshot>);

/// What git said of a push that failed, or of its own failure (the renderer's `ErrorMore`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GitSaid {
    pub why: Option<String>,
    /// All it said, line by line.
    pub detail: Option<String>,
}

impl GitSaid {
    /// Trying again may be all it takes: its host couldn't be reached, or didn't answer.
    pub fn may_go_again(&self) -> bool {
        matches!(self.why.as_deref(), Some("unreachable" | "unanswered"))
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
    models: Models,
    /// While it shows, it hears the models, read again as it comes up.
    watching: RefCell<Option<Watching>>,
    live: LiveThread,
    cards: Cards,
    small: SmallChanges,
    turn_undo: TurnUndo,
    outputs: Outputs,
    changes: Changes,
    /// The workers of its project, once its head says which.
    workers: RefCell<Option<ProjectWorkers>>,
    shows: State<Vec<Showing>>,
    /// The head as they last showed it, and of what: the same while neither moves, as what is drawn from it is.
    showing: RefCell<Option<Showed>>,
    pressed: Cell<u64>,
    ship_pressed: State<Option<ShipUnderWay>>,
    /// What the person changed the goal to, where that didn't hold: there again to save.
    goal_unsent: State<Option<String>>,
    /// The title the person gave it, where that didn't hold.
    title_unsent: Unsent,
    shown: Cell<bool>,
    seen: Cell<bool>,
    /// It was ready as it was last read.
    ready: Cell<bool>,
    /// Its host was asked for news since it opened.
    refreshed: Cell<bool>,
}

impl TaskModel {
    pub fn new(
        workspace: Rc<Workspace>,
        thread_id: &str,
        composing: &Composing,
        scope: &Scope,
    ) -> TaskModel {
        let draft = draft_key::task(thread_id);
        TaskModel::writing_in(draft, workspace, thread_id, composing, scope)
    }

    /// One whose composer's draft is kept by `draft`: an artifact's own chat's is the artifact's, from before it started.
    pub fn writing_in(
        draft: String,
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
        let images = Attachments::new(&draft, &composing.drafts, composing.previews.clone(), scope)
            .on(&workspace);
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
        let models = Models::of(&workspace);
        TaskModel {
            small: SmallChanges::new(workspace.clone(), scope),
            workers: RefCell::default(),
            changes: Changes::new(workspace.clone(), composing.comments.clone(), &draft, scope),
            turn_undo: TurnUndo::new(
                workspace.clone(),
                thread_id,
                images.clone(),
                &composing.drafts,
                &draft,
                scope,
            ),
            cards: Cards::new(workspace.clone(), &conversation, scope),
            outputs: Outputs::new(workspace.clone(), thread_id, conversation.clone(), scope),
            conversation,
            lead,
            composer,
            images,
            composing: composing.clone(),
            draft,
            status,
            models,
            watching: RefCell::default(),
            live: LiveThread::new(workspace.clone(), thread_id, scope),
            shows: State::new(Vec::new(), scope),
            showing: RefCell::default(),
            pressed: Cell::new(0),
            ship_pressed: State::new(None, scope),
            goal_unsent: State::new(None, scope),
            title_unsent: Unsent::new(scope),
            shown: Cell::new(false),
            seen: Cell::new(false),
            ready: Cell::new(false),
            refreshed: Cell::new(false),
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
        self.live.set_shown(shown);
        if let Some(workers) = &*self.workers.borrow() {
            workers.set_shown(shown);
        }
        *self.watching.borrow_mut() = shown.then(|| {
            let scope = self.scope.clone();
            self.models.watch(move || scope.changed())
        });
        if !shown {
            self.seen.set(false);
            self.refreshed.set(false);
        }
    }

    /// Reads the thread's items as the store has them now: whether they moved. What streams is caught up with them, and a
    /// command that began to run is read for what it printed before it was listened to.
    pub fn read(&self, thread: &Arc<Thread>) -> bool {
        let head = self.conversation.head();
        let running = head
            .as_ref()
            .and_then(|head| head.session.as_ref())
            .is_some_and(|session| session.turn_running);
        let version = head.as_ref().and_then(|head| head.conversation_version);
        let moved = self
            .live
            .read_with(&self.conversation, thread, running, version);
        if self.shown.get()
            && let Some(head) = &head
        {
            let ready = head.task.phase == Some(TaskPhase::Ready);
            let opens = !self.seen.replace(true);
            let task = json!({ "taskId": head.task.id });
            // Its screen open, the task is seen: when, kept. And as it becomes ready in front of the person.
            if opens || (ready && !self.ready.get()) {
                self.tells(self.conversation.call::<calls::SeeTask>(task.clone()));
            }
            self.ready.set(ready);
            // One with a pull request asks its host for news as it opens, rather than at the next turn of listening.
            let changed = !head.task.changes.is_empty();
            if changed && !self.refreshed.replace(true) {
                self.tells(self.conversation.call::<calls::RefreshTask>(task));
            }
        }
        moved
    }

    /// Tells the workspace something nobody waits on, whatever it answers.
    fn tells(&self, call: impl Future<Output = Result<(), Failed>> + 'static) {
        self.scope.detach(async move {
            let _ = call.await;
        });
    }

    /// What went wrong, as its screen says it: not that it isn't in the workspace, which its card says already.
    pub fn error(&self) -> Option<String> {
        let said = self.conversation.failed().is_some_and(|failed| {
            refusal_of(failed.error()).is_some_and(|refused| refused.is("NotInWorkspace", &[]))
        });
        self.conversation.error().filter(|_| !said)
    }

    /// What git said of what went wrong, where it was a push refused or git's own failure.
    pub fn git_said(&self) -> Option<GitSaid> {
        let failed = self.conversation.failed()?;
        let refused = refusal_of(failed.error())?;
        (refused.is("PushRefused", &[]) || refused.is("GitFailed", &[])).then(|| GitSaid {
            why: refused.why,
            detail: failed.error().detail.clone(),
        })
    }

    /// Whether what went wrong is a code host or tracker that no longer takes Althar's sign-in: signing in to it again puts
    /// it right.
    pub fn host_signed_out(&self) -> bool {
        self.conversation.failed().is_some_and(|failed| {
            refusal_of(failed.error())
                .is_some_and(|refused| refused.is("ConnectorFailed", &["unauthorized"]))
        })
    }

    /// The cards its agent leaves for the person to press.
    pub fn cards(&self) -> &Cards {
        &self.cards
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
                self.showing.take();
                return Some(head.clone());
            }
            let ids: Vec<u64> = shows.iter().map(|one| one.id).collect();
            let mut showing = self.showing.borrow_mut();
            if let Some((of, by, shown)) = showing.as_ref()
                && Rc::ptr_eq(of, &head)
                && *by == ids
            {
                return Some(shown.clone());
            }
            let mut shown = (*head).clone();
            for one in shows {
                (one.show)(&mut shown.task);
            }
            let shown = Rc::new(shown);
            *showing = Some((head.clone(), ids, shown.clone()));
            Some(shown)
        })
    }

    /// Its items, oldest first, with the head's own among them, those the person took back marked so.
    pub fn items(&self) -> Rc<Vec<ThreadItem>> {
        let head = self.conversation.head();
        self.live.shown(
            &self.conversation,
            head.as_ref().map(|head| head.items.as_slice()),
            &mut self.composing.sendings.borrow_mut(),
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

    /// The task as its project's board has it, where the store holds that.
    pub fn on_board(&self, task_id: &str) -> Option<BoardTask> {
        let synced = self.workspace.synced();
        let cards = synced
            .store()
            .screens()
            .cards_by_id(&[task_id.to_owned()])
            .read(&synced.snapshot());
        cards.first()?.as_ref().and_then(task_of)
    }

    /// Its project's workers, read while it shows.
    pub fn workers(&self, project_id: &str) -> ProjectWorkers {
        let mut kept = self.workers.borrow_mut();
        let known = kept.take().filter(|kept| kept.project_id() == project_id);
        let workers = known.unwrap_or_else(|| {
            ProjectWorkers::new(self.workspace.clone(), project_id, &self.scope)
        });
        workers.set_shown(self.shown.get());
        kept.insert(workers).clone()
    }

    /// The worker its lead runs on, for what it may run there. Assigned one, it runs there whether or not it is listed now:
    /// one not listed yet, or gone, has said nothing, so only the lead's own agent is offered, never this workspace's models.
    pub fn on_worker(&self, head: &ThreadSnapshot) -> Option<ProjectWorker> {
        let id = head.task.worker_id.as_ref()?;
        let listed = self.workers(&head.project.id).list();
        let known = listed
            .iter()
            .flat_map(|workers| workers.iter())
            .find(|one| one.worker_id == *id);
        let lead = || {
            let session = head.session.as_ref().map(|session| &session.agent_id);
            session.or(head.task.lead.as_ref().map(|lead| &lead.agent_id))
        };
        Some(known.cloned().unwrap_or_else(|| ProjectWorker {
            worker_id: id.clone(),
            providers: lead().cloned().into_iter().collect(),
            ..ProjectWorker::default()
        }))
    }

    /// What it changed, over the window.
    pub fn changes(&self) -> &Changes {
        &self.changes
    }

    /// The comments gathered on its lines go to the lead in one message of their own, the composer left as it is; given
    /// back where Althar doesn't take them.
    pub fn send_comments(&self) {
        let batch = self.composing.comments.take_comments(&self.draft, true);
        let comments: Vec<_> = batch
            .taken
            .iter()
            .filter_map(GatheredComment::to_line_comment)
            .collect();
        let Some(head) = self.head().filter(|_| !comments.is_empty()) else {
            return;
        };
        let held = head.session.as_ref().is_some_and(|session| session.held);
        let start = (!held).then(|| self.chosen(&head, &self.items())).flatten();
        let outgoing = Outgoing {
            comments,
            ..Outgoing::default()
        };
        let sending = self.send("", false, start, outgoing);
        let (changes, going) = (self.changes.clone(), self.conversation.clone());
        going.go(going.act(presses::COMMENTS, async move {
            let accepted = sending.await;
            batch.finish(accepted);
            if accepted {
                changes.reread();
            }
            Ok(())
        }));
    }

    /// Taking its thread back to before a message.
    pub fn turn_undo(&self) -> &TurnUndo {
        &self.turn_undo
    }

    /// What the person pressed on its small changes' cards.
    pub fn small_changes(&self) -> &SmallChanges {
        &self.small
    }

    /// Its team, to change: none where it can't be, or the board isn't read.
    pub fn change_team(&self, task_id: &str, lead_only: bool) -> Option<ChangeTeam> {
        ChangeTeam::open(
            &self.workspace,
            &self.on_board(task_id)?,
            lead_only,
            &self.scope,
        )
    }

    pub fn models(&self) -> Option<Rc<Vec<AgentModels>>> {
        self.models.known()
    }

    /// The agents the person turned off as a whole: none of them is ever asked to be signed in to.
    pub fn agents_off(&self) -> std::collections::BTreeSet<String> {
        self.models.agents_off()
    }

    /// The naming of models and efforts, as they are known now.
    pub fn names(&self) -> Rc<ModelNames> {
        ModelNames::read(self.models.known(), self.status.data())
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
                r#move: queued.r#move,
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
    /// lines as one; and what of them streams, by which a word that comes in next is put in its round ([`Self::hears`]).
    pub fn rounds(
        &self,
        head: &ThreadSnapshot,
        items: &[ThreadItem],
        now: jiff::Timestamp,
    ) -> (Vec<RoundBlock>, Streams<RoundAtWork>) {
        let task = &head.task;
        let session = session_of(head.session.as_ref());
        let accepting = Self::accepting(head);
        let pending = self.conversation.pending();
        let kept = task.queued.is_some() || task.waits.is_some();
        let words_heard = self.live.streaming(items);
        let so_far = self.live.printed(items);
        let turns = turns_by_id(head.turns.as_deref());
        let sendings = self.composing.sendings.borrow();
        let unsent = items.iter().any(|item| match item {
            ThreadItem::UserMessageItem(message) => message
                .input
                .as_ref()
                .is_some_and(|input| input.unsent == Some(true)),
            _ => false,
        });
        // Its step waits on the person with no agent on it, as one whose agent stopped twice does: nobody reads what was
        // asked.
        let alone = session.is_none()
            && matches!(task.phase, Some(TaskPhase::Waiting | TaskPhase::Stopped));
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
            reading: (pending || !(alone || unsent))
                && reading_now(session, pending, kept, accepting),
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
        let (rounds, at_work) = rounds_at_work(
            &source,
            &words_heard,
            &|iso| ago(iso, now),
            &now.to_string(),
        );
        thread.extend(rounds);
        // Held for the connection, its last line says what it waits for; what stops it on this computer is its card's.
        let waiting = task
            .reconnects
            .as_ref()
            .filter(|held| held.local.is_none())
            .map(|held| {
                crate::shared::models::agents::reconnects_words(held, |iso| clock(iso, now))
            });
        let thread = fold_lines(thread, items, waiting.as_deref());
        let streams = Streams {
            words: words_heard,
            printed: so_far,
            at_work,
        };
        (thread, streams)
    }

    /// What streamed since its rounds were made, all else they are made of as it was (`writing`).
    pub fn hears(
        &self,
        streams: &mut Streams<RoundAtWork>,
        items: &[ThreadItem],
        now: jiff::Timestamp,
    ) -> Heard<Round> {
        let (words, printed) = (self.live.streaming(items), self.live.printed(items));
        streams.hears(words, &printed, &now.to_string())
    }

    /// The thread has earlier items the store doesn't hold.
    pub fn earlier(&self) -> bool {
        self.live.earlier()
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
        which: impl Into<Cow<'static, str>>,
        show: Option<(Option<Setting>, Change)>,
        send: impl Future<Output = Result<(), Failed>> + 'static,
    ) -> BoxedLocal<bool> {
        let id = self.next_press();
        let setting = show.as_ref().and_then(|(setting, _)| setting.clone());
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
        show: Option<(Option<Setting>, Change)>,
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
    ) -> Option<(Option<Setting>, Change)> {
        Some((
            Some("goal".into()),
            Rc::new(move |task: &mut ThreadSnapshotTask| {
                task.goal = next_goal(task.goal.as_ref(), &change, by.clone());
            }),
        ))
    }

    /// Says something to the lead for the person, apart from the composer, where they may be writing. With no lead working,
    /// it starts the one picked.
    pub fn ask_lead(&self, words: &str) {
        let Some(head) = self.head() else {
            return;
        };
        let held = head.session.as_ref().is_some_and(|session| session.held);
        let start = (!held).then(|| self.chosen(&head, &self.items())).flatten();
        let sending = self.send(words, false, start, Default::default());
        self.scope().detach(async move {
            sending.await;
        });
    }

    /// The same, from beside the conversation, as its outputs are: what is asked is the lead's on it, so one picked to take
    /// over waits for the person's own words no more.
    pub fn say_to_lead(&self, words: &str) {
        self.lead.keep();
        self.ask_lead(words);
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
        self.live.last_sequence()
    }

    pub fn set_goal(
        &self,
        change: GoalChange,
        start: Option<&Choice>,
        restore: impl FnOnce() + 'static,
    ) {
        // A goal set, changed or cleared since is what it is now.
        if !matches!(change, GoalChange::Pause | GoalChange::Resume) {
            self.goal_unsent.set(None);
        }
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
            Self::goal_shown(change, Some(self.workspace.calls().goal_set_by())),
            call,
        );
        self.scope.detach(async move {
            if !press.await {
                restore();
            }
        });
    }

    /// Changes its goal's words where they are; where that didn't hold, they are there again to save.
    pub fn edit_goal(&self, objective: &str) {
        let (unsent, said) = (self.goal_unsent.clone(), objective.to_owned());
        self.set_goal(GoalChange::Edit(objective.to_owned()), None, move || {
            unsent.set(Some(said))
        });
    }

    /// What the person changed the goal to, where that didn't hold.
    pub fn goal_unsent(&self) -> Option<String> {
        self.goal_unsent.get().clone()
    }

    /// Lets go of it: the goal stays as it was.
    pub fn put_goal_back(&self) {
        self.goal_unsent.set(None);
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
        self.go(self.skips_review());
    }

    /// Goes on without its review: whether it went through.
    pub fn skips_review(&self) -> BoxedLocal<bool> {
        self.on_task::<calls::SkipReview>(presses::ACT, None, json!({}))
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
        let sending = self.title_unsent.say("title", title);
        let renaming = self.on_task::<calls::RenameTask>(
            presses::ACT,
            Some((
                Some("title".into()),
                Rc::new(move |task: &mut ThreadSnapshotTask| task.title = shown.clone()),
            )),
            json!({ "title": title }),
        );
        self.go(async move {
            let went = renaming.await;
            sending.went(went);
            went
        }
        .boxed_local());
    }

    /// The title that didn't go through, to rename it from.
    pub fn title_unsent(&self) -> Option<String> {
        self.title_unsent.of("title")
    }

    /// Whether its lead resolves conflicts on its own, otherwise than its project says; none goes back to the project.
    pub fn set_resolve_conflicts(&self, on: Option<bool>) {
        self.go(self.on_task::<calls::SetTaskResolveConflicts>(
            presses::ACT,
            Some((
                Some("resolveConflicts".into()),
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
                Some("allowEverything".into()),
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
                Some("shelf".into()),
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

    /// Stops waiting for a task, by its id: gone from what it waits for from the press, and back where it didn't go.
    pub fn stop_waiting(&self, on: &str) {
        let Some(task) = self.conversation.head().map(|head| head.task.id.clone()) else {
            return;
        };
        let call = self
            .conversation
            .call::<calls::StopWaiting>(json!({ "taskId": task, "on": on }));
        let on = on.to_owned();
        let show: Change = Rc::new(move |task| {
            if let Some(waits) = &mut task.waits_for {
                waits.retain(|one| one.task_id != on);
            }
        });
        self.go(self.press(presses::ACT, Some((None, show)), call));
    }

    /// Reopens a task it waits for that was abandoned, by its id.
    pub fn reopen_blocker(&self, task_id: &str) {
        let call = self
            .conversation
            .call::<calls::ReopenTask>(json!({ "taskId": task_id }));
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
        self.go(self.runs_project(runnable_id));
    }

    /// The same, saying whether it went: false where the runtime refused it, which the task's line says.
    pub fn runs_project(&self, runnable_id: Option<&str>) -> BoxedLocal<bool> {
        let Some(head) = self.conversation.head() else {
            return Box::pin(async { false });
        };
        let mut payload = json!({
            "projectId": head.project.id, "taskId": head.task.id, "threadId": self.thread_id,
        });
        if let Some(id) = runnable_id {
            payload["runnableId"] = json!(id);
        }
        let call = self.conversation.call::<calls::RunProject>(payload);
        self.press(presses::ACT, None, call)
    }

    pub fn join_changes(&self, change: &str) {
        self.told::<calls::JoinChanges>(json!({ "change": change }));
    }

    pub fn drop_change(&self, change: &str) {
        self.told::<calls::DropChange>(json!({ "change": change }));
    }

    /// Trusts a bot in the task's project: why it didn't go, if it didn't.
    pub fn trust_bot(&self, login: &str) -> BoxedLocal<Option<String>> {
        let Some(head) = self.conversation.head() else {
            return async { None }.boxed_local();
        };
        let call = (self.conversation)
            .call::<calls::TrustBot>(json!({ "taskId": head.task.id, "login": login }));
        async move { call.await.err().map(|failed| failed.words()) }.boxed_local()
    }

    pub fn stop_listening(&self, url: &str) {
        self.told::<calls::StopListening>(json!({ "url": url }));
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

    /// The person's answer to what Althar asked before a Local task takes their checkout: whether it went
    /// through.
    pub fn answer_checkout(&self, attention_id: &str, answer: &str) -> BoxedLocal<bool> {
        let call = self.conversation.call::<calls::AnswerCheckout>(
            json!({ "attentionId": attention_id, "answer": answer }),
        );
        self.press(presses::ACT, None, call)
    }

    /// Hands its step held for a usage limit to another agent, rather than waiting for the reset: whether
    /// it went through.
    pub fn hand_over_held(
        &self,
        agent_id: &str,
        account_id: Option<&str>,
        model: Option<&str>,
    ) -> BoxedLocal<bool> {
        let mut to = json!({ "agentId": agent_id });
        if let Some(account) = account_id {
            to["accountId"] = json!(account);
        }
        if let Some(model) = model {
            to["model"] = json!(model);
        }
        self.on_task::<calls::HandOverHeld>(presses::ACT, None, to)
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
                Some("phase".into()),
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
    /// those still open, by address, or none where it wasn't abandoned.
    pub fn abandon(&self, close: Vec<ToClose>) -> BoxedLocal<Option<Vec<String>>> {
        let Some(head) = self.conversation.head() else {
            return async { None }.boxed_local();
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
        let abandoned: Rc<RefCell<Option<Vec<String>>>> = Rc::default();
        let done = abandoned.clone();
        let press = self.press(presses::ABANDON, None, async move {
            call.await?;
            *done.borrow_mut() = Some(Vec::new());
            let text = &words().app.task.use_task;
            let (mut said, mut left) = (Vec::new(), Vec::new());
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
                    Err(failed) => {
                        said.push(text.still_open(&one.name, &failed.words()));
                        left.push(one.url);
                    }
                }
            }
            if said.is_empty() {
                Ok(())
            } else {
                *done.borrow_mut() = Some(left);
                Err(Failed::said(&said.join(" ")))
            }
        });
        async move {
            press.await;
            abandoned.borrow_mut().take()
        }
        .boxed_local()
    }

    /// Attaches it to an open pull request it didn't open, by its link or number: what came of it, or none where it was
    /// refused. One whose branch isn't based on that one's head asks first whether to start it there.
    pub fn attach(&self, pull_request: &str, start: bool) -> BoxedLocal<Option<Attachment>> {
        let Some(head) = self.conversation.head() else {
            return async { None }.boxed_local();
        };
        let call =
            self.workspace
                .calls()
                .call::<calls::AttachPullRequest>(AttachPullRequestPayload {
                    task_id: head.task.id.clone(),
                    pull_request: pull_request.to_owned(),
                    start: Some(start),
                    command_id: command_id(),
                    extra: Default::default(),
                });
        let done: Rc<RefCell<Option<Attachment>>> = Rc::default();
        let hears = done.clone();
        let press = self.press(presses::ATTACH, None, async move {
            *hears.borrow_mut() = Some(call.await?);
            Ok(())
        });
        async move {
            press.await;
            done.borrow_mut().take()
        }
        .boxed_local()
    }

    /// The presses on what it made.
    pub fn outputs(&self) -> &Outputs {
        &self.outputs
    }

    /// Its Ship as pressed here, under way at once, until a read has it under way, or it failed.
    pub fn ship_pressed(&self) -> Option<ShipUnderWay> {
        self.ship_pressed.read(Clone::clone)
    }

    /// Ships what waits on its branch for Ship, on its own route: its review first where the route has one, then the
    /// commits go up, as far as the route goes.
    pub fn ship(&self) {
        let choice = self.outputs.ship_choice();
        let route: Option<ShipRoute> = choice.clone().or_else(|| {
            let head = self.conversation.head()?;
            Some(head.task.ship_route.as_ref()?.route.clone())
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
        let with = match &choice {
            Some(route) => json!({ "route": route }),
            None => json!({}),
        };
        let press = self.on_task::<calls::Ship>(doing::SHIP, None, with);
        let (pressed, outputs) = (self.ship_pressed.clone(), self.outputs.clone());
        self.scope.detach(async move {
            // Shipped, the choice was this Ship's. Refused, it stays, for the next press.
            if press.await {
                outputs.choose_route(None);
            }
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
        self.outputs.push(head, url);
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
        let which = match urls {
            [url] => doing::mark_ready(url),
            _ => doing::MARK_ALL_READY.to_owned(),
        };
        self.go(self.press(which, None, async move {
            for one in marking {
                one.await?;
            }
            Ok(())
        }));
    }

    /// Opens the pull request of a task whose work ended on its branch.
    pub fn open_change(&self) {
        let ships = self
            .conversation
            .head()
            .is_some_and(|head| to_ship(&head.task) > 0.);
        // What waits on its branch goes up as Ship sends it, its review first.
        if ships {
            self.go(self.on_task::<calls::Ship>(doing::SHIP, None, json!({})));
        } else {
            self.go(self.on_task::<calls::OpenChange>(doing::OPEN_CHANGE, None, json!({})));
        }
    }

    /// Reads the files the task changed from git, past what the runtime keeps: for the person looking at them, hand edits
    /// and all.
    pub fn read_files(&self) {
        let read = self
            .workspace
            .calls()
            .call::<calls::GetThread>(GetThreadPayload {
                thread_id: self.thread_id.clone(),
                limit: Some(0),
                fresh: Some(true),
                ..GetThreadPayload::default()
            });
        let (reads, conversation) = (self.workspace.reads().clone(), self.conversation.clone());
        let key = keys::thread(&self.thread_id).key;
        self.scope.detach(async move {
            match read.await {
                Ok(head) => reads.set::<ThreadSnapshot>(&key, move |current| {
                    // One read before the head it would take the place of says less than it.
                    let older = current.is_some_and(|now| now.cursor > head.cursor);
                    (!older).then_some(head)
                }),
                Err(failed) => conversation.fail(&failed),
            }
        });
    }

    /// Moves the running task between a worktree and Local, between its lead's turns; with what it asked about the
    /// person's checkout, Switch it.
    pub fn move_to_checkout(&self, to: WorksIn, consent: Option<&ThreadSnapshotTaskMovingSeen>) {
        let mut more = json!({ "to": to });
        if let Some(seen) = consent {
            more["consent"] = json!({ "branch": seen.branch, "head": seen.head });
        }
        self.told::<calls::MoveTask>(more);
    }

    /// Calls off a move that waits: the task stays where it works.
    pub fn drop_move(&self) {
        self.told::<calls::DropMove>(json!({}));
    }

    /// Moves it to one of the workspace's workers, or back, with its work, its lead on `lead`'s model and effort where its
    /// own isn't offered there. Back where it runs calls off a move that waits.
    pub fn move_to(&self, place: &str, lead: Option<(Option<&str>, Option<&str>)>) {
        let mut more = json!({ "to": place });
        if let Some((model, effort)) = lead {
            let mut on = serde_json::Map::new();
            on.extend(model.map(|model| ("model".to_owned(), json!(model))));
            on.extend(effort.map(|effort| ("effort".to_owned(), json!(effort))));
            more["lead"] = Value::Object(on);
        }
        let place = place.to_owned();
        self.go(self.on_task::<calls::MoveTaskTo>(
            presses::ACT,
            Some((
                Some("place".into()),
                // Going there at once; the runtime's word says whether it is there or waits for its lead's turn.
                Rc::new(move |task: &mut ThreadSnapshotTask| {
                    let stays = place == task.worker_id.as_deref().unwrap_or(WORKSPACE);
                    task.placing = (!stays).then(|| ThreadSnapshotTaskPlacing {
                        to: place.clone(),
                        ..ThreadSnapshotTaskPlacing::default()
                    });
                }),
            )),
            more,
        ));
    }

    /// Points it at another branch to work toward: why it was refused, for the field it was asked from.
    pub fn work_toward(&self, branch: &str) -> BoxedLocal<Option<String>> {
        let Some(head) = self.conversation.head() else {
            return async { None }.boxed_local();
        };
        let call = self
            .conversation
            .call::<calls::WorkToward>(json!({ "taskId": head.task.id, "toward": branch }));
        let refused: Rc<RefCell<Option<String>>> = Rc::default();
        let hears = refused.clone();
        let press = self.press(presses::ACT, None, async move {
            if let Err(failed) = call.await {
                *hears.borrow_mut() = Some(failed.words());
            }
            Ok(())
        });
        async move {
            press.await;
            refused.borrow_mut().take()
        }
        .boxed_local()
    }

    pub fn stop_helper(&self, helper: &str) {
        self.told::<calls::StopHelper>(json!({ "helper": helper }));
    }

    /// Ships one of its several changes, by name, with what waits beneath it.
    pub fn ship_change(&self, change: &str) {
        self.go(self.on_task::<calls::Ship>(doing::SHIP, None, json!({ "change": change })));
    }

    /// Removes a settled task's folder.
    pub fn remove_folder(&self) {
        self.told::<calls::RemoveTaskFolder>(json!({ "seen": null }));
    }

    /// Runs a reviewed pull request's code: an outside author's `safe` or `full`, the team's at once.
    pub fn run_it(&self, how: Option<&str>) {
        self.told::<calls::RunIt>(how.map_or_else(|| json!({}), |how| json!({ "how": how })));
    }

    /// Takes that back: its copy read only again, and its lead a reader.
    pub fn stop_running(&self) {
        self.told::<calls::StopRunning>(json!({}));
    }

    /// Posts its screenshots to a pull request's comment without the views left out: what went wrong, none once they're up.
    pub fn post_screenshots(&self, url: &str, left_out: Vec<String>) -> BoxedLocal<Option<String>> {
        let Some(head) = self.conversation.head() else {
            return async { None }.boxed_local();
        };
        let post = self.conversation.call::<calls::PostScreenshots>(json!({
            "taskId": head.task.id, "url": url, "leftOut": left_out,
        }));
        async move { post.await.err().map(|failed| failed.words()) }.boxed_local()
    }

    /// Files every issue its lead drafted, each as its card showed it: one changed since is left, and the rest are filed;
    /// then it says which.
    pub fn file_issues(&self) {
        let drafts = waiting_issues(&self.items());
        let calls = self.workspace.calls().clone();
        self.go(self.press(presses::FILE_ISSUES, None, async move {
            let mut changed: Vec<&str> = Vec::new();
            for draft in &drafts {
                let filed = calls
                    .call::<calls::FileIssueDraft>(FileIssueDraftPayload {
                        draft_id: draft.draft_id.clone(),
                        revision: draft.revision,
                        command_id: command_id(),
                        extra: Default::default(),
                    })
                    .await;
                match filed {
                    Ok(_) => {}
                    Err(failed)
                        if matches!(failed.error().code, Some(ErrorCode::DraftChanged(_))) =>
                    {
                        changed.push(&draft.title);
                    }
                    Err(failed) => return Err(failed),
                }
            }
            if changed.is_empty() {
                return Ok(());
            }
            let others = changed.len() < drafts.len();
            Err(Failed::said(
                &words().app.task.use_task.changed(&changed, others),
            ))
        }));
    }

    /// Whether its merge closes the issue it came from, or leaves it open: shown at once on the issue it names.
    pub fn set_issue_part(&self, part_of: bool, issue: &str) {
        let named = issue.to_owned();
        self.go(self.on_task::<calls::SetTaskIssuePart>(
            presses::ACT,
            Some((
                Some(format!("issuePartOf:{issue}").into()),
                Rc::new(move |task: &mut ThreadSnapshotTask| {
                    let is = |one: &TaskIssue| {
                        one.link.as_deref() == Some(named.as_str()) || one.r#ref == named
                    };
                    let issues = task.from_issues.as_deref();
                    if issues.and_then(<[_]>::first).is_none_or(is) {
                        task.issue_part_of = Some(part_of);
                    }
                    for one in task.from_issues.iter_mut().flatten().filter(|one| is(one)) {
                        one.part_of = Some(part_of);
                    }
                }),
            )),
            json!({ "partOf": part_of, "issue": issue }),
        ));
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
