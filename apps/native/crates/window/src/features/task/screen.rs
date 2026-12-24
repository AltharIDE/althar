//! A task's screen (the renderer's `TaskScreen` and `TaskView`): the way back and which task, where it stands, its faces
//! and what it opens, in one bar; under it the face on show, its conversation with the composer that talks to its lead,
//! or what it made.
//!
//! Its rounds are made again only as what they are made of moves: its items, its head, a word streamed, or the minute
//! (the second, while its clock runs). Hidden, it reads nothing and makes nothing.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use althar_client::reads::{Watch, keys};
use althar_contract::{
    AppSettings, AttachmentKind, AttentionRequestKind, ConnectionList, HeardAttentionRequest,
    Launch, NoticeItemContentStepKind, ProjectList, Service, TaskAction, TaskKind, TaskPhase,
    ThreadItem, ThreadSnapshot,
};
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::TaskStatus as KitStatus;
use althar_kit::foundations::vocabulary::TrackStep;
use althar_kit::motion::typed_title::typed_title;
use althar_kit::primitives::{
    Align, Button, ButtonSize, Menu, MenuItem, SegmentedOption, SplitButton,
};
use althar_kit::text::{Selection, selectable};
use althar_kit_board::{Place as WaysPlace, SettleWays, SettleWaysProps, Way};
use althar_kit_chrome::abandon_task::{
    AbandonChange, AbandonTask, AbandonTaskProps, Merged as AbandonMerged,
};
use althar_kit_chrome::attach_pull_request::{
    AttachPullRequest, AttachPullRequestProps, StartFrom,
};
use althar_kit_chrome::back_crumb::{BackCrumb, BackCrumbProps};
use althar_kit_chrome::task_header::{HeaderWaits, TaskHeader, TaskHeaderProps, TaskHeaderStep};
use althar_kit_chrome::task_menu::move_task::MoveTaskDialog;
use althar_kit_chrome::task_menu::{
    AllowEverythingProps, ConflictsProps, RunsOnProps, ShelfProps, ShelfTo, TaskConflicts,
    TaskMenu, TaskMenuHandlers, TaskMenuProps, TaskMenuTextOverride, TaskPlaceOption,
};
use althar_kit_chrome::task_waits::{TaskWaitedBy, WaitedByTask, WaitsForTask};
use althar_kit_chrome::title_bar::{Lights, TitleBar, TitleBarProps};
use althar_kit_composer::model_browser::ModelBrowser;
use althar_kit_outputs::{NoOutputs, NoOutputsProps};
use althar_kit_reads::shell::{CanvasRef, ThreadShell, ThreadShellProvider};
use althar_kit_thread::part::Held;
use althar_kit_thread::task_face::{TaskFace, clear};
use althar_kit_thread::thread::ThreadMeasure;
use althar_kit_thread::thread_skeleton::ThreadSkeleton;
use althar_kit_thread::undo_turn::{ErrorKind, UndoTurnDialog};
use althar_kit_thread::virtual_blocks::{
    Block as KitBlock, Blocks, DrawnOf, Ending, SaysItself, VirtualBlocks,
};
use althar_store::screens::{Board, Thread};
use althar_store::wire::CollectionKey;
use althar_words::words;
use futures_lite::future::BoxedLocal;
use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, Context, Entity, FocusHandle, InteractiveElement,
    IntoElement, KeyDownEvent, Keystroke, ListOffset, ListScrollEvent, ListState, ParentElement,
    Render, SharedString, Styled, Subscription, Task, WeakEntity, Window, div, px,
};
use jiff::Timestamp;

use super::calls_view::{CallAct, OnCall, Take, calls};
use super::changes::ran_last;
use super::changes_view::{OpenPath, OpensIn, changes, editor_line};
use super::chosen_faces::{choose_face, chosen_face};
use super::composer_view::{AsideParts, ComposerPane, Ways, lead_name};
use super::computer_view::ComputerHere;
use super::graph::task_graph_of;
use super::graph_view;
use super::helper_work::HelperWork;
use super::issues::waiting_issues;
use super::limits::FreshLimits;
use super::model::{TaskModel, ToClose, doing, presses};
use super::moving;
use super::no_outputs::{looked_of, nothing_of};
use super::opening_view::{file_all, issues, reach};
use super::outcome::outcome_of;
use super::outputs::has_outputs;
use super::outputs_view::{PutOn, Shown, outputs};
use super::parts_view::{Act, PartsActions, task_parts};
use super::review_outcomes::ReviewOutcomes;
use super::rounds_view::{
    DrawnBlock, Revealed, Reviewing, Rounds, Started, items_in, reviewing_line,
};
use super::small_change::{self, Findings};
use super::small_change_view::{self, planned};
use super::standing::{
    Face, StandingBy, StepStands, calls_of, elapsed_of, opening_face, status_of, steps_of, took_of,
};
use super::started_view::{Opens, board_of, counts_down, started_chip, started_part};
use super::stuck_view::StuckBy;
use super::turn_undo::{Asked, RefusedFor};
use crate::data::merges::merge_standing_of;
use crate::features::browser::host::{hide, links, open_run, opens, opens_links, reopen, toggle};
use crate::features::browser::opener::{
    ConversationRuns, Links, PageRun, is_local_address, run_cards_of,
};
use crate::features::canvases::arrivals::Arrivals;
use crate::features::canvases::draft_versions::DraftVersions;
use crate::features::canvases::model::OpenCanvas;
use crate::features::canvases::opening::ask_to_open;
use crate::features::canvases::view::{CanvasDraft, CanvasScreen};
use crate::features::connections::panel_view::connect_panel;
use crate::features::connections::walk::{Connect, Opens as Walks};
use crate::features::finder::reveal_search::{Hears, on_wanted, take_for};
use crate::features::foot::view::{FootAt, FootView, OnHelp};
use crate::features::project::talk_view::PILL;
use crate::features::project::worker_placement::{worker_name, worker_name_of};
use crate::features::report::words::About;
use crate::features::runs::dialogs_view::{RunDialog, RunDialogs};
use crate::features::runs::model::{RunsModel, with_ask};
use crate::features::runs::running::{Have, Running, RunsFor};
use crate::features::runs::running_view::{RunsDrawn, RunsView};
use crate::features::team::{ChangeTeam, can_hold, team_change_of, view::team_dialog};
use crate::host::{Hosted, WorkerCopies};
use crate::model::{Scope, State, moved};
use crate::models::{Earlier, task_of_thread};
use crate::navigation::ProjectSearch;
use crate::navigation::{At as Where, Place};
use crate::shared::calls::reply_of;
use crate::shared::cards::put_on_host::{
    HostConnection, PutOnHost, host_choices, service_of_product, thing_on,
};
use crate::shared::cards::run_of::{RunOpen, fix_of, printed_by};
use crate::shared::code::open_in::{
    At, Editor, EditorChoice, EditorKept, Editors, WorkspaceEditors, text_in, text_more,
};
use crate::shared::code::picture_view::pictures;
use crate::shared::code::view::{CodeBeside, Steps, editors_elsewhere, steps};
use crate::shared::composer::comments::CommentOn;
use crate::shared::composer::drafts::{Drafts, draft_key};
use crate::shared::conversation::Conversation;
use crate::shared::conversation::moving::{messages_of, moving};
use crate::shared::conversation::quote_selected::quote_selected;
use crate::shared::dictation::Voice;
use crate::shared::models::browser::{Browse, Browsing as TeamModels, ModelsBrowser};
use crate::shared::models::catalog::on_worker;
use crate::shared::models::catalog::{Keeping, ModelPrefs, catalog_of};
use crate::shared::models::view::{OnChoice, worker_choice};
use crate::shared::tasks::TaskStatus;
use crate::shared::tasks::{Waiting, open_blockers};
use crate::shared::thread::artifact_view::newest_in_rounds;
use crate::shared::thread::blocks::Block;
use crate::shared::thread::host_view::{KeptShell, ThreadHost};
use crate::shared::thread::kit;
use crate::shared::thread::rounds::{RoundAtWork, RoundBlock};
use crate::shared::thread::rows::RowsOf;
use crate::shared::thread::view::{
    Answering, DrawSmall, Draws, PartReads, ThreadAct, Trusting, earlier_turns,
};
use crate::shared::thread::workbench_view::{Benches, OverBoard};
use crate::shared::thread::writing::{Heard, Streams as Writing};
use crate::shared::ticks::Ticks;
use crate::shared::window::preferences::{PreferenceStore, PreferencesModel};
use crate::shared::window::read_failed::read_failed;
use crate::shared::words::{MINUTE, SECOND, WorkspaceName, clock, short_folder, workspace_name};
use crate::state::Saved;
use crate::styles;
use crate::views::live::{Holds, Live, Streams, scope};
use crate::views::parts;
use crate::views::{Goes, Going, taken, typed};

pub(super) static STYLES: Module = styles::module("renderer/features/task/Task.module.css");

/// How long a title may be, as the runtime keeps it.
const TITLE_LENGTH: usize = 60;

/// How many earlier pages are read, at most, looking for an item the person is taken to: a hundred items each.
const PAGES: usize = 10;

/// What a page read is given to be drawn, before its item is looked for.
const FRAME: std::time::Duration = std::time::Duration::from_millis(50);

/// Every model a stuck step can be handed to: but the one that failed it, by its key.
struct Browsing {
    without: Option<String>,
    take: Take,
}

/// Whether what it changed was being looked at as it was last drawn.
#[derive(Clone, Copy, Debug, Default)]
struct ReadsFiles {
    task: bool,
    outputs: bool,
    changes: bool,
}

/// Its abandoning, asked first.
#[derive(Clone, Debug, Default)]
struct Abandoning {
    /// Abandoned, the pull requests it was to close may still be open, and are offered again.
    abandoned: bool,
}

/// Attaching it to a pull request asks which; then, where its branch isn't based on that one's head, whether to start it
/// there.
#[derive(Clone, Debug, Default)]
struct Attaching {
    value: String,
    start: Option<StartFrom>,
}

/// What its rounds were last made of.
#[derive(PartialEq)]
struct MadeOf {
    head: *const ThreadSnapshot,
    items: *const Vec<ThreadItem>,
    /// Counts each word streamed or line printed, and each press shown.
    heard: (u64, u64),
    pending: bool,
    tick: i64,
}

impl MadeOf {
    /// Whether all but what streams is as it was.
    fn but_streams(&self, now: &MadeOf) -> bool {
        let streams = (self.heard.0, now.heard.1);
        *now == MadeOf {
            heard: streams,
            ..*self
        }
    }
}

/// What a row of its thread is drawn from.
struct Row {
    of: Rc<RowsOf<ThreadSnapshot, Vec<ThreadItem>>>,
    /// Its own block, and no other of the thread's: a row keeps what it was measured from for as long as the thread is open.
    block: DrawnBlock,
    /// The review last shown, opened in the thread, and how often one was.
    revealed: Option<(String, usize)>,
}

impl PartialEq for Row {
    fn eq(&self, other: &Row) -> bool {
        self.of == other.of && self.says_the_same(other)
    }
}

impl SaysItself for Row {
    fn says_the_same(&self, other: &Row) -> bool {
        self.block == other.block && self.revealed == other.revealed
    }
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
    /// Its worker's files being copied here.
    copying: bool,
    /// What it built, run with no agent; none until its task is read, and for a review, which runs nothing of what it
    /// reads.
    runs: Option<RunsView>,
    thread_id: String,
    workspace: String,
    /// Its workspace's name, where that is another computer's.
    away: Option<String>,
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
    /// Its project's board, as it was last drawn with.
    board: Option<Arc<Board>>,
    /// A task its lead started counts down to starting.
    counting: bool,
    shown: bool,
    views_made: u64,
    blocks: Blocks,
    /// The words selected in its thread.
    selection: Entity<Selection>,
    /// And those selected in its Outputs.
    outputs_words: Entity<Selection>,
    rounds: Option<Rc<Rounds>>,
    made_of: Option<MadeOf>,
    /// What of them streams, and how many rounds were made again alone as a word came in.
    streams_in: Option<Writing<RoundAtWork>>,
    rounds_made: u64,
    /// Told how often anything it hears moved.
    heard: u64,
    /// What streams on it, which it draws alone.
    streams: Entity<Streams>,
    /// Its composer's dictation: read there, each letter written would draw the thread too.
    voice: Option<Voice>,
    parts: PartReads,
    /// The code its lead names, and the file open beside its thread.
    opened: ThreadHost,
    /// What is open beside it, and how wide.
    benches: Benches,
    /// The canvases it was known to hold, for one its lead opens as it arrives.
    arrivals: Arrivals,
    draft_versions: DraftVersions,
    /// The face shown: the one the task's state opened on, read once, so it never moves under the person; then theirs.
    face: Option<Face>,
    asking: Option<String>,
    permitting: bool,
    answers: BTreeMap<String, Answering>,
    /// Bots trusted from the thread, by the item each spoke in.
    trusting: BTreeMap<String, Trusting>,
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
    /// Every model, behind the team dialog's pickers.
    team_models: TeamModels,
    attaching: Option<Attaching>,
    helpers: HelperWork,
    outcomes: ReviewOutcomes,
    revealed: Revealed,
    /// An item the person is taken to once the conversation is drawn.
    revealing: Option<String>,
    limits: FreshLimits,
    /// Its one repository, only on this computer, being put on a host.
    putting: State<Option<Rc<PutOnHost>>>,
    connections: Watch<ConnectionList>,
    /// A service being connected beside its outputs.
    connecting: State<Option<Rc<Connect>>>,
    host: Hosted,
    /// Every model a stuck step can be handed to, over the window.
    browsing: Option<Browsing>,
    browser: ModelsBrowser,
    /// A move whose lead needs another model there, asked first.
    moving: Option<moving::Asking>,
    /// The editors here that open the task's folder, by the task they are of.
    editors: Option<(String, Editors)>,
    choice: Rc<dyn EditorChoice>,
    /// The editors here that open its files, where the workspace is elsewhere.
    elsewhere: Option<Rc<dyn WorkspaceEditors>>,
    scope: Scope,
    app_settings: Watch<AppSettings>,
    projects: Watch<ProjectList>,
    origin: Option<Place>,
    /// Hears of a message found by a search, for one of its own while it shows.
    _wanted: Hears,
    reads_files: ReadsFiles,
    /// Its window is parked behind another: hidden, though nothing in it changed place.
    parked: bool,
    earlier: Earlier,
    at_top: bool,
    beside: Option<AnyView>,
    /// The project's runs and terminals, along its foot, once its project is known.
    foot: Option<Entity<FootView>>,
    /// The canvas shown there, by its id, where it is one.
    canvas: Option<String>,
    /// What its thread's parts are given, while nothing it is made of moves.
    shell: KeptShell<(u64, String, Option<String>, Links)>,
    /// Its use of this computer, where the window has one.
    pub(super) computer: Option<ComputerHere>,
    focus: FocusHandle,
    _observing: [Subscription; 2],
    _telling: Task<()>,
    /// Something of it moves by itself, as it was last drawn: its clock runs each second.
    ticks: Ticks,
    /// Shown inside another screen: its conversation alone, with its composer, and no header, faces or keys of its own.
    within: bool,
    /// How far the pill over its top reaches into it, as an aside in a project: none elsewhere.
    pill: f32,
    /// The artifact's room it is in, where it is an artifact's own chat.
    room: Option<ArtifactRoom>,
    /// Who its lead signs as, where not as itself.
    signed: Option<SharedString>,
}

/// Goes to a canvas by its id, at a version or its latest.
pub type OnCanvas = Rc<dyn Fn(&str, Option<u32>, &mut App)>;

/// An artifact's own chat, in the artifact's room: the canvas shown beside it, and where one it names goes: the room.
pub struct ArtifactRoom {
    pub opened: Option<String>,
    pub on_canvas: OnCanvas,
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
        preferences: &Rc<PreferenceStore>,
        host: Hosted,
        cx: &mut Context<TaskScreen>,
    ) -> TaskScreen {
        let draft = draft_key::task(&thread_id);
        TaskScreen::writing_in(draft, thread_id, live, goes, saved, preferences, host, cx)
    }

    /// One whose composer's draft is kept by `draft`, as [`TaskModel::writing_in`].
    #[allow(clippy::too_many_arguments)]
    fn writing_in(
        draft: String,
        thread_id: String,
        live: Entity<Live>,
        goes: Goes,
        saved: Saved,
        preferences: &Rc<PreferenceStore>,
        host: Hosted,
        cx: &mut Context<TaskScreen>,
    ) -> TaskScreen {
        let workspace = live.read(cx).workspace().clone();
        let (scope, telling) = scope(&workspace, cx);
        let (scope, streams) = Streams::of(scope, cx);
        let parts = PartReads::new(workspace.clone(), &scope);
        let choice: Rc<dyn EditorChoice> =
            Rc::new(EditorKept(PreferencesModel::new(preferences, &scope)));
        let elsewhere = editors_elsewhere(&workspace.id, cx);
        let code = CodeBeside::new(
            workspace.clone(),
            elsewhere.clone(),
            &thread_id,
            choice.clone(),
            &scope,
        );
        let opened = ThreadHost::new(workspace.clone(), &thread_id, code, parts.clone(), &scope);
        let told = scope.clone();
        let app_settings = workspace
            .reads()
            .watch(&keys::settings(), true, move || told.changed());
        let told = scope.clone();
        let projects = workspace
            .reads()
            .watch(&keys::projects(), true, move || told.changed());
        let own_scope = scope.clone();
        let benches = Benches::new(&saved, &scope);
        let ticks = Ticks::new(&scope);
        // The screen's own scope hears the task; what is written is told to the composer alone.
        let composer = {
            let (at, id) = (workspace.clone(), thread_id.clone());
            let me = cx.entity().downgrade();
            ComposerPane::new(
                move |composing| Rc::new(TaskModel::writing_in(draft, at, &id, composing, &scope)),
                &workspace,
                saved.clone(),
                goes.clone(),
                move |cx| {
                    let _ = me.update(cx, |this, cx| {
                        this.refresh(cx);
                        cx.notify();
                    });
                },
                cx,
            )
        };
        {
            let me = cx.entity().downgrade();
            composer.update(cx, |composer, _| {
                composer.on_team(move |cx| {
                    let _ = me.update(cx, TaskScreen::change_team);
                })
            });
        }
        {
            // A canvas opens beside the conversation, on the version the comment is about.
            let me = cx.entity().downgrade();
            composer.update(cx, |composer, _| {
                composer.on_open_comment(move |comment, cx| {
                    let spot = match &comment.on {
                        CommentOn::Canvas(spot) => spot,
                        CommentOn::Diff(spot) => {
                            let _ = me.update(cx, |this, _| {
                                let changes = this.model.changes();
                                changes.show_comment(&comment.id, Some(&spot.line.path));
                            });
                            return;
                        }
                        // On the page beside the conversation, where it was pointed at.
                        CommentOn::Page(_) => {
                            let task = (me.upgrade()).and_then(|this| {
                                let head = this.read(cx).model.head()?;
                                Some(head.task.id.clone())
                            });
                            if let Some(task) = task {
                                reopen(&task, &comment.id, cx);
                            }
                            return;
                        }
                    };
                    let open = OpenCanvas {
                        canvas_id: spot.canvas_id.clone(),
                        version: Some(spot.version as u32),
                        follow: false,
                    };
                    let _ = me.update(cx, |this, cx| {
                        this.set_face(Face::Talk, cx);
                        this.go_to_canvas(open, cx);
                    });
                })
            });
        }
        {
            // What its lead left running answers beside the conversation, as a run does.
            let me = cx.entity().downgrade();
            composer.update(cx, |composer, _| {
                composer.on_answer(move |url, cx| {
                    let _ = me.update(cx, |this, cx| {
                        let task = this.model.head().map(|head| head.task.id.clone());
                        this.with_runs(|runs| open_run(task.as_deref(), url, None, runs, cx));
                    });
                })
            });
        }
        let (model, voice) = {
            let composer = composer.read(cx);
            (composer.model().clone(), composer.voice().cloned())
        };
        let blocks = Blocks::new();
        let me = cx.entity().downgrade();
        blocks
            .list()
            .set_scroll_handler(move |_: &ListScrollEvent, _, cx| {
                // The list is borrowed while it says so: where it is now is read once it lets go.
                let me = me.clone();
                cx.defer(move |cx| {
                    let _ = me.update(cx, |this: &mut TaskScreen, cx| {
                        this.scrolled(this.blocks.near_start(), cx)
                    });
                });
            });
        let observing = [
            cx.observe(&live, |this: &mut TaskScreen, _, cx| {
                this.refresh(cx);
                this.board_moved(cx);
            }),
            // Its composer moves as what it draws of the task does, and it draws itself.
            cx.observe_self(|this: &mut TaskScreen, cx| {
                this.heard += 1;
                if this.shown {
                    this.composer.update(cx, |_, cx| cx.notify());
                }
            }),
        ];
        let outcomes = ReviewOutcomes::new(workspace.clone(), &own_scope);
        let limits = FreshLimits::new(workspace.clone(), &own_scope);
        let helpers = HelperWork::new(workspace.clone(), &own_scope);
        let connections = {
            let told = own_scope.clone();
            workspace
                .reads()
                .watch(&keys::connections(), false, move || told.changed())
        };
        let browser = ModelsBrowser::new(&workspace, &saved, &own_scope);
        let team_models = TeamModels::new(&workspace, &saved, &own_scope);
        let wanted = {
            let told = own_scope.clone();
            on_wanted(move || told.changed())
        };
        let draft_versions = DraftVersions::new(
            workspace.clone(),
            &model.composing().comments,
            model.draft(),
            &own_scope,
        );
        let mut screen = TaskScreen {
            copying: false,
            draft_versions,
            runs: None,
            workspace: workspace.id.clone(),
            away: None,
            holds: Holds::new(workspace),
            live,
            goes,
            saved,
            model,
            composer,
            voice,
            thread: None,
            task: None,
            project: None,
            board: None,
            counting: false,
            shown: false,
            views_made: 0,
            blocks,
            selection: cx.new(|_| Selection::new()),
            outputs_words: cx.new(|_| Selection::new()),
            rounds: None,
            made_of: None,
            streams_in: None,
            rounds_made: 0,
            heard: 0,
            streams,
            parts,
            opened,
            benches,
            arrivals: Arrivals::default(),
            face: None,
            asking: None,
            permitting: false,
            answers: BTreeMap::new(),
            trusting: BTreeMap::new(),
            refused: HashMap::new(),
            fixing: Vec::new(),
            renaming: false,
            abandoning: None,
            graph_open: None,
            team: None,
            team_models,
            attaching: None,
            helpers,
            outcomes,
            revealed: Revealed::default(),
            revealing: None,
            limits,
            putting: State::new(None, &own_scope),
            connections,
            connecting: State::new(None, &own_scope),
            host,
            browsing: None,
            browser,
            moving: None,
            editors: None,
            choice,
            elsewhere,
            scope: own_scope,
            app_settings,
            projects,
            origin: None,
            _wanted: wanted,
            reads_files: ReadsFiles::default(),
            parked: false,
            earlier: Earlier::default(),
            at_top: false,
            beside: None,
            foot: None,
            canvas: None,
            shell: KeptShell::default(),
            computer: None,
            focus: cx.focus_handle(),
            thread_id,
            _observing: observing,
            _telling: telling,
            ticks,
            within: false,
            pill: 0.,
            room: None,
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
        if shown && !self.shown {
            self.arrivals.restart();
        }
        self.shown = shown;
        self.model.set_shown(shown);
        self.connections.set_shown(shown);
        if !shown && !self.parked {
            // Shown again, what it changed is read again: a commit made meanwhile with nothing to say so shows.
            self.reads_files = ReadsFiles::default();
        }
        self.ticks.shown(shown, false);
        if let Some(runs) = &self.runs {
            runs.set_shown(shown);
        }
        self.hold();
        self.refresh(cx);
        cx.notify();
    }

    /// Its window is parked, or back. Said before what it shows is: back from there isn't shown again, as Electron's
    /// hidden window keeps its page, so nothing is read, nor said to have failed, that the person didn't come for.
    pub fn set_parked(&mut self, parked: bool) {
        self.parked = parked;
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

    /// Opens an address of the conversation's: a run's beside it, a link where the person has links open. One of the
    /// task's that has stopped starts again.
    fn opens_address(&self, url: &str, run: Option<RunOpen>, cx: &mut App) {
        let task_id = self.model.head().map(|head| head.task.id.clone());
        let model = self.model.clone();
        let again = Box::new(move |run: PageRun, _: &mut App| {
            model.run_project(run.opened.runnable_id.as_deref());
        });
        self.with_runs(|runs| opens(task_id.as_deref(), url, run, runs, again, cx));
    }

    /// Has what `shell` is given open its links as the task's conversation does.
    fn links_of(&self, shell: &mut ThreadShell, task_id: &str, cx: &Context<TaskScreen>) {
        let me = cx.weak_entity();
        let open = move |url: SharedString, cx: &mut App| {
            let _ = me.update(cx, |this, cx| this.opens_address(&url, None, cx));
        };
        opens_links(shell, Some(task_id), open, cx);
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
        if view.is_some() {
            self.opened.close_all();
        }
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
        self.opened.close_all();
        let id = open.canvas_id.clone();
        let draft = CanvasDraft {
            comments: self.model.composing().comments.clone(),
            key: self.model.draft().to_owned(),
        };
        let (live, me) = (self.live.clone(), cx.weak_entity());
        let (goes, workspace, artifact) = (self.goes.clone(), self.workspace.clone(), id.clone());
        let project = self.project.clone().unwrap_or_default();
        let screen = cx.new(|cx| {
            let close = move |_: &mut Window, cx: &mut App| {
                let _ = me.update(cx, |this, cx| this.set_beside(None, cx));
            };
            CanvasScreen::new(live, open, Some(draft), close, cx).on_artifact(move |_, cx| {
                opens_artifact(&goes, &workspace, project.clone(), &artifact, cx)
            })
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
        held && (self.model.head().is_some() || self.model.error().is_some())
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

    /// How many times a word that came in made its round again, and no other.
    pub fn rounds_made(&self) -> u64 {
        self.rounds_made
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

    /// The project's board moved: what stands on it here (its team, the tasks and artifacts its lead started) is drawn again.
    fn board_moved(&mut self, cx: &mut Context<TaskScreen>) {
        let Some(project) = self.project.as_ref().filter(|_| self.shown) else {
            return;
        };
        let workspace = self.live.read(cx).workspace().clone();
        let synced = workspace.synced();
        let board = synced
            .store()
            .screens()
            .board(project)
            .read(&synced.snapshot());
        if !self
            .board
            .as_ref()
            .is_some_and(|was| Arc::ptr_eq(was, &board))
        {
            self.board = Some(board);
            self.counting = (self.model.head()).is_some_and(|head| {
                let started = head.started.as_deref().unwrap_or_default();
                !started.is_empty()
                    && board_of(&self.model, project)
                        .is_some_and(|board| counts_down(&board, started))
            });
            // `heard` moves as this is told, so its rounds are made again.
            cx.notify();
        }
    }

    /// The person scrolled: within a view of the top, the next earlier page is read, where there is one. A page that failed is read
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
        preferences: &Rc<PreferenceStore>,
        cx: &mut Context<TaskScreen>,
    ) -> TaskScreen {
        let mut screen = TaskScreen::new(
            thread_id,
            live,
            goes,
            saved,
            preferences,
            crate::views::host(cx),
            cx,
        );
        screen.within = true;
        (screen.composer).update(cx, |composer, _| composer.within = true);
        screen
    }

    /// The person's own chat on no project (`TaskAside`'s `own`): its composer offers nothing of a board.
    pub fn own(self, cx: &mut Context<TaskScreen>) -> TaskScreen {
        (self.composer).update(cx, |composer, _| composer.own = true);
        self
    }

    /// The workspace it is on, by name, where that is another computer's.
    pub fn away(mut self, name: Option<String>) -> TaskScreen {
        self.away = name;
        self
    }

    /// Something of what it shows moves by itself: its thread, or a task its lead started, counting down.
    fn moves(&self, head: &ThreadSnapshot) -> bool {
        self.counting || self.model.moves(head)
    }

    /// Its workspace, as the window's words name it.
    fn place(&self) -> WorkspaceName {
        workspace_name(self.workspace != althar_client::HERE, self.away.as_deref())
    }

    /// An artifact's own chat, in its room (`TaskAside`'s `artifact`): what the person writes is kept by the artifact, in
    /// `draft`, from before the chat started, and its lead speaks as itself.
    #[allow(clippy::too_many_arguments)]
    pub fn of_artifact(
        thread_id: String,
        draft: String,
        room: ArtifactRoom,
        live: Entity<Live>,
        goes: Goes,
        saved: Saved,
        preferences: &Rc<PreferenceStore>,
        cx: &mut Context<TaskScreen>,
    ) -> TaskScreen {
        let host = crate::views::host(cx);
        let mut screen =
            TaskScreen::writing_in(draft, thread_id, live, goes, saved, preferences, host, cx);
        screen.within = true;
        screen.room = Some(room);
        (screen.composer).update(cx, |composer, _| composer.within = true);
        screen
    }

    /// The canvas its artifact's room shows, as it is another version's or arrives.
    pub fn set_opened(&mut self, canvas: Option<&str>, cx: &mut Context<TaskScreen>) {
        if let Some(room) = &mut self.room
            && room.opened.as_deref() != canvas
        {
            room.opened = canvas.map(str::to_owned);
            cx.notify();
        }
    }

    /// Shown beside its project's board, which what opens beside it lies over.
    pub fn over_board(&mut self, board: OverBoard) {
        self.benches.over(board);
    }

    /// Opens a canvas its conversation names: beside it, or in its artifact's room.
    fn go_to_canvas(&mut self, open: OpenCanvas, cx: &mut Context<TaskScreen>) {
        match &self.room {
            Some(room) => {
                // The room is told once this is let go of: it draws this again.
                let on = room.on_canvas.clone();
                cx.defer(move |cx| on(&open.canvas_id, open.version, cx));
            }
            None => {
                self.open_canvas(open, cx);
            }
        }
    }

    /// One of a project's coordinator's, with its moves over its composer, its lead signing as the coordinator does.
    pub fn set_parts(&mut self, parts: AsideParts, cx: &mut Context<TaskScreen>) {
        self.signed = Some(words().app.conversation.signed.coordinator.into());
        self.pill = PILL;
        (self.composer).update(cx, |composer, _| composer.aside = Some(parts));
    }

    /// Its composer takes the keys, as it opens.
    pub fn take_keys(&self, cx: &mut App) {
        self.composer.update(cx, |composer, cx| composer.focus(cx));
    }

    /// Opened, the first time or again: at its end, its composer with the keys.
    pub fn opened(&self, cx: &mut App) {
        self.blocks.to_bottom();
        self.take_keys(cx);
    }

    fn set_face(&mut self, face: Face, cx: &mut Context<TaskScreen>) {
        if let Some(head) = self.model.head() {
            // The conversation left for another face is back at its end when it shows again.
            if face != Face::Talk && self.shown_face(&head) == Face::Talk {
                self.blocks.to_bottom();
            }
            choose_face(&head.task.id, face);
        }
        self.face = Some(face);
        cx.notify();
    }

    /// Where it was opened from, as the window knows.
    pub fn set_origin(&mut self, origin: Option<Place>, cx: &mut Context<TaskScreen>) {
        if self.origin != origin {
            self.origin = origin;
            cx.notify();
        }
    }

    /// Back where it was opened from: the home, or a project; else its own project. A project removed since it was opened
    /// from there is no way back. With its name, where it isn't its own project's.
    fn back_to(&self) -> (Place, Option<String>) {
        let own = || match &self.project {
            Some(project) => Place::project(project.clone()).in_workspace(self.workspace.clone()),
            None => Place::home().in_workspace(self.workspace.clone()),
        };
        let Some(origin) = &self.origin else {
            return (own(), None);
        };
        match &origin.at {
            Where::Home { .. } => (
                origin.clone(),
                Some(words().app.task.screen.home.to_owned()),
            ),
            Where::Project { project_id, .. } if self.project.as_ref() != Some(project_id) => {
                let projects = self.projects.data();
                let name = projects.as_ref().map(|list| {
                    list.projects
                        .iter()
                        .find(|one| one.id == *project_id)
                        .map(|one| one.name.clone())
                });
                match name {
                    Some(None) => (own(), None),
                    name => (origin.clone(), name.flatten()),
                }
            }
            _ => (origin.clone(), None),
        }
    }

    fn back(&self, cx: &mut App) {
        self.goes.tell(Going::To(self.back_to().0), cx);
    }

    /// Does what is pressed in the thread.
    fn act(&mut self, act: ThreadAct, cx: &mut Context<TaskScreen>) {
        let model = &self.model;
        match act {
            ThreadAct::TryAgain => model.conversation().try_again(),
            ThreadAct::Compact => model.conversation().compact(),
            ThreadAct::SignIn(agent) => self.sign_in(agent, cx),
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
            ThreadAct::TrustBot { item, login } => {
                self.trusting.insert(item.clone(), Trusting::Sent);
                let trusting = model.trust_bot(&login);
                cx.spawn(async move |this, cx| {
                    let came = match trusting.await {
                        None => Trusting::Trusted,
                        Some(why) => Trusting::Failed(why),
                    };
                    let _ = this.update(cx, |this, cx| {
                        this.trusting.insert(item, came);
                        cx.notify();
                    });
                })
                .detach();
                cx.notify();
            }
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
            ThreadAct::HelpRun(run) => {
                let printed = printed_by(model.workspace(), &run.launch_id);
                let composer = self.composer.downgrade();
                cx.spawn(async move |_, cx| {
                    let printed = printed.await;
                    let _ =
                        composer.update(cx, |composer, _| composer.help(&fix_of(&run), printed));
                })
                .detach();
            }
            ThreadAct::RunAgain(ran) => model.run_project(ran.runnable_id.as_deref()),
            ThreadAct::Push { head, url } => model.push(&head, &url),
            ThreadAct::JoinChange(change) => model.join_changes(&change),
            ThreadAct::DropChange(change) => model.drop_change(&change),
            ThreadAct::OpenUrl(url) => self.opens_address(&url, None, cx),
            ThreadAct::OpenRun(url, run) => self.opens_address(&url, Some(run), cx),
            ThreadAct::OpenFile(path) => self.open_file(Some(path)),
            ThreadAct::OpenComment { id, path } => {
                model.changes().show_comment(&id, Some(&path));
            }
            ThreadAct::OpenFindings { review, index } => {
                model.changes().show_findings(&review, index);
            }
            ThreadAct::OpenArtifact {
                project_id,
                artifact,
            } => {
                opens_artifact(&self.goes, &self.workspace, project_id, &artifact, cx);
            }
        }
        cx.notify();
    }

    /// An agent's sign-in, started, in Settings.
    fn sign_in(&self, agent: String, cx: &mut App) {
        let going = Going::SignIn {
            agent,
            account: None,
        };
        self.goes.tell(going, cx);
    }

    /// The editor the task's files open in, where one is found here and its folder is on this computer.
    fn editor(&self, head: &ThreadSnapshot) -> Option<Editor> {
        let here = head.task.worktree.is_some() && head.task.worker_id.is_none();
        self.editors
            .as_ref()
            .filter(|_| here)
            .and_then(|(_, editors)| editors.list().main())
    }

    /// Opens the task's folder in the editor files open in, at a file where one is named.
    fn open_file(&self, path: Option<String>) {
        self.open_at(At { path, line: None });
    }

    fn open_at(&self, at: At) {
        let head = self.model.head();
        let editor = head.and_then(|head| self.editor(&head));
        if let (Some((_, editors)), Some(editor)) = (&self.editors, editor) {
            editors.open(&editor.id, &at);
        }
    }

    /// An editor opening the task's folder at the file being read and its first change, over what it changed; and what opens
    /// a file it links to.
    fn open_in_change(
        &self,
        head: &ThreadSnapshot,
        cx: &mut Context<TaskScreen>,
    ) -> (Option<AnyElement>, Option<OpenPath>) {
        let changes = self.model.changes();
        let found = self.editor(head).filter(|_| changes.is_open());
        let (Some(main), Some((_, editors))) = (found, &self.editors) else {
            return (None, None);
        };
        let me = cx.entity().downgrade();
        let open: OpenPath = {
            let me = me.clone();
            Rc::new(move |path, _, cx| {
                let _ = me.update(cx, |this, _| this.open_file(Some(path.to_owned())));
            })
        };
        let path = changes.selected(head);
        let line = path.as_deref().and_then(|path| editor_line(changes, path));
        let at = At { path, line };
        let into = move |editor: String| {
            let (me, at) = (me.clone(), at.clone());
            move |cx: &mut App| {
                let _ = me.update(cx, |this, _| {
                    if let Some((_, editors)) = &this.editors {
                        editors.open(&editor, &at);
                    }
                });
            }
        };
        let others: Vec<Editor> = editors
            .list()
            .editors()
            .into_iter()
            .filter(|editor| editor.id != main.id)
            .collect();
        let opens = into(main.id.clone());
        let button = if others.is_empty() {
            Button::new("open-in", text_in(&main.name))
                .size(ButtonSize::Small)
                .on_click(move |_, _, cx| opens(cx))
                .into_any_element()
        } else {
            SplitButton::new("open-in", text_in(&main.name), text_more())
                .size(ButtonSize::Small)
                .on_click(move |_, _, cx| opens(cx))
                .menu(move |trigger| {
                    others
                        .into_iter()
                        .fold(
                            Menu::new("open-in-more", trigger, text_more()).align(Align::End),
                            |menu, editor| {
                                let opens = into(editor.id);
                                menu.child(
                                    MenuItem::new(text_in(&editor.name))
                                        .on_select(move |_, _, cx| opens(cx)),
                                )
                            },
                        )
                        .into_any_element()
                })
                .into_any_element()
        };
        (Some(button), Some(open))
    }

    fn rules(&self, cx: &mut App) {
        if let Some(project) = &self.project {
            let place = Place::on(
                self.workspace.clone(),
                Where::Project {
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
            CallAct::SignIn(agent) => self.sign_in(agent, cx),
            CallAct::Install(agent) => self.goes.tell(Going::OpenAgent(agent), cx),
            CallAct::Computer(id) => self.goes.tell(Going::OpenComputer(Some(id)), cx),
            CallAct::Report(step) => {
                let head = self.model.head();
                let about = About::Failed {
                    what: words().app.projects.report.stuck(&step),
                    project_id: self.project.clone(),
                    task_id: head.as_ref().map(|head| head.task.id.clone()),
                    thread_id: head.map(|head| head.thread_id.clone()),
                };
                self.goes.tell(Going::Report(about), cx);
            }
            CallAct::Browse { without, take } => {
                self.browsing = Some(Browsing { without, take });
            }
        }
        cx.notify();
    }

    /// The time its thread says things relative to, as often as it is said again.
    fn tick(&self, head: &ThreadSnapshot, now: Timestamp) -> i64 {
        now.as_millisecond()
            / match self.moves(head) {
                true => SECOND,
                false => MINUTE,
            }
    }

    /// Its thread in rounds as of now: the ones it has, where nothing they are made of moved.
    fn made(
        &mut self,
        head: &Rc<ThreadSnapshot>,
        items: &Rc<Vec<ThreadItem>>,
        now: Timestamp,
        cx: &mut Context<TaskScreen>,
    ) -> Rc<Rounds> {
        let made_of = MadeOf {
            head: Rc::as_ptr(head),
            items: Rc::as_ptr(items),
            heard: (self.heard, self.streams.read(cx).moves()),
            pending: self.conversation().pending(),
            tick: self.tick(head, now),
        };
        if let Some(rounds) = &self.rounds
            && self.made_of.as_ref() == Some(&made_of)
        {
            return rounds.clone();
        }
        if let Some(rounds) = self.heard_more(&made_of, items, now) {
            self.made_of = Some(made_of);
            return rounds;
        }
        self.views_made += 1;
        let me = cx.entity().downgrade();
        let (blocks, streams) = self.model.rounds(head, items, now);
        self.streams_in = Some(streams);
        let versions = {
            let parts: Vec<crate::shared::items::handed::VersionPart> = blocks
                .iter()
                // A round folded into its review's line too, as the lead settles it.
                .filter_map(|block| match block {
                    RoundBlock::Round(round) => Some(round),
                    RoundBlock::Verdict(verdict) => verdict.settle.as_ref(),
                    _ => None,
                })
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
        self.opened.set_away(head.task.worker_id.is_some());
        let draws = Rc::new(Draws {
            own_app: self.opened.own_app(),
            thread_id: self.thread_id.clone(),
            task_id: Some(head.task.id.clone()),
            project: head.project.name.clone(),
            worktree: head.task.worktree.clone(),
            session: head.session.clone(),
            names: Rc::new(self.model.names()),
            signed: self.signed.clone(),
            card: None,
            small: Some(self.small_change(&me)),
            automation: None,
            cards: self.model.cards().clone(),
            retryable: head.retryable == Some(true),
            ways_out: !busy && !stuck,
            undoable: if undoing {
                HashSet::new()
            } else {
                head.undoable.iter().flatten().cloned().collect()
            },
            answers: self.answers.clone(),
            trusting: self.trusting.clone(),
            asking: self.asking.clone(),
            editor: self.editor(head).is_some(),
            agents_off: self.model.agents_off(),
            reads: self.parts.clone(),
            previews: self.model.composing().previews.clone(),
            pushing: self
                .conversation()
                .busy()
                .iter()
                .filter_map(|which| super::model::doing::pushed(which).map(str::to_owned))
                .collect(),
            opens_comments: !head.task.files.is_empty(),
            found: None,
            here: None,
            now,
            newest_artifacts: newest_in_rounds(&blocks),
            versions: Rc::new(versions),
            on: Rc::new(move |act, _, cx| {
                let _ = me.update(cx, |this, cx| this.act(act, cx));
            }),
        });
        let rounds = Rounds::new(
            blocks,
            draws,
            settled,
            shipped,
            head.task.phase == Some(TaskPhase::Settled),
            self.helpers.clone(),
            self.outcomes.clone(),
        );
        // The board is read for it only where its lead started any.
        let started = (head.started.as_ref())
            .filter(|started| !started.is_empty())
            .and_then(|_| board_of(&self.model, &head.project.id))
            .map(|board| {
                let (model, opens) = (self.model.clone(), self.opens_tasks(cx));
                let draw = move |thread: &str, title: &str| {
                    started_chip(&model, &board, thread, title, now, &opens)
                };
                Rc::new(draw) as Started
            });
        let rounds = (rounds.revealing(self.revealed.clone()))
            .starting(started)
            .collected(outcome_of(head, items));
        let rounds = Rc::new(rounds);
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
        if let Some(item) = self.revealing.take() {
            self.show_item(&item, cx);
        }
        rounds
    }

    /// Its rounds where only what streams moved since they were made, and it changes nothing but the words of the round at
    /// work: that round is made again, and every other stays as it was. None where they are to be made again.
    fn heard_more(
        &mut self,
        made_of: &MadeOf,
        items: &[ThreadItem],
        now: Timestamp,
    ) -> Option<Rc<Rounds>> {
        let rounds = self.rounds.clone()?;
        if !self.made_of.as_ref()?.but_streams(made_of) {
            return None;
        }
        let round = match self.model.hears(self.streams_in.as_mut()?, items, now) {
            Heard::Nothing => return Some(rounds),
            Heard::More(round) => round,
            Heard::Else => return None,
        };
        let (at, rounds) = rounds.with(Box::new(round))?;
        self.rounds_made += 1;
        // Under what opens the thread. The message before it says how its answer begins.
        for at in at.saturating_sub(1)..=at {
            self.blocks.set_one(at + 1, rounds.key(at));
        }
        self.blocks.list().remeasure();
        let rounds = Rc::new(rounds);
        self.rounds = Some(rounds.clone());
        Some(rounds)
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
            off: self.model.agents_off(),
            names: self.model.names(),
            pins: ModelPrefs::read(&self.saved).pins,
            place: self.place().name,
            asked: self.fixing.clone(),
            worker: self.model.head().and_then(|head| {
                let id = head.task.worker_id.clone()?;
                let listed = self.model.workers(&head.project.id).list();
                let worker = listed
                    .iter()
                    .flat_map(|workers| workers.iter())
                    .find(|one| one.worker_id == id);
                let name = worker.map_or_else(|| worker_name_of(&id, None), worker_name);
                Some((id, name))
            }),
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
        self.set_face(Face::Talk, cx);
        if self.reveal(item) || !self.model.earlier() {
            return;
        }
        // Further back than what is read: earlier pages, until one has it.
        let item = item.to_owned();
        cx.spawn(async move |this, cx| {
            for _ in 0..PAGES {
                let Ok(Some(reading)) = this.update(cx, |this, cx| {
                    this.model.earlier().then(|| this.read_earlier(cx))
                }) else {
                    return;
                };
                reading.await;
                // Its blocks are made as it is drawn.
                cx.background_executor().timer(FRAME).await;
                let found = this.update(cx, |this, cx| {
                    let found = this.reveal(&item);
                    if found {
                        cx.notify();
                    }
                    found || this.earlier.failed().is_some()
                });
                if found.unwrap_or(true) {
                    return;
                }
            }
        })
        .detach();
    }

    /// The thread's items, in the order they read.
    fn said(&self) -> Vec<String> {
        let blocks = self.rounds.iter().flat_map(|rounds| rounds.blocks.iter());
        blocks.flat_map(|block| items_in(block)).collect()
    }

    /// Opens the code the thread names next, or last, beside it, and brings where it is named into view.
    pub fn step(&mut self, forward: bool, cx: &mut Context<TaskScreen>) {
        if let Some((item, name)) = self.opened.code().step(&self.said(), forward) {
            self.reveal(&item);
            if let Some(block) = self.block_with(&item) {
                self.blocks.bring_name_to_middle(&block, name);
            }
            cx.notify();
        }
    }

    /// The block that holds an item, by its id.
    fn block_with(&self, item: &str) -> Option<String> {
        let mut blocks = self.rounds.as_ref()?.blocks.iter();
        let block = blocks.find(|block| items_in(block).iter().any(|one| one == item))?;
        Some(crate::shared::thread::lines::fold_lines::Foldable::id(&**block).to_owned())
    }

    /// Brings the block holding an item into view, where it is read; a review's line opens, to what it holds.
    fn reveal(&mut self, item: &str) -> bool {
        let Some(rounds) = &self.rounds else {
            // Not drawn yet: once it is.
            self.revealing = Some(item.to_owned());
            return true;
        };
        let holds = |block: &RoundBlock| items_in(block).iter().any(|held| *held == item);
        let Some(at) = rounds.blocks.iter().position(|block| holds(block)) else {
            return false;
        };
        if let RoundBlock::Verdict(verdict) = &*rounds.blocks[at] {
            let mut revealed = self.revealed.borrow_mut();
            let times = revealed.as_ref().map_or(0, |(_, times)| *times);
            *revealed = Some((verdict.id.clone(), times + 1));
        }
        let id = crate::shared::thread::lines::fold_lines::Foldable::id(&*rounds.blocks[at]);
        self.blocks.bring_to_middle(id);
        true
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
        let me = cx.weak_entity();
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
                    let talk = Where::Project {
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
            on_terminal: Rc::new(move |window, cx| {
                let foot = me.upgrade().and_then(|this| this.read(cx).foot.clone());
                if let Some(foot) = foot {
                    foot.update(cx, |foot, cx| foot.new_terminal(window, cx));
                }
            }),
        }
    }

    fn settings(&self, section: &str, cx: &mut App) {
        let place = Place::settings(section).in_workspace(self.workspace.clone());
        self.goes.go(place, cx);
    }

    /// What is open beside the thread, on its workbench: as wide as the person drew it.
    fn conversation_face(
        &mut self,
        head: &Rc<ThreadSnapshot>,
        items: &Rc<Vec<ThreadItem>>,
        now: Timestamp,
        window: &mut Window,
        cx: &mut Context<TaskScreen>,
    ) -> AnyElement {
        let rounds = self.made(head, items, now, cx);
        let rounds_drawn = rounds.draws.clone();
        let rows_drawn = rounds.clone();
        let rows = RowsOf::new(
            head,
            items,
            self.heard,
            self.conversation().pending(),
            self.tick(head, now),
        );
        let revealed = self.revealed.borrow().clone();
        let count = rounds.blocks.len();
        let moves = messages_of(rounds.blocks.iter().filter_map(|block| match &**block {
            RoundBlock::Block(block) => Some(block),
            _ => None,
        }));
        let queued = self.model.queued(head, items);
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
        let (files, filing) = (
            self.model.clone(),
            self.conversation().busy().contains(presses::FILE_ISSUES),
        );
        let waiting = waiting_issues(items).len();
        let opening_head = head.clone();
        let opening_model = (!self.model.earlier()).then(|| self.model.clone());
        let by = self.stuck_by();
        if self
            .computer
            .as_ref()
            .is_none_or(|here| here.task_id() != head.task.id)
        {
            self.computer = ComputerHere::new(&head.task.id, cx);
        }
        let screen = cx.entity().downgrade();
        // Nothing under what was said but the room at its end.
        let roomed = reviewing.is_none()
            && waiting <= 1
            && calls(&closing_head, permitting, &refused, &by, now, &on_call).is_empty()
            && (self.computer.as_ref()).is_none_or(|here| here.drawn(&screen).is_none());
        let opens = (earlier.clone(), opening_model.is_some());
        let render = move |at: usize, window: &mut Window, cx: &mut App| -> Vec<Held> {
            if at == 0 {
                let me = me.clone();
                let earlier = earlier_turns(&earlier, move |cx| {
                    let _ = me.update(cx, |this, cx| this.read_earlier(cx).detach());
                });
                // The issues it came from head the whole thread.
                let heads = opening_model
                    .as_ref()
                    .and_then(|model| issues(&opening_head, model));
                return heads.map(Held::El).into_iter().chain(earlier).collect();
            }
            if at <= count {
                #[cfg(feature = "test-hooks")]
                crate::views::breaking::draw();
                return drawn.draw(at - 1, window, cx);
            }
            let mut held: Vec<Held> = reviewing
                .iter()
                .map(|reviewing| Held::any(reviewing_line(reviewing)))
                .collect();
            if waiting > 1 {
                held.push(Held::El(file_all(waiting, filing, &files)));
            }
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
        self.opened.code().set_task(Some(&head.task.id));
        self.opened.set_worktree(head.task.worktree.as_deref());
        let list = VirtualBlocks::new(&self.blocks, render)
            // Its rounds; what opens the thread and what closes it are drawn with it.
            .drawn_from(move |at| {
                if at == 0 {
                    return Some(DrawnOf::new(opens.clone()).every_frame());
                }
                // What the person said moves between the thread and the queue, by the frame.
                let moves = |at: usize| {
                    let block = rows_drawn.blocks.get(at).map(Rc::as_ref);
                    matches!(block, Some(RoundBlock::Block(Block::You(_))))
                };
                if !(1..=count).contains(&at) || moves(at - 1) {
                    return None;
                }
                Some(DrawnOf::around(Row {
                    of: rows.clone(),
                    block: rows_drawn.block(at - 1)?,
                    revealed: revealed.clone(),
                }))
            })
            .ending(ending)
            .roomed(roomed)
            .label(words().app.task.view.thread);
        let face = TaskFace::new("task-face")
            .under(self.within)
            .clear_of(self.pill)
            .blocks(&self.blocks, list)
            .selecting({
                let model = self.model.clone();
                quote_selected(&self.selection, self.voice.as_ref(), move |words| {
                    model.composer().quote(words)
                })
            })
            .composer(parts::view(&self.composer));
        // Code opened since takes a canvas's place, as a canvas opened takes its.
        let on_top = self.opened.code().is_on_top();
        if self.canvas.is_some() && self.opened.is_open() && !on_top {
            self.canvas = None;
            self.beside = None;
        }
        // And a page's, which the app still has: `p` shows it again.
        if self.beside.is_some() && self.opened.is_open() && self.canvas.is_none() {
            self.beside = None;
            hide(&head.task.id, cx);
        }
        self.opened.set_editor({
            let (me, worktree) = (cx.entity().downgrade(), head.task.worktree.clone());
            let editor = self.editor(head).is_some();
            move |path| {
                let path = crate::shared::items::handed::editor_path(path, worktree.as_deref())
                    .filter(|_| editor)?;
                let me = me.clone();
                Some(Rc::new(move |_: &mut Window, cx: &mut App| {
                    if let Some(me) = me.upgrade() {
                        me.read(cx).open_file(Some(path.clone()));
                    }
                }))
            }
        });
        // Code a canvas names is over it, until it goes back.
        let (beside, opened) = (self.beside.clone().filter(|_| !on_top), self.opened.clone());
        opened.code().set_steps(opened.code().is_open().then(|| {
            let steps = cx.entity().downgrade();
            Steps {
                items: self.said().into(),
                go: Rc::new(move |by, _, cx| {
                    let _ = steps.update(cx, |this, cx| this.step(by > 0, cx));
                }),
            }
        }));
        let page = beside.is_some() || opened.is_page();
        let versions = rounds_drawn.versions.clone();
        let ran = ran_last(items);
        let me = cx.entity();
        let face = (self.benches).lay(face, page, window, cx, |width, _, _| match beside {
            Some(beside) => Some(opened.code().over(div().size_full().child(beside))),
            None => opened.is_open().then(|| {
                let key = (width.to_bits(), ran.clone());
                let draw =
                    move |this: &mut TaskScreen, window: &mut Window, cx: &mut Context<_>| {
                        this.opened
                            .panel(width, Timestamp::now(), &ran, &*versions, window, cx)
                            .unwrap_or_else(|| div().into_any_element())
                    };
                parts::part_of("beside", key, &me, draw).into_any_element()
            }),
        });
        // What the lead names opens beside the thread, from any part of it.
        let canvas = match &self.room {
            Some(room) => room.opened.clone(),
            None => self.canvas.clone(),
        };
        let of = (
            moved(),
            self.model.thread_id().to_owned(),
            canvas.clone().map(|canvas| canvas.to_string()),
            links(Some(&head.task.id), cx),
        );
        let mut kept = std::mem::take(&mut self.shell);
        let shell = kept.of(of, || {
            let mut shell = self.opened.shell(true);
            shell.opened_canvas = canvas.map(Into::into);
            self.links_of(&mut shell, &head.task.id, cx);
            shell.open_canvas = Some(Rc::new(move |canvas: CanvasRef, _, cx| {
                let open = OpenCanvas {
                    canvas_id: canvas.canvas_id.to_string(),
                    version: canvas.version,
                    follow: false,
                };
                let _ = me_too.update(cx, |this, cx| this.go_to_canvas(open, cx));
            }));
            shell
        });
        self.shell = kept;
        el(&STYLES, "face")
            .element(ThreadShellProvider::new(
                shell,
                moving(&head.task.id, &queued, moves, face),
            ))
            .into_any_element()
    }

    /// What the task changed, over it, while it is open.
    fn changes_dialog(
        &self,
        window: &mut Window,
        cx: &mut Context<TaskScreen>,
    ) -> Option<AnyElement> {
        let head = self.model.head()?;
        let refused = self.model.turn_undo().review_files();
        let open = self.open_in_change(&head, cx);
        let image = self.model.changes().is_open().then(|| {
            let model = &self.model;
            let at = &head.thread_id;
            pictures(
                "change-pictures",
                model.workspace(),
                model.scope(),
                at,
                window,
                cx,
            )
        });
        let opens_in = OpensIn {
            actions: open.0,
            open: open.1,
            own_app: self.opened.own_app(),
        };
        let now = Timestamp::now();
        changes(&head, &self.model, &refused, now, opens_in, image)
            .map(IntoElement::into_any_element)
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
        let graph = Rc::new(graph);
        let steps = graph.clone();
        let on_call: OnCall = Rc::new(move |act, _, cx| {
            let _ = answers.update(cx, |this, cx| this.call(act, cx));
        });
        let (asking, refused, by) = (head.clone(), self.refused.clone(), self.stuck_by());
        let dismisses = self.model.clone();
        let face = graph_view::graph_face(graph_view::Face {
            graph,
            open: self.graph_open.clone(),
            on_open: Rc::new(move |id, _, cx| {
                // A review that found something opens on it in the code, not in a popover.
                let found = id.as_ref().and_then(|id| steps.findings(id));
                let _ = opens.update(cx, |this, cx| {
                    if let Some(review) = found {
                        this.model.changes().show_findings(&review, None);
                        cx.notify();
                        return;
                    }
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
                // Opened by the person, a permission takes the keys.
                calls(&head, true, &refused, &by, now, &on_call)
            }),
            on: Rc::new(move |act, _, cx| {
                let _ = acts.update(cx, |this, cx| this.act(act, cx));
            }),
            error: self.model.error(),
            on_dismiss: Rc::new(move |_, _| dismisses.conversation().dismiss_error()),
        });
        face.class(&STYLES, "graphFace").into_any_element()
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
                .find(|(key, _)| busy.contains(*key))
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
    /// Opens everyone on the task's team, to change.
    fn change_team(&mut self, cx: &mut Context<TaskScreen>) {
        let task = self.model.head().map(|head| head.task.id.clone());
        self.team = task.and_then(|task| self.model.change_team(&task, false));
        cx.notify();
    }

    /// Where the task runs and where else it can, as its menu offers it.
    fn spots(&self, head: &ThreadSnapshot, items: &[ThreadItem]) -> Option<moving::Spots> {
        let workers = self.model.workers(&head.project.id);
        let (list, agents) = (workers.list(), self.model.agents().unwrap_or_default());
        moving::spots_of(
            &head.task,
            self.model.choice(head, items).as_ref(),
            &moving::Listed {
                workers: list.as_deref().map_or(&[], Vec::as_slice),
                confirmed: list.is_some() && !workers.failed(),
                failed: workers.failed(),
            },
            &self.place().title,
            &|id| {
                let agent = agents.iter().find(|agent| agent.id == id);
                agent.map_or_else(|| id.to_owned(), |agent| agent.name.clone())
            },
        )
    }

    /// Moves the task to a place, or asks first which model its lead takes there where its own isn't offered.
    fn move_or_ask(&mut self, place: &str, cx: &mut Context<TaskScreen>) {
        let Some(head) = self.model.head() else {
            return;
        };
        let items = self.model.items();
        let Some(lead) = self.model.choice(&head, &items) else {
            return;
        };
        let (models, workers) = (
            self.model.models(),
            self.model.workers(&head.project.id).list(),
        );
        let workers = workers.as_deref().map_or(&[][..], Vec::as_slice);
        if moving::offered(place, &lead, models.as_deref().map(Vec::as_slice), workers) {
            self.model.move_to(place, None);
            return;
        }
        let name = self
            .spots(&head, &items)
            .and_then(|spots| spots.places.into_iter().find(|spot| spot.value == place))
            .map_or_else(|| place.to_owned(), |spot| spot.label);
        self.moving = Some(moving::Asking {
            place: place.to_owned(),
            name,
            model: self
                .model
                .names()
                .model(Some(&lead.agent_id), lead.model.as_deref(), None)
                .name,
            pick: moving::first_there(place, &lead.agent_id, workers),
        });
        cx.notify();
    }

    /// Every model a stuck step can be handed to, but the one that failed it.
    fn models_browser(&self, cx: &mut Context<TaskScreen>) -> Option<ModelBrowser> {
        let browsing = self.browsing.as_ref()?;
        let agents = self.model.agents().unwrap_or_default();
        let known = self.model.models().unwrap_or_default();
        let (me, closes) = (cx.entity().downgrade(), cx.entity().downgrade());
        let browse = Browse {
            agents: &agents,
            without: browsing.without.as_deref(),
            value: "",
        };
        let catalog = catalog_of(&known, &agents, Keeping::default());
        let close = |this: &mut TaskScreen, cx: &mut Context<TaskScreen>| {
            cx.notify();
            this.browsing.take()
        };
        Some(self.browser.view(
            "hand-on-models",
            &browse,
            move |key, window, cx| {
                let info = catalog.models.iter().find(|info| info.id == key);
                let take = me.update(cx, close).ok().flatten();
                if let (Some(info), Some(browsing)) = (info, take) {
                    (browsing.take.0)(kit::model(info), window, cx);
                }
            },
            move |_, cx| {
                let _ = closes.update(cx, close);
            },
        ))
    }

    /// Asks which model its lead takes where its own isn't offered (`MovePick`).
    fn move_dialog(&self, cx: &mut Context<TaskScreen>) -> Option<MoveTaskDialog> {
        let asking = self.moving.as_ref()?;
        let head = self.model.head()?;
        let workers = self.model.workers(&head.project.id).list();
        let worker = workers
            .iter()
            .flat_map(|workers| workers.iter())
            .find(|worker| worker.worker_id == asking.place);
        let agents: Vec<_> = self
            .model
            .agents()
            .unwrap_or_default()
            .into_iter()
            .filter(|agent| agent.id == asking.pick.agent_id)
            .collect();
        let models = self.model.models();
        let me = cx.entity().downgrade();
        let (picks, moves) = (me.clone(), me.clone());
        let on_change: OnChoice = Rc::new(move |choice, _, cx| {
            let _ = picks.update(cx, |this, cx| {
                if let Some(asking) = &mut this.moving {
                    asking.pick = choice;
                }
                cx.notify();
            });
        });
        let known = models.as_deref().map_or(&[][..], Vec::as_slice);
        let picker = worker_choice(
            "move-pick",
            words().app.task.move_pick.owner,
            known,
            &agents,
            worker,
            &asking.pick,
            &self.saved,
            on_change.clone(),
        );
        let (known, agents) = match worker {
            Some(worker) => on_worker(known, &agents, worker),
            None => (known.to_vec(), agents),
        };
        let picker = (self.team_models)
            .offer(picker, &known, &agents, &asking.pick, on_change)
            .in_a_row(None);
        Some(
            MoveTaskDialog::new(
                "move-task",
                asking.name.clone(),
                asking.model.clone(),
                picker,
                move |_, cx| {
                    let _ = me.update(cx, |this, cx| {
                        this.moving = None;
                        cx.notify();
                    });
                },
            )
            .can_move(asking.pick.model.is_some())
            .on_move(move |_, cx| {
                let _ = moves.update(cx, |this, cx| {
                    if let Some(asked) = this.moving.take() {
                        let pick = &asked.pick;
                        let lead = (pick.model.as_deref(), pick.effort.as_deref());
                        this.model.move_to(&asked.place, Some(lead));
                    }
                    cx.notify();
                });
            }),
        )
    }

    fn menu(&self, head: &ThreadSnapshot, cx: &mut Context<TaskScreen>) -> TaskMenu {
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
        let (editor, on_board) = (self.editor(head), self.model.on_board(&task.id));
        let props = TaskMenuProps {
            editor: editor.as_ref().map(|editor| editor.name.clone().into()),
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
            runs_on: self
                .spots(head, &self.model.items())
                .map(|spots| RunsOnProps {
                    value: spots.value.into(),
                    places: spots
                        .places
                        .into_iter()
                        .map(|spot| TaskPlaceOption {
                            value: spot.value.into(),
                            label: spot.label.into(),
                            hint: spot.hint.map(Into::into),
                            disabled: spot.disabled,
                        })
                        .collect(),
                }),
            shelf: shelves.then_some(ShelfProps {
                to: if scratch {
                    ShelfTo::Board
                } else {
                    ShelfTo::Scratch
                },
            }),
            text: TaskMenuTextOverride {
                open: editor.as_ref().map(|editor| text_in(&editor.name).into()),
                ..TaskMenuTextOverride::default()
            },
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
                    this.attaching = Some(Attaching::default());
                    cx.notify();
                })
            })
            .flatten(),
            on_make_change: (task.to_change == Some(true))
                .then(|| does(TaskModel::make_change))
                .flatten(),
            on_hold: on_board
                .as_ref()
                .filter(|task| can_hold(task))
                .and_then(|task| task.plan.as_ref())
                .map(|plan| {
                    let (holds, plan) = (self.model.clone(), plan.id.clone());
                    Rc::new(move |_: &mut Window, _: &mut App| holds.hold_plan(&plan)) as Act
                }),
            on_open: editor.as_ref().map(|_| {
                let me = me.clone();
                Rc::new(move |_: &mut Window, cx: &mut App| {
                    let _ = me.update(cx, |this, _| this.open_file(None));
                }) as Act
            }),
            on_change_team: on_board
                .as_ref()
                .is_some_and(|task| team_change_of(task).is_some())
                .then(|| here(TaskScreen::change_team))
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
            on_runs_on_move: Some({
                let me = me.clone();
                Rc::new(move |place: SharedString, _: &mut Window, cx: &mut App| {
                    let _ = me.update(cx, |this, cx| this.move_or_ask(&place, cx));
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

    /// Copies its worker's files to a folder here: shown at once as copying, until they are there or the app has said why
    /// not. Pressed again meanwhile, that is the one.
    fn copy_worker(&mut self, copies: Rc<dyn WorkerCopies>, cx: &mut Context<TaskScreen>) {
        let Some(head) = self.model.head() else {
            return;
        };
        if self.copying {
            return;
        }
        let calls = self.live.read(cx).workspace().calls().clone();
        let saving = copies.save(calls, &head.project.id, &head.task.id);
        self.copying = true;
        // Its own from here: the task's tab closed, the copy goes on, and says how it ended.
        cx.spawn(async move |this, cx| {
            saving.await;
            let _ = this.update(cx, |this, cx| {
                this.copying = false;
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Opens a task its lead started.
    fn opens_tasks(&self, cx: &Context<TaskScreen>) -> Opens {
        let me = cx.entity().downgrade();
        Rc::new(move |thread, _, cx| {
            let thread = thread.to_owned();
            let _ = me.update(cx, |this, cx| this.act(ThreadAct::OpenTask(thread), cx));
        })
    }

    /// What its parts do that is the screen's: what they open, and what they say to its lead.
    fn parts_actions(
        &self,
        head: &ThreadSnapshot,
        now: Timestamp,
        cx: &mut Context<TaskScreen>,
    ) -> PartsActions {
        let me = cx.entity().downgrade();
        let (outs, asks) = (me.clone(), me.clone());
        let open_task = self.opens_tasks(cx);
        let attaches = self.model.clone();
        PartsActions {
            see_changes: Some({
                let model = self.model.clone();
                Rc::new(move |_, _| model.changes().show(None))
            }),
            open_in_editor: self.editor(head).map(|editor| {
                let opens = me.clone();
                let open: Act = Rc::new(move |_, cx| {
                    let _ = opens.update(cx, |this, _| this.open_file(None));
                });
                (editor.name, open)
            }),
            copy_worker: crate::views::host(cx).worker_copies().map(|copies| {
                let copier = me.clone();
                let copy: Act = Rc::new(move |_, cx| {
                    let copies = copies.clone();
                    let _ = copier.update(cx, |this, cx| this.copy_worker(copies, cx));
                });
                (self.copying, copy)
            }),
            open_run: Rc::new({
                let me = me.clone();
                move |url, _, cx| {
                    let url = url.to_owned();
                    let _ = me.update(cx, |this, cx| {
                        let task = this.model.head().map(|head| head.task.id.clone());
                        this.with_runs(|runs| open_run(task.as_deref(), &url, None, runs, cx));
                    });
                }
            }),
            to_outputs: Rc::new(move |_, cx| {
                let _ = outs.update(cx, |this, cx| this.set_face(Face::Out, cx));
            }),
            ask_lead: Rc::new(move |words, _, cx| {
                let words = words.to_owned();
                let _ = asks.update(cx, |this, cx| this.act(ThreadAct::PassOn(words), cx));
            }),
            attach: Some(Rc::new(move |pull_request, _, _| {
                let going = attaches.attach(pull_request, false);
                attaches.scope().detach(async move {
                    going.await;
                });
            })),
            started: started_part(&self.model, head, now, &open_task),
        }
    }

    /// The bar is the header: the way back and which task, then where it stands, its faces and what it opens.
    fn bar(
        &self,
        head: &Rc<ThreadSnapshot>,
        items: &[ThreadItem],
        now: Timestamp,
        run: Option<AnyElement>,
        window: &mut Window,
        cx: &mut Context<TaskScreen>,
    ) -> TitleBar {
        let names = self.model.names();
        let agents = self.model.agents().unwrap_or_default();
        let at = now.to_string();
        // Its Ship and its merges as they stand here: pressed or called off, from the press on.
        let outputs = self.model.outputs();
        let ship = outputs.ship(&head.task, self.model.ship_pressed());
        let rerouted = head.task.shipping.is_some() && head.task.shipping != ship;
        let headed = rerouted.then(|| {
            let mut headed = (**head).clone();
            headed.task.shipping.clone_from(&ship);
            headed
        });
        let standing = status_of(
            headed.as_ref().unwrap_or(head),
            items,
            &StandingBy {
                agent_name: &|id| {
                    agents
                        .iter()
                        .find(|agent| agent.id == id)
                        .map_or_else(|| id.to_owned(), |agent| agent.name.clone())
                },
                place: &self.place().title,
                merge_waits: &|change| outputs.waits_green(&head.task, ship.as_ref(), change),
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
        })
        .parts(task_parts(
            head,
            items,
            &self.model,
            self.parts_actions(head, now, cx),
        ));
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
        let back_to = self
            .back_to()
            .1
            .unwrap_or_else(|| head.project.name.clone());
        // An agent's rename types itself into the title; the person's own shows at once.
        let title = SharedString::from(head.task.title.clone());
        let by_agent = self.live.read(cx).agent_rename(&head.task.id);
        let named = SharedString::from(format!("task-title:{}", head.task.id));
        let typed = typed_title(named, &title, by_agent.as_deref(), window, cx);
        let crumb = BackCrumb::new("task-crumb", back_to.clone(), move |_, cx| {
            let _ = backs.update(cx, |this, cx| this.back(cx));
        })
        .props(BackCrumbProps {
            to: back_to.into(),
            kbd: Some(words().app.task.view.back_key.into()),
            title: Some(head.task.title.clone().into()),
            shown: Some(typed),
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
    /// The hosts its one repository, only on this computer, can be put on from its card.
    fn put_on(&self, head: &ThreadSnapshot, cx: &mut Context<TaskScreen>) -> Option<PutOn> {
        let [only] = head.task.here.as_slice() else {
            return None;
        };
        if only.remote.is_some() {
            return None;
        }
        // An older workspace doesn't let a window on another computer.
        let calls = self.live.read(cx).workspace().calls().clone();
        if !(calls.can_call("ListRepositoryOwners") && calls.can_call("PublishRepository")) {
            return None;
        }
        let list = self.connections.data();
        let choices = host_choices(list.as_deref());
        let me = cx.entity().downgrade();
        Some(PutOn {
            hosts: choices.hosts,
            putting: self.putting.read(Clone::clone),
            on_put: Rc::new(move |id, _, cx| {
                let _ = me.update(cx, |this, _| this.put_on_host(id));
            }),
        })
    }

    /// Connects a service beside its outputs.
    fn connect(&self, service: Service) {
        let connecting = self.connecting.downgrade();
        let walk = Connect::new(
            self.model.workspace().clone(),
            self.host.clone(),
            Walks {
                service,
                again: None,
                server: false,
            },
            &self.scope,
            move || {
                if let Some(connecting) = connecting.upgrade() {
                    end_walk(&connecting);
                }
            },
        );
        end_walk(&self.connecting);
        self.connecting
            .update(|connecting| *connecting = Some(walk));
    }

    /// The window came back to the front: a walk in looks at what was brought.
    pub fn came_forward(&self) {
        if let Some(walk) = self.connecting.read(Clone::clone) {
            walk.came_forward();
        }
    }

    /// Opens the form that puts its repository on a host connected; else connects it beside them.
    fn put_on_host(&self, id: &str) {
        let list = self.connections.data();
        let choices = host_choices(list.as_deref());
        let Some(connection) = choices.ready.iter().find(|one| one.id == id) else {
            // One to connect first, by its service.
            if let Ok(service) = serde_json::from_value(serde_json::Value::from(id)) {
                self.connect(service);
            }
            return;
        };
        let Some(head) = self.model.head() else {
            return;
        };
        let [only] = head.task.here.as_slice() else {
            return;
        };
        let ends = || {
            let putting = self.putting.downgrade();
            move || {
                if let Some(putting) = putting.upgrade() {
                    putting.update(|putting| *putting = None);
                }
            }
        };
        let form = PutOnHost::new(
            self.model.workspace().clone(),
            &self.scope,
            &head.project.id,
            &only.repository,
            &only.name,
            &only.branch,
            HostConnection {
                id: connection.id.clone(),
                name: connection.name.clone(),
                product: connection.product,
                thing: thing_on(service_of_product(connection.product)).to_owned(),
            },
            ends(),
            ends(),
        );
        self.putting
            .update(|putting| *putting = Some(Rc::new(form)));
    }

    fn outputs_face(
        &self,
        head: &ThreadSnapshot,
        items: &[ThreadItem],
        window: &mut Window,
        cx: &mut Context<TaskScreen>,
    ) -> AnyElement {
        let face = el(&STYLES, "outputsFace");
        let names = self.model.names();
        let pictures =
            head.task.kind != Some(TaskKind::Review) && !outcome_of(head, items).shots.is_empty();
        if !has_outputs(&head.task) && !pictures {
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
        let place = self.place().name;
        let put_on = self.put_on(head, cx);
        let connecting = self.connecting.read(Clone::clone);
        let home = self.place().title;
        let connects = cx.entity().downgrade();
        // A file a lead's report names, beside it, as beside the thread.
        self.opened.code().set_steps(None);
        let opened = self.opened.clone();
        let named = (connecting.is_none() && opened.code().is_open())
            .then(|| {
                let ran = ran_last(items);
                let page = opened.is_page();
                self.benches.beside(page, window, cx, |width, window, cx| {
                    (opened.code()).panel(width, Timestamp::now(), &ran, window, cx)
                })
            })
            .flatten();
        let face = match (&connecting, &named) {
            (Some(_), _) => el(&STYLES, "withPanel"),
            (None, Some((width, _))) => {
                el(&STYLES, "withPanel").style("--panel-width", format!("{width}px"))
            }
            (None, None) => face,
        };
        let whole = f32::from(window.viewport_size().width);
        // Beside the panel, as wide as it leaves (`.withPanel`'s columns).
        let panel = (whole * 0.38).clamp(420., 600.);
        let words = outputs(&Shown {
            width: match (&connecting, &named) {
                (Some(_), _) => whole - panel,
                (None, Some((width, _))) => whole - width,
                (None, None) => whole,
            },
            put_on,
            head,
            items,
            model: &self.model,
            names: &names,
            saved: &self.saved,
            place: &place,
            on_file: Some({
                let model = self.model.clone();
                Rc::new(move |path, _, _| model.changes().show(path))
            }),
            tell,
            on_connect: Rc::new(move |_, cx| {
                let _ = connects.update(cx, |this, _| {
                    let head = this.model.head();
                    if let Some(host) = head.as_ref().and_then(|head| head.host.as_ref()) {
                        this.connect(service_of_product(host.product));
                    }
                });
            }),
        });
        let face = face.element(selectable(&self.outputs_words, words));
        match connecting {
            Some(walk) => {
                let connecting = self.connecting.clone();
                face.element(connect_panel(&walk, &home, move |_, _| {
                    end_walk(&connecting);
                }))
            }
            None => match named {
                Some((_, bench)) => face.element(bench),
                None => face,
            },
        }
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
            error: self.model.error().map(Into::into),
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
                            this.abandoning =
                                this.model.error().map(|_| Abandoning { abandoned: true });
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
        let Attaching { value, start } = self.attaching.clone()?;
        let me = cx.entity().downgrade();
        let (closes, model) = (me.clone(), self.model.clone());
        // A dialog of its own at each step, so the second starts with its own focus.
        let (step, back) = (start.is_some(), me.clone());
        Some(
            AttachPullRequest::new(
                if step {
                    "attach-pull-request-start"
                } else {
                    "attach-pull-request"
                },
                AttachPullRequestProps {
                    start,
                    default_value: value.into(),
                    busy: self.conversation().busy().contains(presses::ATTACH),
                    error: self.model.error().map(Into::into),
                },
            )
            .on_attach(move |pull_request, start, _, cx| {
                let going = model.attach(pull_request, start);
                let value = pull_request.to_owned();
                let _ = me.update(cx, |_, cx| {
                    cx.spawn(async move |this, cx| {
                        let Some(done) = going.await else { return };
                        let _ = this.update(cx, |this, cx| {
                            this.attaching =
                                (done.kind == AttachmentKind::Start).then(|| Attaching {
                                    value,
                                    start: Some(StartFrom {
                                        name: done.name.into(),
                                        source: done.source.into(),
                                        own: done.own.get() as u32,
                                    }),
                                });
                            cx.notify();
                        });
                    })
                    .detach();
                });
            })
            .on_back(move |_, cx| {
                let _ = back.update(cx, |this, cx| {
                    this.conversation().dismiss_error();
                    if let Some(attaching) = &mut this.attaching {
                        attaching.start = None;
                    }
                    cx.notify();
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
        if Selection::copied(&self.outputs_words, event, cx)
            || self.pressed(&event.keystroke, window, cx)
        {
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
        // What it changed, wherever the focus is: even while something is typed.
        if keystroke.key == "d" && modifiers.secondary(cx) && modifiers.number_of_modifiers() == 1 {
            let changed = self
                .model
                .head()
                .is_some_and(|head| !head.task.files.is_empty());
            if changed {
                self.model.changes().show(None);
            }
            return changed;
        }
        // ⌥↓ and ⌥↑: the next and the last of the code the thread names.
        if !self.within
            && let Some(forward) = steps(keystroke)
            && self.face() == Face::Talk
            && !typed(window)
        {
            self.step(forward, cx);
            return true;
        }
        if self.within || modifiers.number_of_modifiers() > 0 {
            return false;
        }
        // Never while something is typed, or with something else open.
        if self.abandoning.is_some()
            || self.team.is_some()
            || self.model.turn_undo().asked().is_some()
            || self.attaching.is_some()
            || self.moving.is_some()
            || self.browsing.is_some()
            || self.model.changes().is_open()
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
            "escape" if self.opened.close() => {}
            // Back to the project with nothing focused: a button that has the keys keeps the person here.
            "escape" if self.unfocused(window, cx) => self.back(cx),
            "c" => self.set_face(Face::Talk, cx),
            "o" => self.set_face(Face::Out, cx),
            "g" if graph => self.set_face(Face::Graph, cx),
            "p" => return self.page_key(cx),
            _ => return false,
        }
        true
    }

    /// Whether nothing in it has the focus, as the web's page has it (`document.body`): what was focused may be gone, and
    /// a press on the page itself or on its words focuses only the page.
    fn unfocused(&self, window: &Window, cx: &App) -> bool {
        window.focused(cx).is_none_or(|focus| {
            !focus.is_rendered(window)
                || focus == self.focus
                || self.selection.read(cx).has_keys(window)
        })
    }

    /// p puts the task's page beside the conversation, its run's where it has none yet, and takes it away again.
    fn page_key(&mut self, cx: &mut Context<TaskScreen>) -> bool {
        let Some(head) = self.model.head() else {
            return false;
        };
        self.set_face(Face::Talk, cx);
        let me = cx.weak_entity();
        let first = move |cx: &mut App| {
            let _ = me.update(cx, |this, cx| this.first_page(cx));
        };
        toggle(&head.task.id, first, cx);
        true
    }

    /// Opens the page of the run that runs; with none, its last run's address on this computer brings that run back, as a
    /// link to it does.
    fn first_page(&mut self, cx: &mut Context<TaskScreen>) {
        let Some(head) = self.model.head() else {
            return;
        };
        let runs = (head.task.launches.iter())
            .find(|launch| launch.ended.is_none() && launch.url.is_some());
        if let Some(launch) = runs {
            let run = RunOpen {
                id: launch.id.clone(),
                shown: launch.shown.clone(),
                task_id: Some(head.task.id.clone()),
                runnable_id: launch.runnable_id.clone(),
            };
            let url = launch.url.clone().unwrap_or_default();
            self.opens_address(&url, Some(run), cx);
            return;
        }
        let cards = run_cards_of(&self.model.items());
        let last = cards.iter().rev().find_map(|card| {
            let of_it = card.task_id.as_deref() == Some(head.task.id.as_str());
            card.url
                .as_deref()
                .filter(|url| of_it && is_local_address(url))
        });
        if let Some(url) = last {
            self.opens_address(url, None, cx);
        }
    }

    /// What it changed is read from git as the task opens, and again as its outputs show: the person's own edits too.
    fn look_at_files(&mut self, head: &ThreadSnapshot) {
        let task = &head.task.id;
        if self.editors.as_ref().is_none_or(|(of, _)| of != task) {
            let editors = Editors::new(
                self.model.workspace().clone(),
                self.elsewhere.clone(),
                self.choice.clone(),
                task,
                &self.scope,
            );
            self.editors = Some((task.clone(), editors));
        }
        if self.parked {
            return;
        }
        let now = ReadsFiles {
            task: self.shown,
            outputs: self.shown && self.face() == Face::Out,
            changes: self.shown && self.model.changes().is_open(),
        };
        let was = std::mem::replace(&mut self.reads_files, now);
        if (now.task && !was.task) || (now.outputs && !was.outputs) || (now.changes && !was.changes)
        {
            self.model.read_files();
        }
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
        // A call waiting is answered in the conversation, ahead of a view picked earlier.
        self.face = Some(if head.attention.is_empty() {
            chosen_face(&head.task.id).unwrap_or_else(|| opening_face(head))
        } else {
            Face::Talk
        });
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
        let composer = self.composer.downgrade();
        let help: OnHelp = Rc::new(move |fix, printed, cx| {
            let _ = composer.update(cx, |composer, _| composer.help(&fix, printed));
        });
        let foot =
            cx.new(|cx| FootView::new(&workspace, &project, at, &saved, Some(help), again, cx));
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
            let reading = match self.model.error() {
                None => el(&STYLES, "reading").element(ThreadMeasure::new().child(
                    ThreadSkeleton::new("task-reading", words().app.shared.pending.thread),
                )),
                Some(error) => el(&STYLES, "loading").element(read_failed(
                    "task-read-failed",
                    error,
                    self.model.workspace().reads(),
                )),
            };
            return window_of(
                reading.into_any_element(),
                Vec::new(),
                None,
                Vec::new(),
                &self.focus,
                cx,
            );
        };
        if self.project.as_deref() != Some(head.project.id.as_str()) {
            self.project = Some(head.project.id.clone());
            self.hold();
        }
        self.open(&head);
        // A message found by a search: the conversation opens on it.
        if self.shown
            && let Some(item) = take_for(&self.thread_id)
        {
            self.show_item(&item, cx);
        }
        self.ticks.shown(self.shown, self.moves(&head));
        if self.shown {
            self.draft_versions.check();
        }
        let items = self.model.items();
        // A canvas its lead publishes or opens beside the conversation opens as it arrives.
        if self.shown
            && self.thread.as_ref().is_some_and(|thread| thread.held.read)
            && let Some(open) = self.arrivals.heard(&items)
        {
            self.go_to_canvas(open, cx);
        }
        self.look_at_files(&head);
        self.outcomes.look(&head.task.id, &items);
        self.limits
            .look(&head, &self.model.agents().unwrap_or_default(), now);
        let (run, ran) = match self.draw_runs(&head, &now.to_string(), cx) {
            Some(drawn) => (Some(drawn.button), drawn.over),
            None => (None, None),
        };
        let bar = self.bar(&head, &items, now, run, window, cx);
        let shown = match self.within {
            true => Face::Talk,
            false => self.shown_face(&head),
        };
        // What was selected in Outputs goes with them.
        if shown != Face::Out && !self.outputs_words.read(cx).is_empty() {
            self.outputs_words.update(cx, Selection::clear);
        }
        let face = match shown {
            // Apart from the bar, the foot and what is open over it, which what streams on the thread doesn't draw; but where a
            // panel of its own goes over the board, drawn with it by what holds both.
            Face::Talk if self.benches.over_a_board() => {
                self.conversation_face(&head, &items, now, window, cx)
            }
            Face::Talk => parts::part("conversation", cx, |this, window, cx| {
                let Some(head) = this.model.head() else {
                    return div().into_any_element();
                };
                let items = this.model.items();
                this.conversation_face(&head, &items, Timestamp::now(), window, cx)
            })
            .into_any_element(),
            Face::Out => {
                let face = self.outputs_face(&head, &items, window, cx);
                let mut shell = self.opened.shell(false);
                self.links_of(&mut shell, &head.task.id, cx);
                ThreadShellProvider::new(shell, face).into_any_element()
            }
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
        if let Some(dialog) = self.move_dialog(cx) {
            over.push(dialog.into_any_element());
            let every = self.team_models.over("move-models");
            over.extend(every.map(IntoElement::into_any_element));
        }
        over.extend(self.models_browser(cx).map(IntoElement::into_any_element));
        // Drawn apart, so what scrolls in it, and what is written there, draws none of the task under it.
        self.model.changes().look(&head);
        if self.model.changes().is_open() {
            let part = parts::part("changes", cx, |this, window, cx| {
                this.changes_dialog(window, cx)
                    .unwrap_or_else(|| div().into_any_element())
            });
            over.push(part.into_any_element());
        }
        if let Some(asked) = self.model.turn_undo().asked()
            && !self.model.changes().is_open()
        {
            over.push(undo_dialog(&self.model, asked).into_any_element());
        }
        over.extend(ran);
        over.extend(self.opened.lightbox().map(IntoElement::into_any_element));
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
                &self.team_models,
            );
            over.push(dialog.into_any_element());
        }
        let bar = (!self.within).then(|| bar.into_any_element());
        let posts_itself = self
            .app_settings
            .data()
            .is_some_and(|settings| settings.post_team_reviews);
        let under = reach(&head, &self.model, posts_itself);
        window_of(face, over, bar, under, &self.focus, cx)
    }
}

/// Ends a walk in to a service, taken out before it closes, as closing it says it changed.
fn end_walk(connecting: &State<Option<Rc<Connect>>>) {
    if let Some(walk) = connecting.update(Option::take) {
        walk.close();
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
    .busy(asked.busy)
    .return_focus({
        // The message it was asked from is gone by then: what it said is in the composer, which takes the keys.
        let model = model.clone();
        move |_, _| {
            (model.composing().drafts).focus_draft(model.draft(), None);
            None
        }
    });
    if let Some(refused) = asked.refused {
        if !refused.files.is_empty() {
            let reviews = model.clone();
            dialog = dialog.on_review_edits(move |_, _| {
                let first = reviews.turn_undo().review_edits();
                reviews.changes().show(first.as_deref());
            });
        }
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

/// Opens a project's artifacts, in their room; the one asked for ([`ask_to_open`]) opens there as itself.
pub fn open_artifacts(goes: &Goes, workspace: &str, project_id: String, cx: &mut App) {
    let place = Place::on(
        workspace.to_owned(),
        Where::Project {
            project_id,
            search: crate::navigation::place::ProjectSearch {
                room: Some("artifacts".into()),
                section: None,
                automation: None,
            },
        },
    );
    goes.go(place, cx);
}

/// Opens an artifact as itself, in its project's artifacts.
pub fn opens_artifact(
    goes: &Goes,
    workspace: &str,
    project_id: String,
    artifact: &str,
    cx: &mut App,
) {
    ask_to_open(workspace, &project_id, artifact);
    open_artifacts(goes, workspace, project_id, cx);
}

/// The task's window: its bar, the face under it, and what is open over both.
fn window_of(
    face: AnyElement,
    over: Vec<AnyElement>,
    bar: Option<AnyElement>,
    under: Vec<El>,
    focus: &FocusHandle,
    cx: &mut Context<TaskScreen>,
) -> AnyElement {
    let mut window: El = el(&STYLES, "window");
    if let Some(bar) = bar {
        window = window.element(bar);
    }
    for line in under {
        window = window.child(line);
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
