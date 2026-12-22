//! A task's screen (the renderer's `TaskScreen` and `TaskView`): the way back and which task, where it stands, its faces
//! and what it opens, in one bar; under it the face on show, its conversation with the composer that talks to its lead,
//! or what it made.
//!
//! Its rounds are made again only as what they are made of moves: its items, its head, a word streamed, or the minute
//! (the second, while its clock runs). Hidden, it reads nothing and makes nothing.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use althar_contract::{
    AttentionRequestKind, HeardAttentionRequest, Launch, NoticeItemContentStepKind, TaskAction,
    TaskPhase, ThreadItem, ThreadSnapshot,
};
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::TaskStatus as KitStatus;
use althar_kit::foundations::vocabulary::TrackStep;
use althar_kit::primitives::SegmentedOption;
use althar_kit_board::{Place as WaysPlace, SettleWays, SettleWaysProps, Way};
use althar_kit_chrome::abandon_task::{
    AbandonChange, AbandonTask, AbandonTaskProps, Merged as AbandonMerged,
};
use althar_kit_chrome::attach_pull_request::{AttachPullRequest, AttachPullRequestProps};
use althar_kit_chrome::back_crumb::{BackCrumb, BackCrumbProps};
use althar_kit_chrome::task_header::{HeaderWaits, TaskHeader, TaskHeaderProps, TaskHeaderStep};
use althar_kit_chrome::task_menu::{
    AllowEverythingProps, ConflictsProps, ShelfProps, ShelfTo, TaskConflicts, TaskMenu,
    TaskMenuHandlers, TaskMenuProps,
};
use althar_kit_chrome::task_waits::{TaskWaitedBy, WaitedByTask, WaitsForTask};
use althar_kit_chrome::title_bar::{Lights, TitleBar, TitleBarProps};
use althar_kit_outputs::{NoOutputs, NoOutputsProps};
use althar_kit_reads::shell::{CanvasRef, ThreadShellProvider};
use althar_kit_thread::part::Held;
use althar_kit_thread::task_face::{TaskFace, clear};
use althar_kit_thread::thread::ThreadMeasure;
use althar_kit_thread::thread_skeleton::ThreadSkeleton;
use althar_kit_thread::undo_turn::{ErrorKind, UndoTurnDialog};
use althar_kit_thread::virtual_blocks::{Block as KitBlock, Blocks, Ending, VirtualBlocks};
use althar_kit_thread::workbench::Workbench;
use althar_store::screens::Thread;
use althar_store::wire::CollectionKey;
use althar_words::words;
use futures_lite::future::BoxedLocal;
use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, Context, Entity, FocusHandle, InteractiveElement,
    IntoElement, KeyDownEvent, Keystroke, ListOffset, ListScrollEvent, ListState, ParentElement,
    Render, SharedString, Styled, Subscription, Task, WeakEntity, Window, div, px,
};
use jiff::Timestamp;

use super::calls_view::{CallAct, OnCall, calls};
use super::composer_view::{AsideParts, ComposerPane, Ways, lead_name};
use super::computer_view::ComputerHere;
use super::graph::task_graph_of;
use super::graph_view;
use super::model::{TaskModel, ToClose, doing, presses};
use super::no_outputs::{looked_of, nothing_of};
use super::outputs::has_outputs;
use super::outputs_view::{Shown, outputs};
use super::rounds_view::{Reviewing, Rounds, reviewing_line};
use super::small_change::{self, Findings};
use super::small_change_view::{self, planned};
use super::standing::{
    Face, StandingBy, StepStands, calls_of, elapsed_of, opening_face, status_of, steps_of, took_of,
    waits_as_read,
};
use super::stuck_view::StuckBy;
use super::turn_undo::{Asked, RefusedFor};
use crate::data::merges::merge_standing_of;
use crate::features::browser::host::opens;
use crate::features::browser::opener::{ConversationRuns, PageRun, run_cards_of};
use crate::features::canvases::model::OpenCanvas;
use crate::features::canvases::view::{CanvasDraft, CanvasScreen};
use crate::features::foot::view::{FootAt, FootView};
use crate::features::runs::dialogs_view::{RunDialog, RunDialogs};
use crate::features::runs::model::{RunsModel, with_ask};
use crate::features::runs::running::{Have, Running, RunsFor};
use crate::features::runs::running_view::{RunsDrawn, RunsView};
use crate::features::team::{ChangeTeam, team_change_of, view::team_dialog};
use crate::model::{Scope, State};
use crate::models::{Earlier, task_of_thread};
use crate::navigation::{At, Place, ProjectSearch};
use crate::shared::calls::reply_of;
use crate::shared::cards::run_of::RunOpen;
use crate::shared::code::bench::{BENCH, BenchWidth};
use crate::shared::code::view::CodeBeside;
use crate::shared::composer::drafts::{Drafts, draft_key};
use crate::shared::conversation::Conversation;
use crate::shared::models::catalog::ModelPrefs;
use crate::shared::tasks::TaskStatus;
use crate::shared::tasks::{Waiting, open_blockers};
use crate::shared::thread::kit;
use crate::shared::thread::lines::fold_lines::Foldable as _;
use crate::shared::thread::view::{
    Answering, DrawSmall, Draws, PartReads, ThreadAct, earlier_turns,
};
use crate::shared::ticks::Ticks;
use crate::shared::words::{MINUTE, SECOND, clock, short_folder, workspace_name};
use crate::state::Saved;
use crate::styles;
use crate::views::live::{Holds, Live, scope};
use crate::views::{Goes, Going, taken};

pub(super) static STYLES: Module = styles::module("renderer/features/task/Task.module.css");

/// How long a title may be, as the runtime keeps it.
const TITLE_LENGTH: usize = 60;

/// Its abandoning, asked first.
#[derive(Clone, Debug, Default)]
struct Abandoning {
    /// Abandoned, the pull requests it was to close may still be open, and are offered again.
    abandoned: bool,
}

/// What its rounds were last made of.
#[derive(PartialEq)]
struct MadeOf {
    head: *const ThreadSnapshot,
    items: *const Vec<ThreadItem>,
    /// Counts each word streamed or line printed, and each press shown.
    heard: u64,
    pending: bool,
    tick: i64,
}

/// Runs in the task's worktree, their cards in its thread.
struct TaskRuns(Rc<TaskModel>);

impl RunsFor for TaskRuns {
    fn run(&self, runnable_id: &str, _: Option<&str>) -> BoxedLocal<bool> {
        self.0.runs_project(Some(runnable_id))
    }

    fn stop(&self, launch_id: &str) {
        self.0.conversation().stop_launch(launch_id);
    }

    fn clear(&self, launch_id: &str) {
        self.0.conversation().clear_launch(launch_id);
    }
}

pub struct TaskScreen {
    scope: Scope,
    /// What it built, run with no agent; none until its task is read, and for a review, which runs nothing of what it
    /// reads.
    runs: Option<RunsView>,
    thread_id: String,
    workspace: String,
    live: Entity<Live>,
    goes: Goes,
    holds: Holds,
    saved: Saved,
    model: Rc<TaskModel>,
    composer: Entity<ComposerPane>,
    /// Its thread as the store last gave it.
    thread: Option<Arc<Thread>>,
    task: Option<String>,
    project: Option<String>,
    shown: bool,
    views_made: u64,
    blocks: Blocks,
    rounds: Option<Rc<Rounds>>,
    made_of: Option<MadeOf>,
    /// Told how often anything it hears moved.
    heard: u64,
    parts: PartReads,
    /// The code its lead names, and the file open beside its thread.
    code: CodeBeside,
    /// The width of what is open beside it.
    bench: BenchWidth,
    /// The face shown: the one the task's state opened on, read once, so it never moves under the person; then theirs.
    face: Option<Face>,
    asking: Option<String>,
    permitting: bool,
    answers: BTreeMap<String, Answering>,
    /// Answers that didn't go through, by call: its card starts afresh.
    refused: HashMap<String, usize>,
    /// The local causes its coordinator was asked to fix here, from the press on.
    fixing: Vec<String>,
    renaming: bool,
    abandoning: Option<Abandoning>,
    /// The step whose popover is open on its Graph face.
    graph_open: Option<String>,
    /// Its team, while its dialog is open.
    team: Option<ChangeTeam>,
    attaching: Option<String>,
    earlier: Earlier,
    at_top: bool,
    beside: Option<AnyView>,
    /// The project's runs and terminals, along its foot, once its project is known.
    foot: Option<Entity<FootView>>,
    /// The canvas shown there, by its id, where it is one.
    canvas: Option<String>,
    /// Its use of this computer, where the window has one.
    pub(super) computer: Option<ComputerHere>,
    focus: FocusHandle,
    _observing: [Subscription; 2],
    _telling: Task<()>,
    /// Something of it moves by itself, as it was last drawn: its clock runs each second.
    ticks: Ticks,
    /// Shown inside another screen: its conversation alone, with its composer, and no header, faces or keys of its own.
    within: bool,
    /// Who its lead signs as, where not as itself.
    signed: Option<SharedString>,
}

fn kit_status(status: TaskStatus) -> KitStatus {
    match status {
        TaskStatus::Running => KitStatus::Running,
        TaskStatus::Yours => KitStatus::Yours,
        TaskStatus::Done => KitStatus::Done,
        TaskStatus::Paused => KitStatus::Paused,
        TaskStatus::Queued => KitStatus::Queued,
        TaskStatus::Stopped => KitStatus::Stopped,
    }
}

impl TaskScreen {
    pub fn new(
        thread_id: String,
        live: Entity<Live>,
        goes: Goes,
        saved: Saved,
        cx: &mut Context<TaskScreen>,
    ) -> TaskScreen {
        let workspace = live.read(cx).workspace().clone();
        let (scope, telling) = scope(&workspace, cx);
        let parts = PartReads::new(workspace.clone(), &scope);
        let code = CodeBeside::new(workspace.clone(), &thread_id, &scope);
        let bench = BenchWidth::new(saved.clone(), BENCH, 1280., &scope);
        let ticks = Ticks::new(&scope);
        let runs_on = scope.clone();
        // The screen's own scope hears the task; what is written is told to the composer alone.
        let composer = {
            let (at, id) = (workspace.clone(), thread_id.clone());
            let me = cx.entity().downgrade();
            ComposerPane::new(
                move |composing| Rc::new(TaskModel::new(at, &id, composing, &scope)),
                &workspace,
                saved.clone(),
                goes.clone(),
                move |cx| {
                    let _ = me.update(cx, |this, cx| {
                        this.blocks.to_bottom();
                        this.refresh(cx);
                        cx.notify();
                    });
                },
                cx,
            )
        };
        let model = composer.read(cx).model().clone();
        let blocks = Blocks::new();
        let me = cx.entity().downgrade();
        blocks
            .list()
            .set_scroll_handler(move |event: &ListScrollEvent, _, cx| {
                let at_top = event.visible_range.start == 0;
                let _ = me.update(cx, |this: &mut TaskScreen, cx| this.scrolled(at_top, cx));
            });
        let observing = [
            cx.observe(&live, |this: &mut TaskScreen, _, cx| this.refresh(cx)),
            // Its composer moves as what it draws of the task does, and it draws itself.
            cx.observe_self(|this: &mut TaskScreen, cx| {
                this.heard += 1;
                if this.shown {
                    this.composer.update(cx, |_, cx| cx.notify());
                }
            }),
        ];
        let mut screen = TaskScreen {
            scope: runs_on,
            runs: None,
            workspace: workspace.id.clone(),
            holds: Holds::new(workspace),
            live,
            goes,
            saved,
            model,
            composer,
            thread: None,
            task: None,
            project: None,
            shown: false,
            views_made: 0,
            blocks,
            rounds: None,
            made_of: None,
            heard: 0,
            parts,
            code,
            bench,
            face: None,
            asking: None,
            permitting: false,
            answers: BTreeMap::new(),
            refused: HashMap::new(),
            fixing: Vec::new(),
            renaming: false,
            abandoning: None,
            graph_open: None,
            team: None,
            attaching: None,
            earlier: Earlier::default(),
            at_top: false,
            beside: None,
            foot: None,
            canvas: None,
            computer: None,
            focus: cx.focus_handle(),
            thread_id,
            _observing: observing,
            _telling: telling,
            ticks,
            within: false,
            signed: None,
        };
        screen.refresh(cx);
        screen
    }

    pub fn thread_id(&self) -> &str {
        &self.thread_id
    }

    /// The thread's task, once found among the cards: whose page shows beside it.
    pub fn task(&self) -> Option<&str> {
        self.task.as_deref()
    }

    pub fn model(&self) -> &Rc<TaskModel> {
        &self.model
    }

    pub fn conversation(&self) -> &Conversation<ThreadSnapshot> {
        self.model.conversation()
    }

    fn key(&self) -> CollectionKey {
        CollectionKey::items(self.thread_id.clone())
    }

    /// It shows, or no longer does: it holds its thread while it shows, and lets it go as it hides, kept as it was.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<TaskScreen>) {
        self.shown = shown;
        self.model.set_shown(shown);
        self.ticks.shown(shown, false);
        if let Some(runs) = &self.runs {
            runs.set_shown(shown);
        }
        self.hold();
        self.refresh(cx);
        cx.notify();
    }

    /// What the screen holds while it shows: its thread, and, once it says whose it is, its project's open board, which
    /// has what its team can change.
    fn hold(&mut self) {
        let mut keys = Vec::new();
        if self.shown {
            keys.push(self.key());
            keys.extend(self.project.clone().map(CollectionKey::open));
        }
        self.holds.set(keys);
    }

    /// Opens an address of the conversation's: a run's beside it, a link where the person has links open. The run to
    /// start again, where the link is to one of the task's that has stopped.
    fn opens_address(&self, url: &str, run: Option<RunOpen>, cx: &mut App) -> Option<PageRun> {
        let task_id = self.model.head().map(|head| head.task.id.clone());
        self.with_runs(|runs| opens(task_id.as_deref(), url, run, runs, cx))
    }

    /// What the conversation has of runs, for the page beside it; none before it is read.
    pub fn with_runs<R>(&self, of: impl FnOnce(Option<&ConversationRuns<'_>>) -> R) -> R {
        let Some(head) = self.model.head() else {
            return of(None);
        };
        of(Some(&ConversationRuns {
            launches: &head.task.launches,
            project_id: Some(&head.project.id),
            cards: &run_cards_of(&self.model.items()),
            again: true,
        }))
    }

    /// Runs one of the task's runs again where it ran: whether it went.
    pub fn runs_again(&self, run: &RunOpen) -> BoxedLocal<bool> {
        self.model.runs_project(run.runnable_id.as_deref())
    }

    /// Asks the lead, in the person's words.
    pub fn asks_lead(&self, words: &str, cx: &mut App) {
        self.composer
            .update(cx, |composer, cx| composer.submit(words, false, cx));
    }

    /// Shows `view` beside the conversation, or nothing.
    pub fn set_beside(&mut self, view: Option<AnyView>, cx: &mut Context<TaskScreen>) {
        self.beside = view;
        self.canvas = None;
        cx.notify();
    }

    /// Opens a canvas beside the conversation, in place of what is there: comments on it wait in the conversation's draft.
    pub fn open_canvas(
        &mut self,
        open: OpenCanvas,
        cx: &mut Context<TaskScreen>,
    ) -> Entity<CanvasScreen> {
        self.code.close();
        let id = open.canvas_id.clone();
        let draft = CanvasDraft {
            comments: self.model.composing().comments.clone(),
            key: self.model.draft().to_owned(),
        };
        let (live, me) = (self.live.clone(), cx.weak_entity());
        let screen = cx.new(|cx| {
            let close = move |_: &mut Window, cx: &mut App| {
                let _ = me.update(cx, |this, cx| this.set_beside(None, cx));
            };
            CanvasScreen::new(live, open, Some(draft), close, cx)
        });
        self.set_beside(Some(screen.clone().into()), cx);
        self.canvas = Some(id);
        screen
    }

    pub fn beside(&self) -> Option<&AnyView> {
        self.beside.as_ref()
    }

    /// Whether it draws as itself: its thread and its head read, or it can't be.
    pub fn ready(&self) -> bool {
        let held = self
            .thread
            .as_ref()
            .is_some_and(|thread| thread.held.read || thread.held.failed || thread.held.missing);
        held && (self.model.head().is_some() || self.conversation().error().is_some())
    }

    /// Whether all of the thread is held.
    pub fn whole(&self) -> bool {
        !self.model.earlier()
    }

    pub fn reading_earlier(&self) -> bool {
        self.earlier.reading()
    }

    pub fn earlier_failed(&self) -> bool {
        self.earlier.failed().is_some()
    }

    /// How many times its thread was made: what a test reads to see it made nothing while hidden.
    pub fn views_made(&self) -> u64 {
        self.views_made
    }

    pub fn rows(&self) -> usize {
        self.blocks.len()
    }

    pub fn list(&self) -> &ListState {
        self.blocks.list()
    }

    pub fn face(&self) -> Face {
        self.face.unwrap_or(Face::Talk)
    }

    /// Its thread again, from the store as it is now, while it shows, or as it is first made.
    fn refresh(&mut self, cx: &mut Context<TaskScreen>) {
        if !self.shown && self.thread.is_some() {
            return;
        }
        let workspace = self.live.read(cx).workspace().clone();
        let synced = workspace.synced();
        let snapshot = synced.snapshot();
        if self.task.is_none() {
            self.task = task_of_thread(&self.thread_id, &snapshot.cards);
        }
        let thread = synced
            .store()
            .screens()
            .thread(&self.thread_id)
            .read(&snapshot);
        if self
            .thread
            .as_ref()
            .is_some_and(|was| Arc::ptr_eq(was, &thread))
        {
            return;
        }
        self.thread = Some(thread);
        cx.notify();
    }

    /// The person scrolled: at the top, the next earlier page is read, where there is one. A page that failed is read
    /// again only once they scroll back to the top.
    fn scrolled(&mut self, at_top: bool, cx: &mut Context<TaskScreen>) {
        let arrived = at_top && !self.at_top;
        self.at_top = at_top;
        let again = self.earlier.failed().is_none() || arrived;
        if again && self.earlier.wants(at_top, self.whole()) && self.ready() {
            self.read_earlier(cx).detach();
        }
    }

    /// Reads the next earlier page: done once read, or failed with why, for the screen to say.
    pub fn read_earlier(&mut self, cx: &mut Context<TaskScreen>) -> Task<()> {
        let workspace = self.live.read(cx).workspace().clone();
        self.earlier.begin();
        cx.notify();
        let older = workspace.synced().older(&self.key());
        cx.spawn(async move |this: WeakEntity<TaskScreen>, cx| {
            let failed = older
                .await
                .err()
                .map(|refusal| refusal.map(|refusal| refusal.name).unwrap_or_default());
            let _ = this.update(cx, |this, cx| {
                this.earlier.end(failed);
                this.refresh(cx);
                cx.notify();
            });
        })
    }

    /// Scrolls to the thread's first row.
    pub fn scroll_to_top(&self) {
        self.blocks.list().pause_following_tail();
        self.blocks.list().scroll_to(ListOffset {
            item_ix: 0,
            offset_in_item: px(0.),
        });
    }

    /// Puts the person in the composer.
    pub fn focus_composer(&self, _: &mut Window, cx: &mut App) {
        self.composer.update(cx, |composer, cx| composer.focus(cx));
    }

    /// A task shown inside another screen, by its thread (`TaskAside`): a chat open on the home.
    pub fn aside(
        thread_id: String,
        live: Entity<Live>,
        goes: Goes,
        saved: Saved,
        cx: &mut Context<TaskScreen>,
    ) -> TaskScreen {
        let mut screen = TaskScreen::new(thread_id, live, goes, saved, cx);
        screen.within = true;
        (screen.composer).update(cx, |composer, _| composer.within = true);
        screen
    }

    /// One of a project's coordinator's, with its moves over its composer, its lead signing as the coordinator does.
    pub fn set_parts(&mut self, parts: AsideParts, cx: &mut Context<TaskScreen>) {
        self.signed = Some(words().app.conversation.signed.coordinator.into());
        (self.composer).update(cx, |composer, _| composer.aside = Some(parts));
    }

    /// Its composer takes the keys, as it opens.
    pub fn take_keys(&self, cx: &mut App) {
        self.composer.update(cx, |composer, cx| composer.focus(cx));
    }

    fn set_face(&mut self, face: Face, cx: &mut Context<TaskScreen>) {
        self.face = Some(face);
        cx.notify();
    }

    /// Where it was opened from is the window's; back goes to its own project's board, else home.
    // The place it was opened from (`origin.ts`) comes with the navigator's history.
    fn back(&self, cx: &mut App) {
        let place = match &self.project {
            Some(project) => Place::project(project.clone()),
            None => Place::home(),
        };
        self.goes
            .tell(Going::To(place.in_workspace(self.workspace.clone())), cx);
    }

    /// Does what is pressed in the thread.
    fn act(&mut self, act: ThreadAct, cx: &mut Context<TaskScreen>) {
        let model = &self.model;
        match act {
            ThreadAct::TryAgain => model.conversation().try_again(),
            ThreadAct::Compact => model.conversation().compact(),
            ThreadAct::SignIn(agent) => self.goes.tell(
                Going::SignIn {
                    agent,
                    account: None,
                },
                cx,
            ),
            ThreadAct::Rules => self.rules(cx),
            ThreadAct::OpenTask(thread) => self.goes.go(
                Place::thread(thread).in_workspace(self.workspace.clone()),
                cx,
            ),
            ThreadAct::PassOn(words) => {
                let sending = model.send(&words, false, None, Default::default());
                model.scope().detach(async move {
                    sending.await;
                });
            }
            ThreadAct::TrustBot(login) => model.trust_bot(&login),
            ThreadAct::UndoFrom(item) => model.turn_undo().ask(&model.items(), &item),
            ThreadAct::Answer {
                attention_id,
                answers,
                picked,
            } => {
                // Said at once, and so it stays once the runtime says so.
                let mine = self.answers.entry(attention_id.clone()).or_default();
                mine.error = None;
                mine.answering = true;
                mine.sent = Some(picked);
                let answering = model.answer_question(&attention_id, answers);
                cx.spawn(async move |this, cx| {
                    let failed = answering.await;
                    let _ = this.update(cx, |this, cx| {
                        let mine = this.answers.entry(attention_id).or_default();
                        mine.answering = false;
                        if failed.is_some() {
                            mine.sent = None;
                        }
                        mine.error = failed;
                        cx.notify();
                    });
                })
                .detach();
            }
            ThreadAct::StopRun(id) => model.conversation().stop_launch(&id),
            ThreadAct::RunAgain(runnable) => model.run_project(runnable.as_deref()),
            ThreadAct::Push { head, url } => model.push(&head, &url),
            ThreadAct::JoinChange(change) => model.join_changes(&change),
            ThreadAct::DropChange(change) => model.drop_change(&change),
            // Which editor opens files here comes with the window's editors (`useEditors`).
            ThreadAct::OpenFile(_) => {}
            ThreadAct::OpenUrl(url) => {
                if let Some(again) = self.opens_address(&url, None, cx) {
                    model.run_project(again.opened.runnable_id.as_deref());
                }
            }
            ThreadAct::OpenRun(url, run) => {
                self.opens_address(&url, Some(run), cx);
            }
        }
        cx.notify();
    }

    fn rules(&self, cx: &mut App) {
        if let Some(project) = &self.project {
            let place = Place::on(
                self.workspace.clone(),
                crate::navigation::At::Project {
                    project_id: project.clone(),
                    search: crate::navigation::place::ProjectSearch {
                        room: Some("settings".into()),
                        section: Some("rules".into()),
                        automation: None,
                    },
                },
            );
            self.goes.go(place, cx);
        }
    }

    /// Answers a call: its card shows the answer from the press, and starts afresh where it didn't go through.
    fn call(&mut self, act: CallAct, cx: &mut Context<TaskScreen>) {
        match act {
            CallAct::AllowEverything => self.model.set_allow_everything(true),
            CallAct::Rules => self.rules(cx),
            CallAct::Checkout { id, answer } => self.model.answer_checkout(&id, answer),
            CallAct::Permission { id, answer } => {
                let reply = reply_of(&answer);
                let answering =
                    self.model
                        .answer(&id, reply.allow, reply.reason.as_deref(), reply.always);
                self.afresh_where_refused(id, answering, cx);
            }
            CallAct::Stuck { id, answer } => {
                let answering = self.model.answer_stuck(&id, answer);
                self.afresh_where_refused(id, answering, cx);
            }
            CallAct::FixWithCoordinator(id) => {
                let asking = self.model.fix_with_coordinator(&id);
                self.fixing.push(id.clone());
                // Offered again where it didn't go through: the coordinator wasn't asked.
                cx.spawn(async move |this, cx| {
                    if !asking.await {
                        let _ = this.update(cx, |this, cx| {
                            this.fixing.retain(|one| *one != id);
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
            CallAct::HandOverHeld(to) => {
                self.model
                    .hand_over_held(&to.agent_id, Some(&to.account_id), to.model.as_deref())
            }
            CallAct::SkipReview => self.model.skip_review(),
            CallAct::Settings(section) => self.settings(section, cx),
        }
        cx.notify();
    }

    /// Its thread in rounds as of now: the ones it has, where nothing they are made of moved.
    fn made(
        &mut self,
        head: &Rc<ThreadSnapshot>,
        items: &Rc<Vec<ThreadItem>>,
        now: Timestamp,
        cx: &mut Context<TaskScreen>,
    ) -> Rc<Rounds> {
        let pace = if self.model.moves(head) {
            SECOND
        } else {
            MINUTE
        };
        let made_of = MadeOf {
            head: Rc::as_ptr(head),
            items: Rc::as_ptr(items),
            heard: self.heard,
            pending: self.conversation().pending(),
            tick: now.as_millisecond() / pace,
        };
        if let Some(rounds) = &self.rounds
            && self.made_of.as_ref() == Some(&made_of)
        {
            return rounds.clone();
        }
        self.views_made += 1;
        let me = cx.entity().downgrade();
        let blocks = self.model.rounds(head, items, now);
        let versions = {
            let parts: Vec<crate::shared::items::handed::VersionPart> = blocks
                .iter()
                .filter_map(|block| block.as_round())
                .flat_map(|round| round.parts.iter())
                .map(crate::shared::thread::parts::version_part)
                .collect();
            crate::shared::items::handed::document_versions(&parts, head.task.worktree.as_deref())
        };
        let settled: HashSet<String> = items
            .iter()
            .filter_map(|item| match item {
                ThreadItem::NoticeItem(notice) => notice.content.step.as_ref(),
                _ => None,
            })
            .filter(|step| {
                matches!(
                    step.kind,
                    NoticeItemContentStepKind::Joined | NoticeItemContentStepKind::Dropped
                )
            })
            .map(|step| step.name.clone())
            .collect();
        let shipped = head
            .task
            .changes
            .iter()
            .filter_map(|change| change.change.as_ref()?.name.clone())
            .collect();
        let busy = head
            .session
            .as_ref()
            .is_some_and(|session| session.turn_running);
        // A step that waits on the person: its call, not the thread, has the ways on.
        let stuck = calls_of(head).any(|call| call.kind == AttentionRequestKind::Stuck);
        let undoing = busy
            || self.conversation().pending()
            || self.conversation().busy().contains(presses::UNDO);
        let draws = Rc::new(Draws {
            thread_id: self.thread_id.clone(),
            project: head.project.name.clone(),
            worktree: head.task.worktree.clone(),
            session: head.session.clone(),
            names: Rc::new(self.model.names()),
            signed: self.signed.clone(),
            card: None,
            small: Some(self.small_change(&me)),
            cards: self.model.cards().clone(),
            retryable: head.retryable == Some(true),
            ways_out: !busy && !stuck,
            undoable: if undoing {
                HashSet::new()
            } else {
                head.undoable.iter().flatten().cloned().collect()
            },
            answers: self.answers.clone(),
            asking: self.asking.clone(),
            editor: false,
            reads: self.parts.clone(),
            previews: self.model.composing().previews.clone(),
            here: None,
            now,
            versions: Rc::new(versions),
            on: Rc::new(move |act, _, cx| {
                let _ = me.update(cx, |this, cx| this.act(act, cx));
            }),
        });
        let rounds = Rc::new(Rounds::new(
            blocks,
            draws,
            settled,
            shipped,
            head.task.phase == Some(TaskPhase::Settled),
        ));
        let mut keys = vec![KitBlock {
            key: "opening".into(),
            ..KitBlock::default()
        }];
        keys.extend(rounds.keys());
        keys.push(KitBlock {
            key: "closing".into(),
            ..KitBlock::default()
        });
        self.blocks.set(keys);
        // A block in view is laid out as it is now: its words streamed, its clock ticked.
        self.blocks.list().remeasure();
        self.rounds = Some(rounds.clone());
        self.made_of = Some(made_of);
        rounds
    }

    /// Its conversation: what opens its thread, its rounds, and what closes it, over its composer.
    /// Starts a call's card afresh where its answer didn't go through, to be answered again.
    fn afresh_where_refused(
        &self,
        id: String,
        answering: BoxedLocal<bool>,
        cx: &mut Context<TaskScreen>,
    ) {
        cx.spawn(async move |this, cx| {
            if !answering.await {
                let _ = this.update(cx, |this, cx| {
                    *this.refused.entry(id).or_default() += 1;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// What its stuck and limited steps are named and handed on by.
    fn stuck_by(&self) -> StuckBy {
        StuckBy {
            agents: self.model.agents().unwrap_or_default(),
            known: self.model.models().unwrap_or_default(),
            names: self.model.names(),
            pins: ModelPrefs::read(&self.saved).pins,
            place: crate::shared::words::device().this.to_string(),
            asked: self.fixing.clone(),
        }
    }

    /// Draws the thread's small changes, each as the task stands when it is drawn.
    fn small_change(&self, me: &WeakEntity<TaskScreen>) -> DrawSmall {
        let (model, me) = (self.model.clone(), me.clone());
        Rc::new(move |card| {
            let on_board = model.on_board(&card.task_id);
            // Its pull requests are the head's to say where the card is this task's own.
            let head = model.head().filter(|head| head.task.id == card.task_id);
            let changes = head.as_ref().map_or(&[][..], |head| &head.task.changes);
            let changed = model.small_changes();
            let shown = small_change::shown(
                card,
                &changed.pressed(&card.task_id),
                planned(on_board.as_ref()),
                changes,
                |change| match &head {
                    Some(head) => model.outputs().standing(&head.task, &change.url),
                    None => merge_standing_of(Some(change), false, false, false),
                },
            );
            let (merges, finds, teams) = (model.clone(), me.clone(), me.clone());
            let (task, lead_only) = (card.task_id.clone(), shown.lead_only);
            let on = small_change_view::On {
                merge: Rc::new(move |accept, _, _| merges.outputs().accept(vec![accept])),
                find: Rc::new(move |found, _, cx| {
                    let _ = finds.update(cx, |this, cx| match found {
                        Findings::Thread(thread) => {
                            this.act(ThreadAct::OpenTask(thread.clone()), cx)
                        }
                        Findings::Item(item) => this.show_item(item, cx),
                    });
                }),
                team: on_board
                    .as_ref()
                    .is_some_and(|task| team_change_of(task).is_some())
                    .then(|| {
                        Rc::new(move |_: &mut Window, cx: &mut App| {
                            let _ = teams.update(cx, |this, cx| {
                                this.team = this.model.change_team(&task, lead_only);
                                cx.notify();
                            });
                        }) as Rc<dyn Fn(&mut Window, &mut App)>
                    }),
            };
            let busy = model.outputs().merging(changes).is_some();
            small_change_view::small_change(
                card,
                &card.title,
                shown,
                &model.names(),
                changed,
                busy,
                &on,
            )
        })
    }

    /// A team saved: its small change's card, where it has one, says it at once.
    fn saved_team(&self, team: &ChangeTeam, items: &[ThreadItem]) {
        let saved = team.saved();
        let card = items.iter().rev().find_map(|item| match item {
            ThreadItem::SmallChangeItem(one) if one.content.task_id == team.task_id() => {
                Some(&one.content)
            }
            _ => None,
        });
        if let Some(card) = card.filter(|_| !saved.is_empty()) {
            let on_board = self.model.on_board(team.task_id());
            self.model
                .small_changes()
                .saved(card, planned(on_board.as_ref()), &saved);
        }
    }

    /// Brings an item of the thread into view, on the conversation's face.
    fn show_item(&mut self, item: &str, cx: &mut Context<TaskScreen>) {
        let at = self
            .rounds
            .as_ref()
            .and_then(|rounds| rounds.blocks.iter().position(|block| block.id() == item));
        if let Some(at) = at {
            let list = self.blocks.list();
            list.pause_following_tail();
            // Its first row is what opens the thread.
            list.scroll_to(ListOffset {
                item_ix: at + 1,
                offset_in_item: px(0.),
            });
        }
        self.set_face(Face::Talk, cx);
    }

    /// Run and what is open of it, as the task's runs stand now: in its worktree, where it has one.
    fn draw_runs(
        &mut self,
        head: &ThreadSnapshot,
        now: &str,
        cx: &mut Context<TaskScreen>,
    ) -> Option<RunsDrawn> {
        let task = &head.task;
        if task.worktree.is_none() || task.review.is_some() {
            return None;
        }
        let runs = match &self.runs {
            Some(runs) => runs,
            None => {
                let made = self.make_runs(head, cx);
                self.runs.insert(made)
            }
        };
        Some(runs.draw(Have {
            project: head.project.name.clone(),
            runnables: task.runnables.clone(),
            launches: task.launches.clone(),
            tasks: None,
            now: now.to_owned(),
        }))
    }

    fn make_runs(&self, head: &ThreadSnapshot, cx: &mut Context<TaskScreen>) -> RunsView {
        let workspace = self.live.read(cx).workspace().clone();
        let project_id = head.project.id.clone();
        let (goes, at, saved) = (
            self.goes.clone(),
            self.workspace.clone(),
            self.saved.clone(),
        );
        let (scope, asks) = (&self.scope, project_id.clone());
        let drafts = Drafts::of(&saved, scope);
        RunsView {
            running: Running::new(
                workspace.clone(),
                &self.saved,
                &project_id,
                Some(&head.task.id),
                Rc::new(TaskRuns(self.model.clone())),
                scope,
            ),
            dialogs: RunDialogs {
                model: RunsModel::new(workspace, &project_id, scope),
                showing: State::new(None, scope),
                // The coordinator's conversation, the ask in its composer unsent, after what was written there.
                on_ask: Rc::new(move |_, cx| {
                    let key = draft_key::coordinator(&asks);
                    drafts.set_text(&key, with_ask);
                    drafts.focus_draft(&key, None);
                    let talk = At::Project {
                        project_id: asks.clone(),
                        search: ProjectSearch {
                            room: Some("talk".into()),
                            section: None,
                            automation: None,
                        },
                    };
                    goes.go(Place::on(at.clone(), talk), cx);
                }),
                after_edit: Some(RunDialog::List),
            },
            on_connect: None,
        }
    }

    fn settings(&self, section: &str, cx: &mut App) {
        let at = crate::navigation::At::Settings {
            section: section.to_owned(),
        };
        self.goes.go(Place::on(self.workspace.clone(), at), cx);
    }

    /// What is open beside the thread, on its workbench: as wide as the person drew it.
    fn workbench(
        &self,
        width: f32,
        panel: gpui_kit::AnyElement,
        me: &WeakEntity<TaskScreen>,
    ) -> Workbench {
        let hears = |then: fn(&BenchWidth, f64)| {
            let me = me.clone();
            move |width: f32, _: &mut Window, cx: &mut App| {
                let _ = me.update(cx, |this, cx| {
                    then(&this.bench, f64::from(width));
                    cx.notify();
                });
            }
        };
        let resets = me.clone();
        Workbench::new(
            "task-workbench",
            width,
            self.bench.min() as f32,
            self.bench.max(None) as f32,
        )
        .held([Held::Any(panel)])
        .on_width(hears(|bench, width| bench.set(width)))
        .on_commit(hears(|bench, width| bench.keep(width)))
        .on_reset(move |_, cx| {
            let _ = resets.update(cx, |this, cx| {
                this.bench.reset();
                cx.notify();
            });
        })
    }

    fn conversation_face(
        &mut self,
        head: &Rc<ThreadSnapshot>,
        items: &Rc<Vec<ThreadItem>>,
        now: Timestamp,
        window: &Window,
        cx: &mut Context<TaskScreen>,
    ) -> AnyElement {
        let rounds = self.made(head, items, now, cx);
        let count = rounds.blocks.len();
        let me = cx.entity().downgrade();
        let me_too = me.clone();
        let on_call: OnCall = {
            let me = me.clone();
            Rc::new(move |act, _, cx| {
                let _ = me.update(cx, |this, cx| this.call(act, cx));
            })
        };
        let earlier = (
            self.earlier.reading(),
            self.earlier.failed().map(str::to_owned),
        );
        let (permitting, refused) = (self.permitting, Rc::new(self.refused.clone()));
        let (closing_head, drawn) = (head.clone(), rounds.clone());
        let reviewing = self.reviewing(head, now);
        let by = self.stuck_by();
        if self
            .computer
            .as_ref()
            .is_none_or(|here| here.task_id() != head.task.id)
        {
            self.computer = ComputerHere::new(&head.task.id, cx);
        }
        let screen = cx.entity().downgrade();
        let render = move |at: usize, window: &mut Window, cx: &mut App| -> Vec<Held> {
            if at == 0 {
                let me = me.clone();
                return earlier_turns(&earlier, move |cx| {
                    let _ = me.update(cx, |this, cx| this.read_earlier(cx).detach());
                });
            }
            if at <= count {
                return drawn.draw(at - 1, window, cx);
            }
            let mut held: Vec<Held> = reviewing
                .iter()
                .map(|reviewing| Held::any(reviewing_line(reviewing)))
                .collect();
            held.extend(calls(
                &closing_head,
                permitting,
                &refused,
                &by,
                now,
                &on_call,
            ));
            // What the turn at work uses on this computer, under it, where the person is reading.
            let using = screen
                .upgrade()
                .and_then(|this| this.read(cx).computer.as_ref()?.drawn(&screen));
            held.extend(using.map(|card| Held::part(card, window, cx)));
            held.push(Held::El(clear()));
            held
        };
        let ending = move |at: usize| {
            if at == 0 || at > count {
                Ending::default()
            } else {
                rounds.ending(at - 1)
            }
        };
        self.code.set_task(Some(&head.task.id));
        let list = VirtualBlocks::new(&self.blocks, render)
            .ending(ending)
            .label(words().app.task.view.thread);
        let mut face = TaskFace::new("task-face")
            .under(self.within)
            .blocks(&self.blocks, list)
            .composer(self.composer.clone());
        // Code opened since takes a canvas's place, as a canvas opened takes its.
        if self.canvas.is_some() && self.code.is_open() {
            self.canvas = None;
            self.beside = None;
        }
        if let Some(beside) = &self.beside {
            face = face.panel(div().size_full().child(beside.clone()).into_any_element());
        } else {
            self.bench
                .resized(f64::from(f32::from(window.viewport_size().width)));
            let width = self.bench.width(None) as f32;
            if let Some(panel) = self.code.panel(width, now) {
                face = face
                    .panel_width(width)
                    .panel(self.workbench(width, panel, &me_too).into_any_element());
            }
        }
        // What the lead names opens beside the thread, from any part of it.
        let mut shell = self.code.shell();
        shell.opened_canvas = self.canvas.clone().map(Into::into);
        shell.open_canvas = Some(Rc::new(move |canvas: CanvasRef, _, cx| {
            let open = OpenCanvas {
                canvas_id: canvas.canvas_id.to_string(),
                version: canvas.version,
                follow: false,
            };
            let _ = me_too.update(cx, |this, cx| {
                this.open_canvas(open, cx);
            });
        }));
        el(&STYLES, "face")
            .element(ThreadShellProvider::new(shell, face))
            .into_any_element()
    }

    /// Its steps, as the runtime keeps them.
    fn graph_face(
        &self,
        head: &Rc<ThreadSnapshot>,
        items: &[ThreadItem],
        now: Timestamp,
        cx: &mut Context<TaskScreen>,
    ) -> AnyElement {
        let names = self.model.names();
        let named = |agent: &str, model: Option<&str>| names.model(Some(agent), model, None);
        let Some(graph) = task_graph_of(head, items, &named, &now.to_string()) else {
            return el(&STYLES, "outputsFace").into_any_element();
        };
        let me = cx.entity().downgrade();
        let (opens, shows, answers, acts) = (me.clone(), me.clone(), me.clone(), me);
        let on_call: OnCall = Rc::new(move |act, _, cx| {
            let _ = answers.update(cx, |this, cx| this.call(act, cx));
        });
        let (asking, refused, by) = (head.clone(), self.refused.clone(), self.stuck_by());
        let dismisses = self.model.clone();
        let face = graph_view::graph_face(graph_view::Face {
            graph: Rc::new(graph),
            open: self.graph_open.clone(),
            on_open: Rc::new(move |id, _, cx| {
                let _ = opens.update(cx, |this, cx| {
                    this.graph_open = id;
                    cx.notify();
                });
            }),
            on_show: Rc::new(move |item, _, cx| {
                let _ = shows.update(cx, |this, cx| {
                    this.graph_open = None;
                    match item {
                        Some(item) => this.show_item(item, cx),
                        None => this.set_face(Face::Talk, cx),
                    }
                });
            }),
            calls: Rc::new(move |facts, _, _| {
                // As the conversation draws them, of this step alone.
                let mut head = (*asking).clone();
                head.attention = facts
                    .calls
                    .iter()
                    .filter(|call| call.kind != AttentionRequestKind::Question)
                    .cloned()
                    .map(HeardAttentionRequest::AttentionRequest)
                    .collect();
                calls(&head, false, &refused, &by, now, &on_call)
            }),
            on: Rc::new(move |act, _, cx| {
                let _ = acts.update(cx, |this, cx| this.act(act, cx));
            }),
            error: self.conversation().error(),
            on_dismiss: Rc::new(move |_, _| dismisses.conversation().dismiss_error()),
        });
        el(&STYLES, "face").element(face).into_any_element()
    }

    /// A review running now, while its lead waits: by who reviews, and for how long.
    fn reviewing(&self, head: &ThreadSnapshot, now: Timestamp) -> Option<Reviewing> {
        let task = &head.task;
        let busy = head
            .session
            .as_ref()
            .is_some_and(|session| session.turn_running);
        if busy || task.phase != Some(TaskPhase::Running) || task.step.as_deref() != Some("review")
        {
            return None;
        }
        let reviewer = task
            .steps
            .iter()
            .find(|step| step.key.as_str() == "review" && !step.skipped)?;
        Some(Reviewing {
            model: kit::model(&self.model.names().model(
                Some(&reviewer.agent_id),
                reviewer.model.as_deref(),
                None,
            )),
            took: took_of(head, &now.to_string()).unwrap_or_default(),
        })
    }

    /// Opens another task, by its thread.
    fn opens(&self, thread_id: &str) -> impl Fn(&mut Window, &mut App) + 'static {
        let (goes, place) = (
            self.goes.clone(),
            Place::thread(thread_id.to_owned()).in_workspace(self.model.workspace().id.clone()),
        );
        move |_, cx| goes.go(place.clone(), cx)
    }

    /// What waits for it.
    fn waited_by(&self, head: &ThreadSnapshot) -> Vec<WaitedByTask> {
        let meta = words().app.shared.blockers.starts_once;
        head.task
            .waited_by
            .iter()
            .flatten()
            .map(|one| {
                WaitedByTask::new(one.task_id.clone(), one.title.clone(), meta)
                    .on_open(self.opens(&one.thread_id))
            })
            .collect()
    }

    /// What it waits for, while it waits: each opens, and can be let go of, or reopened where it was abandoned.
    fn waits(&self, head: &ThreadSnapshot) -> Option<Vec<WaitsForTask>> {
        let waiting = Waiting {
            phase: head.task.phase,
            waits_for: head.task.waits_for.as_deref(),
        };
        if open_blockers(waiting).is_empty() {
            return None;
        }
        let list = head.task.waits_for.iter().flatten().map(|one| {
            let (reopens, stops) = (self.model.clone(), self.model.clone());
            let (reopened, stopped) = (one.task_id.clone(), one.task_id.clone());
            WaitsForTask::new(
                one.task_id.clone(),
                one.title.clone(),
                kit::named(one.stands.as_str())
                    .unwrap_or(althar_kit::foundations::BlockerStands::Planned),
            )
            .on_open(self.opens(&one.thread_id))
            .on_reopen(move |_, _| reopens.reopen_blocker(&reopened))
            .on_stop_waiting(move |_, _| stops.stop_waiting(&stopped))
        });
        Some(list.collect())
    }

    /// How its finished work is settled, inside where it stands.
    fn settling(&self, head: &ThreadSnapshot) -> Option<SettleWays> {
        let way = Ways::of(head);
        if !way.done && !way.keep && way.ship.is_none() && way.found.is_none() {
            return None;
        }
        let board = &words().app.projects.board_view;
        let shared = &words().app.shared;
        let busy = self.conversation().busy();
        let under = [
            (doing::SHIP, Way::Ship),
            (doing::FIX_AFTER_MERGE, Way::Fix),
            (doing::LEAVE_AFTER_MERGE, Way::Leave),
            (doing::MARK_DONE, Way::Done),
            (doing::KEEP, Way::Keep),
        ];
        let props = SettleWaysProps {
            done_hint: way.done.then(|| board.done_hint.into()),
            keep_hint: way.keep.then(|| board.keep_hint.into()),
            ship_hint: way
                .ship
                .map(|commits| shared.ship.hint(commits, way.reviewed).into()),
            fix_hint: way
                .found
                .as_ref()
                .map(|found| shared.after_merge.fix_hint(found).into()),
            leave_hint: way
                .found
                .as_ref()
                .map(|_| shared.after_merge.leave_hint.into()),
            busy: under
                .into_iter()
                .find(|(key, _)| busy.contains(key))
                .map(|(_, way)| way),
            place: WaysPlace::Header,
        };
        let does = |act: fn(&TaskModel)| {
            let model = self.model.clone();
            move |_: &mut Window, _: &mut App| act(&model)
        };
        let mut ways = SettleWays::new("settle", props);
        if way.found.is_some() {
            ways = ways
                .on_fix(does(TaskModel::fix_after_merge))
                .on_leave(does(TaskModel::leave_after_merge));
        }
        if way.ship.is_some() {
            ways = ways.on_ship(does(TaskModel::ship));
        }
        if way.done {
            ways = ways.on_done(does(TaskModel::mark_done));
        }
        if way.keep {
            ways = ways.on_keep(does(TaskModel::keep));
        }
        Some(ways)
    }

    /// What else it can do, each in its menu only when it applies.
    fn menu(&self, head: &ThreadSnapshot, cx: &mut Context<TaskScreen>) -> TaskMenu {
        type Act = Rc<dyn Fn(&mut Window, &mut App)>;
        let task = &head.task;
        let can = |action: TaskAction| task.actions.contains(&action);
        let settled = task.phase == Some(TaskPhase::Settled);
        let me = cx.entity().downgrade();
        let does = |act: fn(&TaskModel)| -> Option<Act> {
            let model = self.model.clone();
            Some(Rc::new(move |_: &mut Window, _: &mut App| act(&model)))
        };
        let here = |act: fn(&mut TaskScreen, &mut Context<TaskScreen>)| -> Option<Act> {
            let me = me.clone();
            Some(Rc::new(move |_: &mut Window, cx: &mut App| {
                let _ = me.update(cx, act);
            }))
        };
        let drafts: Vec<String> = task
            .changes
            .iter()
            .filter(|one| !settled && one.state.as_str() == "open" && one.draft)
            .map(|one| one.url.clone())
            .collect();
        let shelves = !settled
            && (task.scratch == Some(true)
                || (task.kind == Some(althar_contract::TaskKind::Plain)
                    && task.changes.is_empty()));
        let scratch = task.scratch == Some(true);
        let props = TaskMenuProps {
            toward: task.toward.clone().map(Into::into),
            merged: can(TaskAction::LeaveOut),
            conflicts: (!settled).then_some(ConflictsProps {
                choice: match task.resolve_conflicts.task {
                    None => TaskConflicts::Project,
                    Some(true) => TaskConflicts::On,
                    Some(false) => TaskConflicts::Off,
                },
                project: task.resolve_conflicts.project,
            }),
            allow_everything: (!settled).then_some(AllowEverythingProps {
                on: task.allow_everything.task,
                project: task.allow_everything.project,
            }),
            shelf: shelves.then_some(ShelfProps {
                to: if scratch {
                    ShelfTo::Board
                } else {
                    ShelfTo::Scratch
                },
            }),
            ..TaskMenuProps::default()
        };
        let plan = task.plan_id.clone().filter(|_| can(TaskAction::Start));
        let (starts, marks, saves) = (self.model.clone(), self.model.clone(), self.model.clone());
        let (resolving, allowing) = (self.model.clone(), self.model.clone());
        let title: String = {
            let units: Vec<u16> = task.title.encode_utf16().take(40).collect();
            String::from_utf16_lossy(&units)
        };
        let handlers = TaskMenuHandlers {
            on_rename: here(|this, cx| {
                this.renaming = true;
                cx.notify();
            }),
            on_start_now: plan.map(|plan| {
                Rc::new(move |_: &mut Window, _: &mut App| starts.start_plan(&plan)) as Act
            }),
            on_mark_ready: (!drafts.is_empty()).then(|| {
                Rc::new(move |_: &mut Window, _: &mut App| marks.mark_ready(&drafts)) as Act
            }),
            on_attach: (can(TaskAction::Abandon)
                && !settled
                && task.review.is_none()
                && task.worktree.is_some())
            .then(|| {
                here(|this, cx| {
                    this.conversation().dismiss_error();
                    this.attaching = Some(String::new());
                    cx.notify();
                })
            })
            .flatten(),
            on_make_change: (task.to_change == Some(true))
                .then(|| does(TaskModel::make_change))
                .flatten(),
            on_change_team: self
                .model
                .on_board(&task.id)
                .is_some_and(|task| team_change_of(&task).is_some())
                .then(|| {
                    here(|this, cx| {
                        let task = this.model.head().map(|head| head.task.id.clone());
                        this.team = task.and_then(|task| this.model.change_team(&task, false));
                        cx.notify();
                    })
                })
                .flatten(),
            on_save_preset: Some(Rc::new(move |_: &mut Window, _: &mut App| {
                saves.save_preset(&title)
            })),
            on_shelf_move: shelves
                .then(|| {
                    if scratch {
                        does(|model| model.shelve(false))
                    } else {
                        does(|model| model.shelve(true))
                    }
                })
                .flatten(),
            on_stop: can(TaskAction::Stop)
                .then(|| does(TaskModel::stop))
                .flatten(),
            on_resume: can(TaskAction::Resume)
                .then(|| does(TaskModel::resume))
                .flatten(),
            on_abandon: (can(TaskAction::Abandon) || can(TaskAction::LeaveOut))
                .then(|| {
                    here(|this, cx| {
                        this.conversation().dismiss_error();
                        this.abandoning = Some(Abandoning::default());
                        cx.notify();
                    })
                })
                .flatten(),
            on_reopen: can(TaskAction::Reopen)
                .then(|| does(TaskModel::reopen))
                .flatten(),
            on_rules: here(|this, cx| this.rules(cx)),
            on_conflicts_change: (!settled).then(|| {
                Rc::new(move |choice: TaskConflicts, _: &mut Window, _: &mut App| {
                    resolving.set_resolve_conflicts(match choice {
                        TaskConflicts::Project => None,
                        TaskConflicts::On => Some(true),
                        TaskConflicts::Off => Some(false),
                    })
                }) as _
            }),
            on_allow_everything_change: (!settled).then(|| {
                Rc::new(move |on: bool, _: &mut Window, _: &mut App| {
                    allowing.set_allow_everything(on)
                }) as _
            }),
            ..TaskMenuHandlers::default()
        };
        TaskMenu::new("task-menu", props).handlers(handlers)
    }

    /// The bar is the header: the way back and which task, then where it stands, its faces and what it opens.
    fn bar(
        &self,
        head: &Rc<ThreadSnapshot>,
        items: &[ThreadItem],
        now: Timestamp,
        run: Option<AnyElement>,
        cx: &mut Context<TaskScreen>,
    ) -> TitleBar {
        let names = self.model.names();
        let agents = self.model.agents().unwrap_or_default();
        let at = now.to_string();
        let standing = status_of(
            head,
            items,
            &StandingBy {
                agent_name: &|id| {
                    agents
                        .iter()
                        .find(|agent| agent.id == id)
                        .map_or_else(|| id.to_owned(), |agent| agent.name.clone())
                },
                place: crate::shared::words::device().this,
                merge_waits: &waits_as_read,
                clock: &|iso| clock(iso, now),
            },
        );
        let lead = lead_name(&self.model, head);
        let steps = steps_of(head, &lead, &|agent, model| {
            names.model(Some(agent), model, None).name
        });
        let graph = head
            .task
            .graph
            .as_ref()
            .is_some_and(|graph| !graph.is_empty());
        let face = self.shown_face(head);
        let faces: Vec<SegmentedOption> = Face::ALL
            .into_iter()
            .filter(|face| *face != Face::Graph || graph)
            .map(|face| SegmentedOption {
                value: face.id().into(),
                label: face.label().into(),
                kbd: Some(face.key().into()),
                icon: None,
                disabled: false,
                tooltip: None,
                dot: None,
                dot_label: None,
            })
            .collect();
        let props = TaskHeaderProps {
            title: head.task.title.clone().into(),
            status: Some(kit_status(standing.status)),
            state: Some(standing.state.into()),
            why: standing.why.map(Into::into),
            steps: steps
                .into_iter()
                .map(|step| TaskHeaderStep {
                    label: step.label.into(),
                    state: match step.stands {
                        StepStands::Done => TrackStep::Done,
                        StepStands::Now => TrackStep::Now,
                        StepStands::Todo => TrackStep::Next,
                    },
                    who: step.who.into(),
                })
                .collect(),
            took: took_of(head, &at).map(Into::into),
            elapsed: elapsed_of(head, items, &at).map(Into::into),
            faces,
            face: Some(face.id().into()),
        };
        let me = cx.entity().downgrade();
        let faced = me.clone();
        let mut header = TaskHeader::new(
            "task-header",
            head.task.title.clone(),
            kit_status(standing.status),
        )
        .props(props)
        .on_face(move |face, _, cx| {
            let _ = faced.update(cx, |this, cx| {
                if let Some(face) = Face::of(&face) {
                    this.set_face(face, cx);
                }
            });
        });
        if let Some(run) = run {
            header = header.action(run);
        }
        header = header.action(self.menu(head, cx));
        let waited_by = self.waited_by(head);
        let waits = self.waits(head);
        // Finished and the person's to settle: Done and Keep for later, inside where it stands; else who waits for it.
        if let Some(settling) = self.settling(head) {
            header = header.beside(settling);
        } else if waits.is_none() && !waited_by.is_empty() {
            header = header.beside(TaskWaitedBy::new("task-waited-by", waited_by.clone()));
        }
        if let Some(waits_for) = waits {
            let plan = head
                .task
                .plan_id
                .clone()
                .filter(|_| head.task.actions.contains(&TaskAction::Start));
            let starts = self.model.clone();
            header = header.waits(HeaderWaits {
                waits_for,
                waited_by,
                on_start_now: plan.map(|plan| {
                    Rc::new(move |_: &mut Window, _: &mut App| starts.start_plan(&plan))
                        as Rc<dyn Fn(&mut Window, &mut App)>
                }),
            });
        }
        let (backs, renames, edits) = (me.clone(), self.model.clone(), me);
        let crumb = BackCrumb::new("task-crumb", head.project.name.clone(), move |_, cx| {
            let _ = backs.update(cx, |this, cx| this.back(cx));
        })
        .props(BackCrumbProps {
            to: head.project.name.clone().into(),
            kbd: Some(words().app.task.view.back_key.into()),
            title: Some(head.task.title.clone().into()),
            shown: Some(head.task.title.clone().into()),
            title_level: Some(1),
            max_length: Some(TITLE_LENGTH),
            editing: Some(self.renaming),
            ..BackCrumbProps::default()
        })
        .on_rename(move |title, _, _| renames.rename(title))
        .on_editing_change(move |editing, _, cx| {
            let _ = edits.update(cx, |this, cx| {
                this.renaming = editing;
                cx.notify();
            });
        });
        TitleBar::new(
            "task-bar",
            TitleBarProps {
                lights: Lights::None,
                ..TitleBarProps::default()
            },
        )
        .child(crumb)
        .end(header)
    }

    /// The face on show: the Graph's only where it has rounds of work to draw.
    fn shown_face(&self, head: &ThreadSnapshot) -> Face {
        let graph = head
            .task
            .graph
            .as_ref()
            .is_some_and(|graph| !graph.is_empty());
        match self.face() {
            Face::Graph if !graph => Face::Talk,
            face => face,
        }
    }

    /// What it made: its change and what it can do with it, or, before it made anything, what is true of it.
    fn outputs_face(
        &self,
        head: &ThreadSnapshot,
        items: &[ThreadItem],
        cx: &mut Context<TaskScreen>,
    ) -> AnyElement {
        let face = el(&STYLES, "outputsFace");
        let names = self.model.names();
        if !has_outputs(&head.task) && head.usage.as_deref().unwrap_or_default().is_empty() {
            let lead = head.session.as_ref().map_or_else(
                || words().app.task.view.lead.to_owned(),
                |session| {
                    let model = self.model.lead_model(session);
                    names
                        .model(Some(&session.agent_id), model.as_deref(), None)
                        .name
                },
            );
            let nothing = nothing_of(head, &lead);
            let looked = looked_of(head.task.worktree.as_deref(), items);
            return face
                .element(NoOutputs::new(
                    "no-outputs",
                    NoOutputsProps {
                        title: nothing.title.into(),
                        note: Some(nothing.note.into()),
                        working: nothing.working,
                        looked: looked.into_iter().map(Into::into).collect(),
                        heading_level: None,
                    },
                ))
                .into_any_element();
        }
        let me = cx.entity().downgrade();
        let tell = Rc::new(move |words: String, _: &mut Window, cx: &mut App| {
            let _ = me.update(cx, |this, cx| {
                let sending = this.model.send(&words, false, None, Default::default());
                this.model.scope().detach(async move {
                    sending.await;
                });
                cx.notify();
            });
        });
        let goes = self.goes.clone();
        let place = workspace_name(self.workspace != althar_client::HERE, None).name;
        face.element(outputs(&Shown {
            head,
            items,
            model: &self.model,
            names: &names,
            saved: &self.saved,
            place: &place,
            on_file: None,
            tell,
            on_connect: Rc::new(move |_, cx| {
                goes.tell(Going::OpenSettings(Some("connections".into())), cx)
            }),
        }))
        .into_any_element()
    }

    /// Abandoning it asks first, saying what happens to its worktree and branch, and offering to close its pull requests.
    fn abandon_dialog(
        &self,
        head: &ThreadSnapshot,
        cx: &mut Context<TaskScreen>,
    ) -> Option<AbandonTask> {
        let abandoning = self.abandoning.as_ref()?;
        let task = &head.task;
        let open: Vec<_> = task
            .changes
            .iter()
            .filter(|one| one.state.as_str() == "open")
            .collect();
        let merged = task
            .changes
            .iter()
            .rev()
            .find(|one| one.state.as_str() == "merged")
            .filter(|_| task.actions.contains(&TaskAction::LeaveOut));
        let props = AbandonTaskProps {
            worktree: task.worktree.as_deref().map(|at| short_folder(at).into()),
            branch: task.branch.clone().map(Into::into),
            changes: open
                .iter()
                .map(|one| AbandonChange {
                    id: one.url.clone().into(),
                    name: format!("{} {}{}", one.noun, one.prefix, one.number.get()).into(),
                    host: crate::shared::words::product_name(one.product).into(),
                })
                .collect(),
            abandoned: abandoning.abandoned,
            merged: merged.map(|one| AbandonMerged {
                name: format!("{} {}{}", one.short, one.prefix, one.number.get()).into(),
                commits: task
                    .unshipped
                    .as_ref()
                    .map_or(0, |unshipped| unshipped.commits as u32),
            }),
            busy: self.conversation().busy().contains(presses::ABANDON),
            error: self.conversation().error().map(Into::into),
            final_: false,
        };
        let named: Vec<(String, String)> = open
            .iter()
            .map(|one| {
                (
                    one.url.clone(),
                    format!("{} {}{}", one.short, one.prefix, one.number.get()),
                )
            })
            .collect();
        let me = cx.entity().downgrade();
        let (closes, model) = (me.clone(), self.model.clone());
        let mut dialog = AbandonTask::new("abandon-task", props)
            .on_abandon(move |choices, _, cx| {
                let close: Vec<ToClose> = named
                    .iter()
                    .filter(|(url, _)| choices.close.iter().any(|one| one.as_ref() == url))
                    .map(|(url, name)| ToClose {
                        url: url.clone(),
                        name: name.clone(),
                        delete_branch: choices.delete_branch.iter().any(|one| one.as_ref() == url),
                    })
                    .collect();
                let going = model.abandon(close);
                let _ = me.update(cx, |_, cx| {
                    cx.spawn(async move |this, cx| {
                        let abandoned = going.await;
                        let _ = this.update(cx, |this, cx| {
                            if !abandoned {
                                return;
                            }
                            // One its host wouldn't close stays offered, with why.
                            this.abandoning = this
                                .conversation()
                                .error()
                                .map(|_| Abandoning { abandoned: true });
                            cx.notify();
                        });
                    })
                    .detach();
                });
            })
            .on_close(move |_, cx| {
                let _ = closes.update(cx, |this, cx| {
                    this.abandoning = None;
                    cx.notify();
                });
            });
        // Commits that wait for Ship: settling asks first, Ship them or leave them on the branch.
        if let Some(held) = &task.held {
            let (me, model) = (cx.entity().downgrade(), self.model.clone());
            dialog = dialog.held(held.commits.get() as u32, move |_, cx| {
                model.ship();
                let _ = me.update(cx, |this, cx| {
                    this.abandoning = None;
                    cx.notify();
                });
            });
        }
        Some(dialog)
    }

    fn attach_dialog(&self, cx: &mut Context<TaskScreen>) -> Option<AttachPullRequest> {
        let value = self.attaching.clone()?;
        let me = cx.entity().downgrade();
        let (closes, model) = (me.clone(), self.model.clone());
        Some(
            AttachPullRequest::new(
                "attach-pull-request",
                AttachPullRequestProps {
                    start: None,
                    default_value: value.into(),
                    busy: self.conversation().busy().contains(presses::ATTACH),
                    error: self.conversation().error().map(Into::into),
                },
            )
            .on_attach(move |pull_request, start, _, cx| {
                let going = model.attach(pull_request, start);
                let _ = me.update(cx, |_, cx| {
                    cx.spawn(async move |this, cx| {
                        if going.await {
                            let _ = this.update(cx, |this, cx| {
                                this.attaching = None;
                                cx.notify();
                            });
                        }
                    })
                    .detach();
                });
            })
            .on_close(move |_, cx| {
                let _ = closes.update(cx, |this, cx| {
                    this.attaching = None;
                    cx.notify();
                });
            }),
        )
    }

    /// c, o and g switch the faces, and Escape goes back to the project: never while typing, or with something else open.
    fn key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<TaskScreen>,
    ) {
        if self.pressed(&event.keystroke, window, cx) {
            cx.stop_propagation();
        }
    }

    /// Does what a key of the screen's does, wherever the focus is but where something is typed: whether it was one.
    pub fn pressed(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<TaskScreen>,
    ) -> bool {
        // The terminal's key, wherever the focus is: in the terminal too, and in what is typed.
        if FootView::is_key(keystroke)
            && let Some(foot) = self.foot.clone()
        {
            foot.update(cx, |foot, cx| foot.pressed(keystroke, window, cx));
            return true;
        }
        let modifiers = keystroke.modifiers;
        if self.within || modifiers.control || modifiers.alt || modifiers.platform {
            return false;
        }
        // Never while something is typed, or with something else open.
        if self.abandoning.is_some()
            || self.team.is_some()
            || self.model.turn_undo().asked().is_some()
            || self.attaching.is_some()
            || self.renaming
            || taken(window, cx)
        {
            return false;
        }
        let graph = self.model.head().is_some_and(|head| {
            head.task
                .graph
                .as_ref()
                .is_some_and(|graph| !graph.is_empty())
        });
        match keystroke.key.as_str() {
            // What is open beside it closes first.
            "escape" if self.code.close() => {}
            // Back to the project with nothing focused: a button that has the keys keeps the person here.
            "escape" if window.focused(cx).is_none() => self.back(cx),
            "c" => self.set_face(Face::Talk, cx),
            "o" => self.set_face(Face::Out, cx),
            "g" if graph => self.set_face(Face::Graph, cx),
            _ => return false,
        }
        true
    }

    /// Opens on the face its state says, once its head is first read: read once, so it never moves under the person.
    fn open(&mut self, head: &ThreadSnapshot) {
        if self.face.is_some() {
            if self.permitting
                && !calls_of(head).any(|call| call.kind == AttentionRequestKind::Permission)
            {
                // Those answered, one that comes later is like any other: it takes no focus from what is typed.
                self.permitting = false;
            }
            return;
        }
        self.asking = calls_of(head)
            .find(|call| call.kind == AttentionRequestKind::Question)
            .map(|call| call.id.clone());
        self.permitting = self.asking.is_none()
            && calls_of(head).any(|call| call.kind == AttentionRequestKind::Permission);
        self.face = Some(opening_face(head));
    }
}

impl TaskScreen {
    /// The project's runs and terminals, along the foot; a new terminal opens in this task's worktree.
    fn foot(&mut self, head: &ThreadSnapshot, cx: &mut Context<TaskScreen>) -> Entity<FootView> {
        let at = FootAt {
            task_id: Some(head.task.id.clone()),
            place: head.task.title.clone(),
        };
        if let Some(foot) = &self.foot {
            foot.update(cx, |foot, _| foot.set_at(at));
            return foot.clone();
        }
        let workspace = self.live.read(cx).workspace().clone();
        let (project, saved) = (head.project.id.clone(), self.saved.clone());
        let (task, model) = (head.task.id.clone(), self.model.clone());
        // This task's run again, its card in this thread; another's, from the line.
        let again = Rc::new(move |launch: &Launch, _: &mut App| {
            let mine = launch.task_id.as_ref() == Some(&task);
            if mine {
                model.run_project(launch.runnable_id.as_deref());
            }
            mine
        });
        let foot = cx.new(|cx| FootView::new(&workspace, &project, at, &saved, None, again, cx));
        self.foot = Some(foot.clone());
        foot
    }
}

impl Render for TaskScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<TaskScreen>) -> impl IntoElement {
        if let Some(thread) = self.thread.clone() {
            self.model.read(&thread);
        }
        let now = Timestamp::now();
        let Some(head) = self.model.head() else {
            // Its thread's shape while it is read, where it will be; or why it couldn't be.
            let reading = match self.conversation().error() {
                None => el(&STYLES, "reading").element(ThreadMeasure::new().child(
                    ThreadSkeleton::new("task-reading", words().app.shared.pending.thread),
                )),
                Some(error) => {
                    el(&STYLES, "loading").element(althar_kit::primitives::Problem::new(
                        "task-read-failed",
                        SharedString::from(error),
                    ))
                }
            };
            return window_of(
                reading.into_any_element(),
                Vec::new(),
                None,
                &self.focus,
                cx,
            );
        };
        if self.project.as_deref() != Some(head.project.id.as_str()) {
            self.project = Some(head.project.id.clone());
            self.hold();
        }
        self.open(&head);
        self.ticks.shown(self.shown, self.model.moves(&head));
        let items = self.model.items();
        let (run, ran) = match self.draw_runs(&head, &now.to_string(), cx) {
            Some(drawn) => (Some(drawn.button), drawn.over),
            None => (None, None),
        };
        let bar = self.bar(&head, &items, now, run, cx);
        let shown = match self.within {
            true => Face::Talk,
            false => self.shown_face(&head),
        };
        let face = match shown {
            Face::Talk => self.conversation_face(&head, &items, now, window, cx),
            Face::Out => self.outputs_face(&head, &items, cx),
            Face::Graph => self.graph_face(&head, &items, now, cx),
        };
        // Inside another screen, the runs along the foot are that screen's.
        let mut over: Vec<AnyElement> = match self.within {
            true => Vec::new(),
            false => vec![self.foot(&head, cx).into_any_element()],
        };
        over.extend(
            self.abandon_dialog(&head, cx)
                .map(IntoElement::into_any_element),
        );
        over.extend(self.attach_dialog(cx).map(IntoElement::into_any_element));
        if let Some(asked) = self.model.turn_undo().asked() {
            over.push(undo_dialog(&self.model, asked).into_any_element());
        }
        over.extend(ran);
        // Saved, or closed: it goes.
        if let Some(team) = self.team.take_if(|team| team.closed()) {
            self.saved_team(&team, &items);
        }
        if let Some(team) = &self.team {
            let models = self.model.models();
            let dialog = team_dialog(
                team,
                self.model.on_board(team.task_id()).as_ref(),
                &self.model.agents().unwrap_or_default(),
                models.as_deref().map_or(&[], Vec::as_slice),
                &self.saved,
            );
            over.push(dialog.into_any_element());
        }
        let bar = (!self.within).then(|| bar.into_any_element());
        window_of(face, over, bar, &self.focus, cx)
    }
}

/// Asks before the thread goes back to before a message, saying why where it couldn't.
fn undo_dialog(model: &Rc<TaskModel>, asked: Asked) -> UndoTurnDialog {
    let (undoes, closes) = (model.clone(), model.clone());
    let mut dialog = UndoTurnDialog::new(
        "undo-turn",
        asked.prompt,
        move |_, _| undoes.turn_undo().undo(&undoes.items()),
        move |_, _| closes.turn_undo().close(),
    )
    .busy(asked.busy);
    if let Some(refused) = asked.refused {
        dialog = dialog
            .error(refused.message)
            .error_files(refused.files.into_iter().map(Into::into).collect());
        if let Some(why) = refused.why {
            dialog = dialog.error_kind(match why {
                RefusedFor::Edited => ErrorKind::Edited,
                RefusedFor::Staged => ErrorKind::Staged,
            });
        }
    }
    dialog
}

/// The task's window: its bar, the face under it, and what is open over both.
fn window_of(
    face: AnyElement,
    over: Vec<AnyElement>,
    bar: Option<AnyElement>,
    focus: &FocusHandle,
    cx: &mut Context<TaskScreen>,
) -> AnyElement {
    let mut window: El = el(&STYLES, "window");
    if let Some(bar) = bar {
        window = window.element(bar);
    }
    window = window.element(face);
    for one in over {
        window = window.element(one);
    }
    div()
        .id("task")
        .size_full()
        .track_focus(focus)
        .on_key_down(cx.listener(TaskScreen::key_down))
        .child(window)
        .into_any_element()
}
