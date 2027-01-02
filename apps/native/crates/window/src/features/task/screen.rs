//! A task's screen (the renderer's `TaskScreen` and `TaskView`): the way back and which task, where it stands, its faces
//! and what it opens, in one bar; under it the face on show, its conversation with the composer that talks to its lead,
//! or what it made.
//!
//! Its rounds are made again only as what they are made of moves: its items, its head, a word streamed, or the minute
//! (the second, while its clock runs). Hidden, it reads nothing and makes nothing.
//!
//! What it does is in its folder: its thread (`rounds`), its faces (`faces`), its bar (`bar`), what is pressed (`acts`) and
//! its dialogs (`dialogs`).

mod acts;
mod bar;
mod dialogs;
mod faces;
mod rounds;

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use althar_client::reads::{Watch, keys};
use althar_contract::{
    AppSettings, AttentionRequestKind, ConnectionList, Launch, ProjectList, ThreadItem,
    ThreadSnapshot,
};
use althar_kit::css::{Anew, El, Module, el};
use althar_kit::text::Selection;
use althar_kit_chrome::attach_pull_request::StartFrom;
use althar_kit_reads::shell::{ThreadShell, ThreadShellProvider};
use althar_kit_thread::thread::ThreadMeasure;
use althar_kit_thread::thread_skeleton::ThreadSkeleton;
use althar_kit_thread::virtual_blocks::{Blocks, SaysItself};
use althar_store::screens::Thread;
use althar_store::wire::CollectionKey;
use althar_words::words;
use futures_lite::future::BoxedLocal;
use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, Context, Entity, FocusHandle, InteractiveElement,
    IntoElement, KeyDownEvent, Keystroke, ListOffset, ListScrollEvent, ListState, ParentElement,
    Render, SharedString, Styled, Subscription, Task, WeakEntity, Window, div, px,
};

use self::dialogs::undo_dialog;
use super::calls_view::{Refused, Take};
use super::changes_view::{OpensIn, changes};
use super::chosen_faces::{choose_face, chosen_face};
use super::composer_view::{AsideParts, ComposerPane};
use super::computer_view::ComputerHere;
use super::helper_work::HelperWork;
use super::limits::FreshLimits;
use super::model::TaskModel;
use super::moving;
use super::opening_view::reach;
use super::review_outcomes::ReviewOutcomes;
use super::rounds_view::{DrawnBlock, Revealed, Rounds};
use super::standing::{Face, calls_of, opening_face};
use super::started_view::{Opens, board_of, counts_down};
use crate::data::agent_renames::AgentRenames;
use crate::features::browser::host::{open_run, opens, opens_links, reopen, toggle};
use crate::features::browser::opener::{
    ConversationRuns, Links, PageRun, is_local_address, run_cards_of,
};
use crate::features::canvases::arrivals::Arrivals;
use crate::features::canvases::beside::Conversing;
use crate::features::canvases::draft_versions::DraftVersions;
use crate::features::canvases::model::OpenCanvas;
use crate::features::canvases::view::CanvasScreen;
use crate::features::connections::walk::Connect;
use crate::features::finder::reveal_search::{Hears, on_wanted, take_for};
use crate::features::foot::view::{FootAt, FootView, OnHelp};
use crate::features::project::talk_view::PILL;
use crate::features::runs::running::RunsFor;
use crate::features::runs::running_view::RunsView;
use crate::features::team::{ChangeTeam, view::team_dialog};
use crate::host::Hosted;
use crate::model::{Scope, State};
use crate::navigation::{At as Where, Place};
use crate::shared::cards::put_on_host::PutOnHost;
use crate::shared::cards::run_of::RunOpen;
use crate::shared::code::open_in::{EditorChoice, EditorKept, Editors, WorkspaceEditors};
use crate::shared::code::picture_view::pictures;
use crate::shared::code::view::{CodeBeside, CodeSaid, editors_elsewhere, steps};
use crate::shared::composer::comments::CommentOn;
use crate::shared::composer::drafts::draft_key;
use crate::shared::conversation::Conversation;
use crate::shared::conversation::earlier::{Earlier, older_page};
use crate::shared::dictation::Voice;
use crate::shared::models::browser::{Browsing as TeamModels, ModelsBrowser};
use crate::shared::tasks::by_thread::task_of_thread;
use crate::shared::thread::host_view::{KeptShell, ThreadHost};
use crate::shared::thread::rounds::RoundAtWork;
use crate::shared::thread::rows::{MadeOf, RowsOf, Times};
use crate::shared::thread::view::{Answering, PartReads, ThreadAct, Trusting};
use crate::shared::thread::workbench_view::{Benches, OverBoard};
use crate::shared::thread::writing::Streams as Writing;
use crate::shared::ticks::Ticks;
use crate::shared::window::preferences::{PreferenceStore, PreferencesModel};
use crate::shared::window::read_failed::read_failed;
use crate::shared::words::{WorkspaceName, workspace_name};
use crate::state::Saved;
use crate::styles;
use crate::views::live::{Holds, Live, Streams, clocked, scope};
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
    /// Abandoned, those of the pull requests it was to close that are still open, by address, offered again: none until
    /// then.
    left: Option<Vec<String>>,
}

/// Attaching it to a pull request asks which; then, where its branch isn't based on that one's head, whether to start it
/// there.
#[derive(Clone, Debug, Default)]
struct Attaching {
    value: String,
    start: Option<StartFrom>,
}

/// What a row of its thread is drawn from.
struct Row {
    of: Rc<RowsOf<ThreadSnapshot, Vec<ThreadItem>>>,
    /// Its own block, and no other of the thread's: a row keeps what it was measured from for as long as the thread is open.
    block: DrawnBlock,
    /// The review last shown, opened in the thread, and how often one was.
    revealed: Option<(String, usize)>,
    times: Times,
}

impl PartialEq for Row {
    fn eq(&self, other: &Row) -> bool {
        self.of == other.of && self.times == other.times && self.says_the_same(other)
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
    renames: AgentRenames,
    goes: Goes,
    holds: Holds,
    saved: Saved,
    model: Rc<TaskModel>,
    composer: Entity<ComposerPane>,
    /// Its thread as the store last gave it.
    thread: Option<Arc<Thread>>,
    task: Option<String>,
    project: Option<String>,
    /// Whether it was drawn by its project's board since it came to show.
    by_board: bool,
    /// A task its lead started counts down to starting.
    counting: bool,
    /// Of how many it was found.
    counted: usize,
    shown: bool,
    views_made: u64,
    blocks: Blocks,
    /// The words selected in its thread.
    selection: Entity<Selection>,
    /// And those selected in its Outputs.
    outputs_words: Entity<Selection>,
    rounds: Option<Rc<Rounds>>,
    made_of: Option<MadeOf<ThreadSnapshot, Vec<ThreadItem>>>,
    /// What of them streams, and how many rounds were made again alone as a word came in.
    streams_in: Option<Writing<RoundAtWork>>,
    rounds_made: u64,
    /// Told how often anything it hears moved.
    heard: u64,
    /// What stands above the person's last message, which is what moves one.
    stands:
        crate::shared::conversation::moving::StandsOn<crate::shared::thread::rounds::RoundBlock>,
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
    refused: HashMap<String, Refused>,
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
    beside: Option<AnyView>,
    /// The project's runs and terminals, along its foot, once its project is known.
    foot: Option<Entity<FootView>>,
    /// The canvas shown there, by its id, where it is one.
    canvas: Option<String>,
    /// What its thread's parts are given, while nothing it is made of moves.
    shell: KeptShell<(CodeSaid, String, Option<String>, Links)>,
    /// Its use of this computer, where the window has one.
    pub(super) computer: Option<ComputerHere>,
    focus: FocusHandle,
    _observing: [Subscription; 2],
    _telling: Task<()>,
    _ticking: Task<()>,
    /// It is told that only the time moved.
    ticked: bool,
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
        // It alone draws what its models read, and its composer, which it tells.
        let scope = scope.reads_alone();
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
            cx,
        );
        let opened = ThreadHost::new(workspace.clone(), &thread_id, code, parts.clone(), &scope);
        let told = scope.clone();
        let app_settings = workspace
            .reads()
            .watch(&keys::settings(), true, move || told.landed());
        let told = scope.clone();
        let projects = workspace
            .reads()
            .watch(&keys::projects(), true, move || told.landed());
        let own_scope = scope.clone();
        let benches = Benches::new(&saved, &scope);
        let (clock, ticking) = clocked(&scope, cx, |this: &mut TaskScreen| this.ticked = true);
        let ticks = Ticks::new(&clock);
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
                                if let Some(head) = this.model.head() {
                                    let changes = this.model.changes();
                                    changes.show_waiting(&head, &comment.id, &spot.line.path);
                                }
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
                if !std::mem::take(&mut this.ticked) {
                    this.heard += 1;
                }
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
                .watch(&keys::connections(), false, move || told.landed())
        };
        let browser = ModelsBrowser::new(&workspace, &saved, &own_scope);
        let team_models = TeamModels::new(&workspace, &saved, &own_scope);
        let wanted = {
            let told = own_scope.clone();
            on_wanted(move || told.landed())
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
            renames: live.read(cx).renames(),
            live,
            goes,
            saved,
            model,
            composer,
            voice,
            thread: None,
            task: None,
            project: None,
            by_board: false,
            counting: false,
            counted: 0,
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
            stands: Default::default(),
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
            beside: None,
            foot: None,
            canvas: None,
            shell: KeptShell::default(),
            computer: None,
            focus: cx.focus_handle(),
            thread_id,
            _observing: observing,
            _telling: telling,
            _ticking: ticking,
            ticked: false,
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
            self.by_board = false;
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
    pub fn asks_lead(&self, words: &str, cx: &mut Context<TaskScreen>) {
        self.model.ask_lead(words);
        cx.notify();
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
        let me = cx.weak_entity();
        let close = move |_: &mut Window, cx: &mut App| {
            let _ = me.update(cx, |this, cx| this.set_beside(None, cx));
        };
        let conversing = Conversing {
            live: self.live.clone(),
            goes: self.goes.clone(),
            workspace: self.workspace.clone(),
            project_id: self.project.clone().unwrap_or_default(),
            comments: self.model.composing().comments.clone(),
            draft: self.model.draft().to_owned(),
        };
        let screen = conversing.beside(open, close, cx);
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
        let workspace = self.model.workspace().clone();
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

    /// What it shows of the project's board moved (its own card, its team, the tasks and artifacts its lead started): it is drawn
    /// again. It hears of what it read of it, so what an agent does in another task draws nothing here.
    fn board_moved(&mut self, cx: &mut Context<TaskScreen>) {
        if self.shown && (self.model.stood().moved() | self.parts.board_moved()) {
            if let Some(head) = self.model.head() {
                self.count(&head);
            }
            // `heard` moves as this is told, so its rounds are made again.
            cx.notify();
        }
    }

    /// Finds whether a task its lead started counts down, by the board as it stands. Again as `head` names another: the board
    /// may have had its card before.
    fn count(&mut self, head: &ThreadSnapshot) {
        let started = head.started.as_deref().unwrap_or_default();
        self.counted = started.len();
        self.counting = !started.is_empty()
            && board_of(&self.model, &head.project.id)
                .is_some_and(|board| counts_down(&board, started));
    }

    /// The person scrolled: within a view of the top, the next earlier page is read, where there is one. A page that failed is read
    /// again only once they scroll back to the top.
    fn scrolled(&mut self, at_top: bool, cx: &mut Context<TaskScreen>) {
        if self.earlier.scrolled(at_top, self.whole()) && self.ready() {
            self.read_earlier(cx).detach();
        }
    }

    /// Reads the next earlier page: done once read, or failed with why, for the screen to say.
    pub fn read_earlier(&mut self, cx: &mut Context<TaskScreen>) -> Task<()> {
        let workspace = self.model.workspace().clone();
        self.earlier.begin();
        cx.notify();
        let older = older_page(&workspace, &self.key());
        cx.spawn(async move |this: WeakEntity<TaskScreen>, cx| {
            let failed = older.await;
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
    pub fn back_to(&self) -> (Place, Option<String>) {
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

    fn settings(&self, section: &str, cx: &mut App) {
        let place = Place::settings(section).in_workspace(self.workspace.clone());
        self.goes.go(place, cx);
    }

    /// Opens a task its lead started.
    fn opens_tasks(&self, cx: &Context<TaskScreen>) -> Opens {
        let me = cx.entity().downgrade();
        Rc::new(move |thread, _, cx| {
            let thread = thread.to_owned();
            let _ = me.update(cx, |this, cx| this.act(ThreadAct::OpenTask(thread), cx));
        })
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

    /// The window came back to the front: a walk in looks at what was brought.
    pub fn came_forward(&self) {
        if let Some(walk) = self.connecting.read(Clone::clone) {
            walk.came_forward();
        }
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
        let workspace = self.model.workspace().clone();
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

impl TaskScreen {
    /// What the task changed, over its window, while it is open.
    fn changes_over(
        &mut self,
        window: &mut Window,
        cx: &mut Context<TaskScreen>,
    ) -> Option<althar_kit_outputs::ChangeView> {
        let head = self.model.head()?;
        if !self.model.changes().is_open() {
            return None;
        }
        let refused = self.model.turn_undo().review_files();
        let (actions, open) = self.open_in_change(&head, cx);
        let image = pictures(
            "change-pictures",
            self.model.workspace(),
            self.model.scope(),
            &head.thread_id,
            window,
            cx,
        );
        let opens_in = OpensIn {
            actions,
            open,
            own_app: self.opened.own_app(),
        };
        changes(
            &head,
            &self.model,
            &refused,
            althar_words::clock::now(),
            opens_in,
            Some(image),
        )
    }
}

impl Render for TaskScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<TaskScreen>) -> impl IntoElement {
        if let Some(thread) = self.thread.clone() {
            self.model.read(&thread);
        }
        let now = althar_words::clock::now();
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
        // The board it is first drawn by as it shows: only one that moves after that draws it again.
        if self.shown && !std::mem::replace(&mut self.by_board, self.shown) {
            self.count(&head);
        }
        self.open(&head);
        // A message found by a search: the conversation opens on it.
        if self.shown
            && let Some(item) = take_for(&self.thread_id)
        {
            self.show_item(&item, cx);
        }
        if self.counted != head.started.as_ref().map_or(0, Vec::len) {
            self.count(&head);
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
        let ran = self.draw_runs(&head, &now.to_string(), cx);
        let ran = ran.and_then(|drawn| drawn.over);
        // A part of its own, drawn with the rest and by itself: a button of it that is pressed or pointed at eases its colour, a
        // frame at a time, with nothing under it drawn.
        let bar = parts::part_by("bar", Anew, cx, |this, window, cx| {
            let Some(head) = this.model.head() else {
                return div().into_any_element();
            };
            let (items, now) = (this.model.items(), althar_words::clock::now());
            let run = this.draw_runs(&head, &now.to_string(), cx);
            let run = run.map(|drawn| drawn.button);
            this.bar(&head, &items, now, run, window, cx)
                .into_any_element()
        });
        // All but the edge of the task stands behind what it changed: as it was, until that closes.
        let behind = self.model.changes().is_open();
        let bar = bar.stays(behind);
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
                this.conversation_face(&head, &items, althar_words::clock::now(), window, cx)
            })
            .stays(behind)
            .into_any_element(),
            Face::Out => parts::part("outputs", cx, |this, window, cx| {
                let Some(head) = this.model.head() else {
                    return div().into_any_element();
                };
                let face = this.outputs_face(&head, &this.model.items(), window, cx);
                let mut shell = this.opened.shell(false);
                this.links_of(&mut shell, &head.task.id, cx);
                ThreadShellProvider::new(shell, face).into_any_element()
            })
            .stays(behind)
            .into_any_element(),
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
        // What it changed, in a part of its own: read through, it draws neither its task's window under it nor the bar.
        self.model.changes().look(&head);
        if self.model.changes().is_open() {
            let changes = parts::part("changes", cx, |this, window, cx| {
                this.changes_over(window, cx)
                    .map_or_else(|| div().into_any_element(), IntoElement::into_any_element)
            });
            over.push(changes.into_any_element());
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
    if let Some(walk) = connecting.take() {
        walk.close();
    }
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
