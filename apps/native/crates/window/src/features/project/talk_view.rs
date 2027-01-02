//! The coordinator's conversation as the project's screen shows it (the renderer's `ProjectView`'s talk column): its
//! thread, drawn in part, with the plans it proposed as cards, over the composer that tells it something.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use althar_client::reads::cache::Watch;
use althar_client::reads::keys;
use althar_contract::{
    CoordinatorSnapshot, FinderQuery, FinderQueryKind, PlanStep, PlanStepKey, SearchDocuments,
    TaskPhase, ThreadItem, ThreadSnapshot,
};
use althar_kit::css::{Module, el};
use althar_kit::dom::InFront;
use althar_kit::foundations::{Icon, IconName};
use althar_kit::primitives::{IconButton, IconButtonSize, LinkButton, Problem};
use althar_kit::text::Selection;
use althar_kit_composer::behind::{Behind, BehindProps};
use althar_kit_composer::composer::{Composer, ComposerHandlers, ComposerProps};
use althar_kit_reads::shell::{CanvasRef, ThreadShellProvider};
use althar_kit_thread::asides::{Aside as KitAside, AsideMoves as KitMoves, AsidePill};
use althar_kit_thread::clear_chat::{ClearChatDialog, ClearKind as KitClear, ClearedLine};
use althar_kit_thread::not_brought_in::{Missed, NotBroughtIn, Tried};
use althar_kit_thread::part::Held;
use althar_kit_thread::task_face::{TaskFace, clear};
use althar_kit_thread::thread::ThreadMeasure;
use althar_kit_thread::thread_skeleton::ThreadSkeleton;
use althar_kit_thread::virtual_blocks::{
    Block as KitBlock, Blocks, DrawnOf, Ending, SaysItself, VirtualBlocks,
};
use althar_kit_thread::you::You;
use althar_store::screens::Thread;
use althar_store::wire::CollectionKey;
use althar_words::words;
use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, Context, Entity, FocusHandle, IntoElement,
    ListScrollEvent, ParentElement, Render, SharedString, Styled, Subscription, Task, WeakEntity,
    Window, div,
};
use jiff::Timestamp;

use super::asides::{
    Aside, AsideOpen, COORDINATOR, Keep, asides_of, asides_text, glimpse_of, note_of,
    opens_in_place, passages_of, with_open_aside,
};
use super::asides_model::{AsideMoves, AsideWays, AsidesModel, Seen, Unsaid};
use super::card_view::{CardAct, Cards, card, drafting};
use super::clear_chat::{ClearKind, cleared_line_shown, command};
use super::drafting_card::Placed;
use super::first_connections_card::FirstCard;
use super::talk::TalkModel;
use crate::features::automations::thread_view::{AutomationCards, CardsWith, automation};
use crate::features::board::lanes::{Task as BoardedTask, lanes_of};
use crate::features::board::screen::BoardScreen;
use crate::features::browser::host::{links, opens, opens_links, reopens};
use crate::features::browser::opener::{ConversationRuns, Links, PageRun, run_cards_of};
use crate::features::canvases::arrivals::Arrivals;
use crate::features::canvases::beside::{Conversing, opens_artifact};
use crate::features::canvases::draft_versions::DraftVersions;
use crate::features::canvases::model::OpenCanvas;
use crate::features::elsewhere::unsent::UnsentBringIns;
use crate::features::elsewhere::unsent_bring_in::UnsentBringIn;
use crate::features::finder::reveal_search::{Hears as HearsWanted, on_wanted, take_for};
use crate::features::project::flight::Flights;
use crate::features::repositories::fork_offer::fork_offer;
use crate::features::repositories::model::RepositoriesModel;
use crate::features::task::changes::ran_last;
use crate::features::task::composer_view::{AsideParts, RUNS, merging_back, merging_pills};
use crate::features::task::screen::TaskScreen;
use crate::features::team::ChangesTeam;
use crate::navigation::{At, Place, place::ProjectSearch};
use crate::shared::cards::run_of::RanAt;
use crate::shared::cards::run_of::{RunOpen, fix_of, printed_by};
use crate::shared::code::open_in::EditorKept;
use crate::shared::code::view::{CodeBeside, CodeSaid, Steps, editors_elsewhere};
use crate::shared::composer::attachments::{Receiver, takes_images};
use crate::shared::composer::chips_view::{Reopens, comment_chips};
use crate::shared::composer::comments::CommentOn;
use crate::shared::composer::composer_commands::{
    ComposerCommand, aside_command_of, commands_of, compact_command_of, coordinator_goal_of,
    interrupt_command_of, model_command_of, press_of,
};
use crate::shared::composer::help_me_fix::{Fix, HelpMeFix};
use crate::shared::composer::kit;
use crate::shared::composer::plan_it::{AskSession, PlansAsked, plan_it};
use crate::shared::conversation::composer::Sending;
use crate::shared::conversation::earlier::{Earlier, older_page};
use crate::shared::conversation::moving::{Folding, StandsOn, messages_of, moving};
use crate::shared::conversation::quote_selected::quote_selected;
use crate::shared::conversation::{Composing, Hears};
use crate::shared::dictation::view::dictating;
use crate::shared::dictation::{Destination, Voice, voice_of};
use crate::shared::items::model::with_queued;
use crate::shared::merges::pinned_merges::PinnedMerges;
use crate::shared::models::agents::can_pick;
use crate::shared::models::browser::Browsing;
use crate::shared::models::choice::Choice;
use crate::shared::models::context_meter::{Compacting, Used, context_meter};
use crate::shared::models::view::{OnChoice, model_choice};
use crate::shared::tasks::running::{pill_of, run_id_of};
use crate::shared::thread::artifact_view::newest_in_blocks;
use crate::shared::thread::blocks::{Block, TurnAtWork, held_by_failed, with_turn};
use crate::shared::thread::host_view::{KeptShell, ThreadHost};
use crate::shared::thread::rows::{MadeOf, RowsOf, Times};
use crate::shared::thread::view::{
    Answering, DrawAutomation, Draws, PartReads, ThreadAct, althar_mark, earlier_turns, ending_of,
};
use crate::shared::thread::r#virtual::{said_in, stop_in};
use crate::shared::thread::workbench_view::{Benches, OverBoard};
use crate::shared::thread::writing::{Heard, Streams as Writing};
use crate::shared::ticks::Ticks;
use crate::shared::window::preferences::{PreferenceStore, PreferencesModel};
use crate::shared::window::read_failed::read_failed;
use crate::shared::words::{MINUTE, SECOND, ago};
use crate::state::Saved;
use crate::styles;
use crate::views::live::{Holds, Live, Streams, clocked, scope};
use crate::views::parts;
use crate::views::{Goes, Going, host};

/// How many earlier pages are read for an item a search found, at most.
const PAGES: usize = 10;

/// How far past where a thread starts the asides pill over it reaches: 8px down and 30px high, and 16px clear of it
/// (Project.module.css' `--thread-under`).
pub(crate) const PILL: f32 = 24.;

/// Long enough for a frame, which makes the blocks of what was read.
const FRAME: std::time::Duration = std::time::Duration::from_millis(50);

static STYLES: Module = styles::module("renderer/features/project/Project.module.css");
static ASIDES: Module = styles::module("renderer/features/project/Asides.module.css");

/// The coordinator's blocks, and what each is drawn with.
struct Made {
    /// Each held by all that were made with it, so a word that comes in makes one again.
    blocks: Vec<Rc<Block>>,
    /// What the person said that a failed last turn holds (`held_by_failed`).
    held: Range<usize>,
    cards: Rc<Cards>,
    draws: Rc<Draws>,
}

impl Made {
    /// The block at `at` to the rest of the window.
    fn key(&self, at: usize) -> KitBlock {
        let block = &self.blocks[at];
        let reply = || (self.blocks.get(at + 1)).map(|block| said_in(block));
        KitBlock {
            key: block.id().to_owned().into(),
            stop: stop_in(block, || reply().unwrap_or_default())
                .map(|stop| (stop.prompt.into(), stop.reply.into())),
            items: vec![block.id().to_owned().into()],
        }
    }
}

/// What a row of the conversation is drawn from.
struct Row {
    of: Rc<RowsOf<CoordinatorSnapshot, Vec<ThreadItem>>>,
    /// Its own block, and no other of the conversation's: a row keeps what it was measured from for as long as it is open.
    block: Rc<Block>,
    /// Whether it is the last turn or wait, and what the failed last one holds.
    last: bool,
    held: bool,
    times: Times,
}

impl PartialEq for Row {
    fn eq(&self, other: &Row) -> bool {
        self.of == other.of && self.times == other.times && self.says_the_same(other)
    }
}

impl SaysItself for Row {
    fn says_the_same(&self, other: &Row) -> bool {
        (Rc::ptr_eq(&self.block, &other.block) || self.block == other.block)
            && (self.last, self.held) == (other.last, other.held)
    }
}

/// The person said something to the coordinator.
pub struct Said;

impl gpui_kit::EventEmitter<Said> for TalkScreen {}

/// The conversation takes the room, as something in it is shown to the person.
pub struct ShowsTalk;

impl gpui_kit::EventEmitter<ShowsTalk> for TalkScreen {}

impl gpui_kit::EventEmitter<ChangesTeam> for TalkScreen {}

/// The coordinator's conversation: its thread over its composer.
pub struct TalkScreen {
    /// What is open beside the conversation: a page of the project's.
    beside: Option<AnyView>,
    /// The canvas shown there, by its id, where it is one.
    canvas: Option<String>,
    /// What the conversation's parts are given, while nothing it is made of moves.
    shell: KeptShell<(CodeSaid, String, Option<String>, Links)>,
    /// What is open beside it, and how wide, over the board where that shows.
    benches: Benches,
    board_place: OverBoard,
    arrivals: Arrivals,
    draft_versions: DraftVersions,
    /// The open aside's pill, for one that leaves for the board to fly from.
    flights: Flights,
    project_id: String,
    live: Entity<Live>,
    goes: Goes,
    holds: Holds,
    model: Rc<TalkModel>,
    composer: Entity<TalkComposer>,
    /// Which conversation the pane shows: the coordinator's, or an aside's in its place.
    asides: AsidesModel,
    /// What a new project's tasks will need later, while its conversation hasn't begun.
    first_card: Rc<FirstCard>,
    /// What was picked to bring in from other tools and never reached the runtime.
    unsent: Rc<UnsentBringIn>,
    /// The conversation from before a cleared view shows.
    earlier_open: bool,
    board: Entity<BoardScreen>,
    /// The board's chats on Scratch and every task on it, as the person's moves leave them; none before it is read.
    boarded: Option<Boarded>,
    /// The aside open in the coordinator's place, by its thread.
    aside: Option<(String, Entity<TaskScreen>)>,
    /// The first words of a new aside, as its thread shows them until it has them.
    first: Blocks,
    /// Every model there is, behind its plans' pickers.
    browsing: Browsing,
    /// The search over every conversation, and what it reads of what was said in them.
    searching: bool,
    passages: Option<Watch<SearchDocuments>>,
    scope: crate::model::Scope,
    thread: Option<Arc<Thread>>,
    shown: bool,
    blocks: Blocks,
    /// The words selected in the coordinator's conversation.
    selection: Entity<Selection>,
    made: Option<Rc<Made>>,
    made_of: Option<MadeOf<CoordinatorSnapshot, Vec<ThreadItem>>>,
    /// What of them streams.
    streams_in: Option<Writing<TurnAtWork>>,
    heard: u64,
    /// What streams on it, which it draws alone.
    streams: Entity<Streams>,
    /// Its composer's dictation: read there, each letter written would draw the thread too.
    voice: Option<Voice>,
    parts: PartReads,
    automations: Rc<AutomationCards>,
    opened: ThreadHost,
    answers: BTreeMap<String, Answering>,
    /// The drafts whose plan the person asked for.
    asked: Rc<RefCell<PlansAsked>>,
    saved: Saved,
    preferences: Rc<PreferenceStore>,
    /// The block a search found, by its id, and the focus it takes; and whether it has yet to take it.
    found: Option<(String, FocusHandle)>,
    focuses_found: bool,
    /// What stands above the person's last message, which is what moves one.
    stands: StandsOn<Block>,
    /// The tasks' cards, one of which may fold under it.
    folding: Folding,
    /// Shown again from More: its messages come in as it is next drawn.
    appears: bool,
    /// Hears an item a search wants shown.
    _wanted: HearsWanted,
    earlier: Earlier,
    ticks: Ticks,
    _observing: [Subscription; 3],
    _telling: Task<()>,
    _ticking: Task<()>,
    /// It is told that only the time moved.
    ticked: bool,
}

/// What the asides are read from of the board.
struct Boarded {
    board: Rc<althar_contract::BoardSnapshot>,
    scratch: Vec<BoardedTask>,
    tasks: Vec<BoardedTask>,
}

impl TalkScreen {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        thread_id: &str,
        conversation: crate::shared::conversation::Conversation<CoordinatorSnapshot>,
        live: Entity<Live>,
        goes: Goes,
        saved: Saved,
        preferences: &Rc<PreferenceStore>,
        board: Entity<BoardScreen>,
        cx: &mut Context<TalkScreen>,
    ) -> TalkScreen {
        let project_id = &board.read(cx).project_id().to_owned();
        let workspace = live.read(cx).workspace().clone();
        let kept = saved.clone();
        let (scope, telling) = scope(&workspace, cx);
        let (scope, streams) = Streams::of(scope, cx);
        let (clock, ticking) = clocked(&scope, cx, |this: &mut TalkScreen| this.ticked = true);
        let ticks = Ticks::new(&clock);
        let asides = AsidesModel::new(
            workspace.clone(),
            project_id,
            ways(project_id, &workspace.id, &goes, cx),
            &scope,
        );
        let composer = {
            let (at, project, thread) = (
                workspace.clone(),
                project_id.to_owned(),
                thread_id.to_owned(),
            );
            let me = cx.entity().downgrade();
            let (scope, going, asides) = (scope.clone(), goes.clone(), asides.clone());
            cx.new(|cx| {
                let (own, telling) = self::scope(&workspace, cx);
                // What is written is drawn here alone.
                let written = own.clone().apart();
                let composing = Composing::of(&saved, &own);
                let model = Rc::new(TalkModel::new(
                    at,
                    &project,
                    &thread,
                    conversation,
                    &composing,
                    &scope,
                ));
                model.composer().picks_heard_by(&written);
                let repositories =
                    RepositoriesModel::new(workspace.clone(), host(cx), &project, &own);
                TalkComposer {
                    _hears: composing.hear(model.draft(), &written),
                    helping: HelpMeFix::new(model.draft(), &composing.drafts, &written),
                    voice: voice_of(&saved, model.draft(), &own, cx),
                    goes: going,
                    model,
                    saved: saved.clone(),
                    asking: None,
                    asides,
                    docked: false,
                    pinned: PinnedMerges::new(&own),
                    repositories,
                    compacting: Rc::new(Compacting::new(&own)),
                    browsing: Browsing::new(&workspace, &saved, &own),
                    shows: {
                        let me = me.clone();
                        Rc::new(move |open, cx| {
                            let _ = me.update(cx, |this, cx| this.open_canvas(open, cx));
                        })
                    },
                    opens: {
                        let me = me.clone();
                        Rc::new(move |url, cx| {
                            let act = ThreadAct::OpenUrl(url.to_owned());
                            let _ = me.update(cx, |this: &mut TalkScreen, cx| this.act(act, cx));
                        })
                    },
                    sent: Rc::new(move |cx: &mut App| {
                        let _ = me.update(cx, |this: &mut TalkScreen, cx| {
                            this.refresh(cx);
                            cx.emit(Said);
                            cx.notify();
                        });
                    }),
                    _telling: telling,
                }
            })
        };
        let (model, voice) = {
            let composer = composer.read(cx);
            (composer.model.clone(), composer.voice.clone())
        };
        let browsing = Browsing::new(&workspace, &kept, &scope);
        let blocks = Blocks::new();
        let me = cx.entity().downgrade();
        blocks
            .list()
            .set_scroll_handler(move |_: &ListScrollEvent, _, cx| {
                // The list is borrowed while it says so: where it is now is read once it lets go.
                let me = me.clone();
                cx.defer(move |cx| {
                    let _ = me.update(cx, |this: &mut TalkScreen, cx| {
                        this.scrolled(this.blocks.near_start(), cx)
                    });
                });
            });
        let observing = [
            cx.observe(&live, |this: &mut TalkScreen, _, cx| this.refresh(cx)),
            cx.observe_self(|this: &mut TalkScreen, cx| {
                if !std::mem::take(&mut this.ticked) {
                    this.heard += 1;
                }
                if this.shown {
                    this.composer.update(cx, |_, cx| cx.notify());
                    if let Some((_, aside)) = &this.aside {
                        aside.update(cx, |_, cx| cx.notify());
                    }
                }
            }),
            cx.observe(&board, |this: &mut TalkScreen, board, cx| {
                // It ticks for itself.
                if board.read(cx).ticked() {
                    return;
                }
                this.see_board(cx);
                cx.notify();
            }),
        ];
        let parts = PartReads::new(workspace.clone(), &scope);
        let code = CodeBeside::new(
            workspace.clone(),
            editors_elsewhere(&workspace.id, cx),
            thread_id,
            Rc::new(EditorKept(PreferencesModel::new(preferences, &scope))),
            &scope,
            cx,
        );
        let opened = ThreadHost::new(workspace.clone(), thread_id, code, parts.clone(), &scope);
        let (mut benches, board_place) = (Benches::new(&kept, &scope), OverBoard::default());
        benches.over(board_place.clone());
        let draft_versions = DraftVersions::new(
            workspace.clone(),
            &model.composing().comments,
            model.draft(),
            &scope,
        );
        let mut screen = TalkScreen {
            draft_versions,
            beside: None,
            canvas: None,
            shell: KeptShell::default(),
            benches,
            board_place,
            arrivals: Arrivals::default(),
            flights: Flights::default(),
            project_id: project_id.to_owned(),
            preferences: preferences.clone(),
            holds: Holds::new(workspace.clone()),
            parts,
            automations: Rc::new(AutomationCards::new(workspace.clone(), project_id, &scope)),
            opened,
            live,
            goes,
            model,
            composer,
            voice,
            asides,
            first_card: FirstCard::new(
                workspace.clone(),
                host(cx),
                kept.clone(),
                project_id,
                &scope,
            ),
            earlier_open: false,
            unsent: Rc::new(UnsentBringIn::new(
                workspace.clone(),
                UnsentBringIns::new(kept.clone()),
                project_id,
                &scope,
            )),
            board,
            boarded: None,
            aside: None,
            first: Blocks::new(),
            searching: false,
            browsing,
            passages: None,
            scope: scope.clone(),
            thread: None,
            shown: false,
            blocks,
            selection: cx.new(|_| Selection::new()),
            made: None,
            made_of: None,
            streams_in: None,
            heard: 0,
            streams,
            answers: BTreeMap::new(),
            asked: Rc::default(),
            saved: kept,
            found: None,
            focuses_found: false,
            appears: false,
            stands: StandsOn::default(),
            folding: Folding::default(),
            _wanted: {
                let told = scope.clone();
                on_wanted(move || told.changed())
            },
            earlier: Earlier::default(),
            ticks,
            _observing: observing,
            _telling: telling,
            _ticking: ticking,
            ticked: false,
        };
        screen.see_board(cx);
        screen.refresh(cx);
        screen
    }

    pub fn model(&self) -> &Rc<TalkModel> {
        &self.model
    }

    /// Whether a panel of its own lies over the board, which the project draws for it as it draws itself.
    pub fn leaves_a_bench(&self) -> bool {
        self.board_place.left()
    }

    /// Its composer, which shows under the board where the conversation is hidden.
    pub fn composer(&self) -> &Entity<TalkComposer> {
        &self.composer
    }

    pub fn asides(&self) -> &AsidesModel {
        &self.asides
    }

    /// Whether the aside on `thread` shows here: what it asks is in view, and the window need not go to it.
    pub fn shows_aside(&self, thread: &str, cx: &App) -> bool {
        !self.composer.read(cx).docked && self.asides.open().is_on(thread)
    }

    /// Its composer is under the board, the conversation hidden: it tells the coordinator, whatever aside was open.
    pub fn set_docked(&self, docked: bool, cx: &mut App) {
        self.composer.update(cx, |composer, cx| {
            if composer.docked != docked {
                composer.docked = docked;
                cx.notify();
            }
        });
    }

    /// ⌘J: the search over every conversation opens, or shuts.
    pub fn toggle_search(&mut self, cx: &mut Context<TalkScreen>) {
        self.searching = !self.searching;
        if !self.searching {
            self.passages = None;
        }
        cx.notify();
    }

    /// What the asides are read from, as the board has it now.
    fn see_board(&mut self, cx: &App) {
        let board = self.board.read(cx).model();
        let Some(snapshot) = board.board() else {
            return;
        };
        let (merging, queuing) = (board.actions().merging(), board.actions().queuing());
        let scratch = lanes_of(&snapshot, &merging, &queuing).scratch;
        let tasks = match &self.boarded {
            Some(was) if Rc::ptr_eq(&was.board, &snapshot) => return self.see_scratch(scratch),
            _ => (snapshot.tasks.iter().cloned())
                .map(BoardedTask::from)
                .collect(),
        };
        self.boarded = Some(Boarded {
            board: snapshot,
            scratch,
            tasks,
        });
        self.see();
    }

    fn see_scratch(&mut self, scratch: Vec<BoardedTask>) {
        if let Some(boarded) = &mut self.boarded {
            boarded.scratch = scratch;
        }
        self.see();
    }

    fn see(&self) {
        let lead = (self.model.head())
            .and_then(|head| self.model.chosen(&head))
            .map(lead_of);
        let Some(boarded) = &self.boarded else {
            return self.asides.see(Seen {
                lead,
                ..Seen::default()
            });
        };
        self.asides.see(Seen {
            lead,
            board: Some(boarded.board.clone()),
            scratch: boarded.scratch.clone(),
            tasks: boarded.tasks.clone(),
        });
    }

    /// Reads what was said that matches what is typed in the search; nothing typed, nothing of it.
    fn search(&mut self, words: &str, cx: &mut Context<TalkScreen>) {
        let words = words.trim();
        self.passages = (!words.is_empty()).then(|| {
            let told = self.scope.clone();
            let wanted = FinderQuery {
                text: words.to_owned(),
                kinds: Some(vec![FinderQueryKind::Said]),
                project_id: Some(self.project_id.clone()),
                ..FinderQuery::default()
            };
            let workspace = self.model.workspace();
            (workspace.reads()).watch(&keys::search_documents(&wanted), true, move || {
                told.changed()
            })
        });
        cx.notify();
    }

    /// The pill floating over the conversation: who it is with, first the coordinator, then its asides.
    fn pill(
        &self,
        open: &AsideOpen,
        now: Timestamp,
        cx: &mut Context<TalkScreen>,
    ) -> Option<AsidePill> {
        let boarded = self.boarded.as_ref()?;
        let scratch = with_open_aside(&boarded.scratch, open, &boarded.tasks);
        let (first, title) = (self.asides.first(), self.asides.title());
        let asides = asides_of(
            &scratch,
            now.as_millisecond(),
            &Keep {
                open: open.task_id(),
                first: first.as_deref(),
                title: title.as_deref(),
            },
        );
        let passages = (self.passages.as_ref().and_then(Watch::data))
            .map(|said| passages_of(&said.documents, Some(&self.project_id)));
        let words_of = |id: Option<&str>| -> Vec<SharedString> {
            let said = passages
                .as_ref()
                .and_then(|all| all.get(&id.map(str::to_owned)));
            (said.into_iter().flatten()).map(Into::into).collect()
        };
        let live = self.live.read(cx);
        let dated = |one: &Aside| -> KitAside {
            let task = scratch.iter().find(|task| task.task_id == one.id);
            let at = task.map(|task| {
                let last = task.latest.as_ref();
                ago(last.map_or(&task.created_at, |latest| &latest.at), now)
            });
            KitAside {
                id: one.id.clone().into(),
                title: one.title.clone().into(),
                by_agent: live.agent_rename(&one.id).map(Into::into),
                said: one.said.clone().map(Into::into),
                words: words_of(Some(&one.id)),
                ago: at.filter(|at| !at.is_empty()).map(Into::into),
                running: one.running,
            }
        };
        let drawn = |all: &[Aside]| all.iter().map(dated).collect::<Vec<_>>();
        let (recent, older) = (drawn(&asides.recent), drawn(&asides.older));
        let shows = (recent.iter().chain(&older))
            .find(|one| open.task_id() == Some(&*one.id))
            .cloned();
        self.flights.open(shows, |id| {
            // The person's own move takes them to the task, and one cleared just goes.
            !self.asides.moves().moving().contains(id)
                && (boarded.tasks.iter()).any(|task| {
                    task.task_id == id
                        && task.scratch != Some(true)
                        && task.phase != TaskPhase::Settled
                })
        });
        let me = cx.entity().downgrade();
        let (picks, news) = (self.asides.clone(), self.asides.clone());
        let (clears, clears_older) = (self.asides.clone(), self.asides.clone());
        let searches = me.clone();
        let mut pill = AsidePill::new(
            "conversations",
            |_, _| althar_mark("pill-mark"),
            recent,
            open.task_id().map(|id| id.to_owned().into()),
            move |id, _, _| picks.pick(id.as_deref()),
            move |_, _| news.begin(None),
        )
        .older(older)
        .placed(self.flights.pill())
        .on_clear(move |id, _, _| clears.clear(&[id.to_string()]))
        .on_clear_older(move |ids, _, _| {
            let ids: Vec<String> = ids.iter().map(ToString::to_string).collect();
            clears_older.clear(&ids)
        })
        .coordinator_words(words_of(None))
        .search_kbd("⌘J")
        .searching(self.searching)
        .on_searching_change(move |searching, _, cx| {
            let _ = me.update(cx, |this, cx| {
                this.searching = searching;
                if !searching {
                    this.passages = None;
                }
                cx.notify();
            });
        })
        .on_search(move |words, _, cx| {
            let _ = searches.update(cx, |this, cx| this.search(&words, cx));
        });
        pill = pill.absolute().top_0().left_0();
        Some(pill)
    }

    /// An aside open in the coordinator's place: its conversation and composer, as on its own screen, with its move to the
    /// board over the composer, and why a move on an aside failed over it.
    fn aside_conversation(
        &mut self,
        thread_id: &str,
        cx: &mut Context<TalkScreen>,
    ) -> Entity<TaskScreen> {
        if let Some((open, aside)) = &self.aside
            && open == thread_id
        {
            return aside.clone();
        }
        if let Some((_, was)) = self.aside.take() {
            was.update(cx, |was, cx| was.set_shown(false, cx));
        }
        let (live, goes, saved) = (self.live.clone(), self.goes.clone(), self.saved.clone());
        let (shown, asides) = (self.shown, self.asides.clone());
        let (preferences, over) = (self.preferences.clone(), self.board_place.clone());
        let aside = cx.new(|cx| {
            let mut aside =
                TaskScreen::aside(thread_id.to_owned(), live, goes, saved, &preferences, cx);
            aside.set_parts(
                AsideParts {
                    moves: Rc::new({
                        let asides = asides.clone();
                        move |head, items| moves_of(&asides, head, items)
                    }),
                    failed: Rc::new(move || move_failed(asides.moves())),
                },
                cx,
            );
            aside.over_board(over);
            aside.set_shown(shown, cx);
            aside
        });
        self.aside = Some((thread_id.to_owned(), aside.clone()));
        aside
    }

    /// A new aside, before its thread has the person's words: what they said, over the composer that starts it.
    fn new_aside(&self) -> TaskFace {
        let said: Rc<Vec<(String, String)>> = Rc::new(
            (self.asides.items().iter())
                .filter_map(|item| match item {
                    ThreadItem::UserMessageItem(said) => {
                        Some((said.id.clone(), said.content.text.clone()))
                    }
                    _ => None,
                })
                .collect(),
        );
        self.first.set(
            (said.iter().map(|(id, _)| id.clone()))
                .chain(["end".to_owned()])
                .map(|key| KitBlock {
                    key: key.into(),
                    ..KitBlock::default()
                })
                .collect(),
        );
        let list = VirtualBlocks::new(&self.first, move |at, _, _| match said.get(at) {
            Some((id, words)) => vec![Held::any(
                You::new(SharedString::from(id.clone())).said(words.clone()),
            )],
            None => vec![Held::El(clear())],
        })
        .label(asides_text().new_placeholder);
        TaskFace::new("new-aside-face")
            .under(true)
            .clear_of(PILL)
            .blocks(&self.first, list)
            .composer(parts::view(&self.composer))
    }

    fn key(&self) -> CollectionKey {
        CollectionKey::items(self.model.thread_id().to_owned())
    }

    /// It shows, or no longer does: it holds its thread while it shows, and lets it go as it hides.
    /// The conversation is shown again beside or in place of the board.
    pub fn appear(&mut self, cx: &mut Context<TalkScreen>) {
        self.appears = true;
        cx.notify();
    }

    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<TalkScreen>) {
        if self.shown == shown {
            return;
        }
        self.shown = shown;
        if shown {
            self.arrivals.restart();
        }
        self.model.set_shown(shown);
        (self.composer.read(cx).repositories).set_shown(shown);
        self.first_card.set_shown(shown);
        self.ticks.shown(shown, false);
        if let Some((_, aside)) = &self.aside {
            aside.update(cx, |aside, cx| aside.set_shown(shown, cx));
        }
        self.holds
            .set(if shown { vec![self.key()] } else { Vec::new() });
        self.refresh(cx);
        cx.notify();
    }

    /// Its pane went, or another of the project's views took its place: it is back at its end when it shows again.
    pub fn put_away(&self) {
        self.blocks.to_bottom();
    }

    /// The window came back to the front.
    pub fn came_forward(&self) {
        self.first_card.came_forward();
    }

    /// Whether its conversation is read, so what is said goes after what it holds.
    pub fn read_whole(&self) -> bool {
        self.model.head().is_some() && self.thread.as_ref().is_some_and(|thread| thread.held.read)
    }

    /// Puts the person in its composer.
    pub fn focus_composer(&self, cx: &mut App) {
        self.composer.update(cx, |composer, cx| {
            let model = composer.model.clone();
            model.composing().drafts.focus_draft(model.draft(), None);
            cx.notify();
        });
    }

    fn refresh(&mut self, cx: &mut Context<TalkScreen>) {
        if !self.shown && self.thread.is_some() {
            return;
        }
        let workspace = self.live.read(cx).workspace().clone();
        let synced = workspace.synced();
        let thread = synced
            .store()
            .screens()
            .thread(self.model.thread_id())
            .read(&synced.snapshot());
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

    /// The thread's list, as a spec reads and sets where it is scrolled: an aside's, where one is in its place.
    #[cfg(feature = "test-hooks")]
    pub fn list(&self, cx: &App) -> gpui_kit::ListState {
        match &self.aside {
            Some((_, aside)) => aside.read(cx).list().clone(),
            None => self.blocks.list().clone(),
        }
    }

    /// The person scrolled: within a view of the top, the next earlier page is read, where there is one.
    fn scrolled(&mut self, at_top: bool, cx: &mut Context<TalkScreen>) {
        let ready = self.thread.is_some() && self.model.head().is_some();
        if self.earlier.scrolled(at_top, !self.model.earlier()) && ready {
            self.read_earlier(cx).detach();
        }
    }

    fn read_earlier(&mut self, cx: &mut Context<TalkScreen>) -> Task<()> {
        let workspace = self.live.read(cx).workspace().clone();
        self.earlier.begin();
        cx.notify();
        let older = older_page(&workspace, &self.key());
        cx.spawn(async move |this: WeakEntity<TalkScreen>, cx| {
            let failed = older.await;
            let _ = this.update(cx, |this, cx| {
                this.earlier.end(failed);
                this.refresh(cx);
                cx.notify();
            });
        })
    }

    /// Takes the person to an item of the conversation, one a search found: earlier pages are read until one has it.
    fn show_item(&self, item: String, cx: &mut Context<TalkScreen>) {
        cx.emit(ShowsTalk);
        cx.spawn(async move |this, cx| {
            for _ in 0..PAGES {
                // Its blocks are made as it is drawn.
                cx.background_executor().timer(FRAME).await;
                let Ok(Some(reading)) = this.update(cx, |this, cx| {
                    let done = this.reveal(&item, cx) || !this.model.earlier();
                    cx.notify();
                    (!done && this.earlier.failed().is_none()).then(|| this.read_earlier(cx))
                }) else {
                    return;
                };
                reading.await;
            }
        })
        .detach();
    }

    /// The conversation's items, in the order they read.
    fn said(&self) -> Vec<String> {
        let blocks = self.made.iter().flat_map(|made| made.blocks.iter());
        blocks
            .flat_map(|block| match &**block {
                Block::Turn(turn) => (turn.parts.iter().map(|part| part.id().to_owned())).collect(),
                block => vec![block.id().to_owned()],
            })
            .collect()
    }

    /// Opens the code the conversation names next, or last, beside it, and brings where it is named into view: an aside's,
    /// where one is in its place.
    pub fn step(&mut self, forward: bool, cx: &mut Context<TalkScreen>) {
        if let Some((_, aside)) = &self.aside {
            aside.update(cx, |aside, cx| aside.step(forward, cx));
        } else if let Some((item, name)) = self.opened.code().step(&self.said(), forward) {
            // Only brought into view: the keys stay where they are.
            if let Some(block) = self.block_with(&item) {
                self.blocks.bring_name_to_middle(&block, name);
            }
            cx.notify();
        }
    }

    /// The block that holds an item, by its id.
    fn block_with(&self, item: &str) -> Option<String> {
        let blocks = &self.made.as_ref()?.blocks;
        let block = blocks.iter().find(|block| holds_item(block, item))?;
        Some(block.id().to_owned())
    }

    /// Scrolls to an item's block, where the conversation holds it.
    fn reveal(&mut self, item: &str, cx: &mut Context<TalkScreen>) -> bool {
        let Some(id) = self.block_with(item) else {
            return false;
        };
        self.found = Some((id.clone(), cx.focus_handle()));
        self.focuses_found = true;
        // Made anew, as what it draws the block with changed.
        self.made_of = None;
        self.blocks.bring_to_middle(&id);
        true
    }

    fn go(&self, at: At, cx: &mut App) {
        let workspace = self.model.workspace().id.clone();
        self.goes.go(Place::on(workspace, at), cx);
    }

    /// Closes what is open beside the conversation: whether anything was.
    pub fn close_opened(&mut self, cx: &mut Context<TalkScreen>) -> bool {
        if self.opened.close() {
            return true;
        }
        let was = self.canvas.is_some();
        if was {
            self.set_beside(None, cx);
        }
        was
    }

    pub fn beside(&self) -> Option<&AnyView> {
        self.beside.as_ref()
    }

    /// Shows `view` beside the conversation, or nothing.
    pub fn set_beside(&mut self, view: Option<AnyView>, cx: &mut Context<TalkScreen>) {
        if view.is_some() {
            self.opened.close_all();
        }
        self.beside = view;
        self.canvas = None;
        cx.notify();
    }

    /// The asides on their way to the board, which the project draws.
    pub fn flights(&self) -> &Flights {
        &self.flights
    }

    /// The place over the project's board, for whichever of its conversations shows.
    pub fn board_place(&self) -> &OverBoard {
        &self.board_place
    }

    /// Opens a canvas beside the conversation, or over the board: comments on it wait in the coordinator's draft.
    fn open_canvas(&mut self, open: OpenCanvas, cx: &mut Context<TalkScreen>) {
        self.opened.close_all();
        let id = open.canvas_id.clone();
        let me = cx.weak_entity();
        let close = move |_: &mut Window, cx: &mut App| {
            let _ = me.update(cx, |this, cx| this.set_beside(None, cx));
        };
        let conversing = Conversing {
            live: self.live.clone(),
            goes: self.goes.clone(),
            workspace: self.model.workspace().id.clone(),
            project_id: self.project_id.clone(),
            comments: self.model.composing().comments.clone(),
            draft: self.model.draft().to_owned(),
        };
        let screen = conversing.beside(open, close, cx);
        self.set_beside(Some(screen.into()), cx);
        self.canvas = Some(id);
    }

    /// Opens an address of the conversation's: a run's beside it, a link where the person has links open. The run to
    /// start again, where the link is to one of the project's that has stopped.
    fn opens_address(&self, url: &str, run: Option<RunOpen>, cx: &mut App) {
        let model = self.model.clone();
        let again = Box::new(move |run: PageRun, _: &mut App| {
            model.run_again(&RanAt {
                task_id: run.opened.task_id.clone(),
                runnable_id: run.opened.runnable_id.clone(),
                ..RanAt::default()
            });
        });
        self.with_runs(|runs| opens(Some(&self.project_id), url, run, runs, again, cx));
    }

    /// What the conversation has of runs, for the page beside it; none before it is read.
    pub fn with_runs<R>(&self, of: impl FnOnce(Option<&ConversationRuns<'_>>) -> R) -> R {
        let Some(head) = self.model.head() else {
            return of(None);
        };
        of(Some(&ConversationRuns {
            launches: &head.launches,
            project_id: Some(&self.project_id),
            cards: &run_cards_of(&self.model.items()),
            again: true,
        }))
    }

    /// Does what is pressed in the thread.
    fn act(&mut self, act: ThreadAct, cx: &mut Context<TalkScreen>) {
        let model = self.model.clone();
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
            ThreadAct::Rules => self.go(
                At::Project {
                    project_id: self.project_id.clone(),
                    search: ProjectSearch {
                        room: Some("settings".into()),
                        section: Some("rules".into()),
                        automation: None,
                    },
                },
                cx,
            ),
            ThreadAct::OpenTask(thread) => self.goes.go(
                Place::thread(thread).in_workspace(model.workspace().id.clone()),
                cx,
            ),
            ThreadAct::PassOn(words) => {
                let sending = model.say(&words, false, &Default::default());
                cx.spawn(async move |_, _| {
                    sending.await;
                })
                .detach();
            }
            ThreadAct::Answer {
                attention_id,
                answers,
                picked,
            } => {
                // Said at once, and so it stays once the runtime says so.
                let mine = self.answers.entry(attention_id.clone()).or_default();
                *mine = Answering::on_its_way(picked);
                let answering = model.conversation().answer_question(&attention_id, answers);
                cx.spawn(async move |this, cx| {
                    let failed = answering.await;
                    let _ = this.update(cx, |this, cx| {
                        this.answers.entry(attention_id).or_default().came(failed);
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
            ThreadAct::RunAgain(ran) => model.run_again(&ran),
            ThreadAct::OpenUrl(url) => self.opens_address(&url, None, cx),
            ThreadAct::OpenRun(url, run) => self.opens_address(&url, Some(run), cx),
            // A review's findings and comments on lines are a task's.
            ThreadAct::OpenFindings { .. } | ThreadAct::OpenComment { .. } => {}
            ThreadAct::OpenArtifact {
                project_id,
                artifact,
            } => {
                let workspace = model.workspace().id.clone();
                opens_artifact(&self.goes, &workspace, project_id, &artifact, cx);
            }
            // A task's own: none of these is in the coordinator's thread.
            ThreadAct::TrustBot { .. }
            | ThreadAct::UndoFrom(_)
            | ThreadAct::Push { .. }
            | ThreadAct::JoinChange(_)
            | ThreadAct::DropChange(_)
            | ThreadAct::OpenFile(_) => {}
        }
        cx.notify();
    }

    /// How the automations' cards of the thread are drawn.
    fn automation(
        &self,
        head: &CoordinatorSnapshot,
        cx: &mut Context<TalkScreen>,
    ) -> DrawAutomation {
        let me = cx.entity().downgrade();
        let with = CardsWith {
            project: head.project.name.clone(),
            known: self
                .model
                .models()
                .map(|known| known.to_vec())
                .unwrap_or_default(),
            agents: (self.model.agents().unwrap_or_default().into_iter())
                .filter(can_pick)
                .collect(),
            saved: self.saved.clone(),
            browsing: self.browsing.clone(),
            on_open: Rc::new(move |automation, _, cx| {
                let _ = me.update(cx, |this, cx| this.open_automation(automation, cx));
            }),
        };
        let cards = self.automations.clone();
        Rc::new(move |id, card| automation(id, &cards.card(id, card), &with))
    }

    /// Opens an automation's own page, in the project's Automations.
    fn open_automation(&mut self, automation: &str, cx: &mut Context<TalkScreen>) {
        let place = Place {
            workspace: self.model.workspace().id.clone(),
            at: At::Project {
                project_id: self.project_id.clone(),
                search: ProjectSearch {
                    room: Some("automations".into()),
                    section: None,
                    automation: Some(automation.to_owned()),
                },
            },
        };
        self.goes.go(place, cx);
    }

    /// What the cards of the coordinator's tasks are drawn from.
    fn cards(&self, placed: &Rc<Placed>, cx: &mut Context<TalkScreen>) -> Rc<Cards> {
        let me = cx.entity().downgrade();
        Rc::new(Cards {
            drafting: self.model.drafting().clone(),
            placed: placed.clone(),
            project: self
                .model
                .head()
                .map(|head| head.project.name.clone())
                .unwrap_or_default(),
            names: self.model.names(),
            agents: Rc::new(self.model.agents().unwrap_or_default()),
            models: self.model.models(),
            saved: self.saved.clone(),
            browsing: self.browsing.clone(),
            plans: self.model.plans().clone(),
            // Every waiting card has the same holders, so only the newest says them.
            holders_on: crate::shared::cards::holders::newest_waiting(&self.model.items()),
            asked: {
                let session = self.model.head().and_then(|head| {
                    head.session.as_ref().map(|session| AskSession {
                        turn_running: session.turn_running,
                        turn_ended_at: session.turn_ended_at.clone(),
                    })
                });
                let (asked, items) = (self.asked.clone(), self.model.items());
                asked.borrow_mut().see(&items, session.as_ref());
                Rc::new(move |task| asked.borrow().asked(&items, session.as_ref(), task))
            },
            now: althar_words::clock::now(),
            on: Rc::new(move |act, _, cx| {
                let _ = me.update(cx, |this, cx| this.on_card(act, cx));
            }),
        })
    }

    fn on_card(&mut self, act: CardAct, cx: &mut Context<TalkScreen>) {
        match act {
            CardAct::ChangeTeam(task_id) => cx.emit(ChangesTeam { task_id }),
            CardAct::Open(thread) => self.goes.go(
                Place::thread(thread).in_workspace(self.model.workspace().id.clone()),
                cx,
            ),
            // An aside opens where its pill does, over the coordinator's conversation, waiting on the person or not; one that
            // left Scratch, or was cleared, opens as a task.
            CardAct::OpenAside { task, thread } => {
                let here = (self.boarded.as_ref()).is_some_and(|boarded| {
                    (boarded.tasks.iter()).any(|one| one.task_id == task && opens_in_place(one))
                });
                if here {
                    self.asides.pick(Some(&task));
                } else {
                    self.on_card(CardAct::Open(thread), cx);
                }
            }
            CardAct::OpenUrl(url) => self.act(ThreadAct::OpenUrl(url), cx),
            // The coordinator is asked for it in the person's words, which show in the thread at once.
            CardAct::PlanDraft { task, title, slug } => {
                let now = althar_words::clock::now().as_millisecond() as f64;
                self.asked
                    .borrow_mut()
                    .ask(&self.model.items(), &task, &title, &slug, now);
                let sending = self
                    .model
                    .say(&plan_it(&title, &slug), false, &Default::default());
                let asked = self.asked.clone();
                cx.spawn(async move |this, cx| {
                    if !sending.await {
                        asked.borrow_mut().unask(&task);
                        let _ = this.update(cx, |_, cx| cx.notify());
                    }
                })
                .detach();
            }
        }
        cx.notify();
    }

    /// The time the conversation says things relative to, as often as it is said again.
    fn tick(&self, head: &CoordinatorSnapshot, now: Timestamp) -> i64 {
        now.as_millisecond()
            / match self.model.moves(head) {
                true => SECOND,
                false => MINUTE,
            }
    }

    /// Its blocks as of now: the ones it has, where nothing they are made of moved.
    fn made(
        &mut self,
        head: &Rc<CoordinatorSnapshot>,
        placed: &Rc<Placed>,
        now: Timestamp,
        cx: &mut Context<TalkScreen>,
    ) -> Rc<Made> {
        let items = &placed.items;
        let made_of = MadeOf {
            head: Rc::downgrade(head),
            items: Rc::downgrade(items),
            heard: (self.heard, self.streams.read(cx).moves()),
            pending: self.model.conversation().pending(),
            tick: self.tick(head, now),
        };
        if let Some(made) = &self.made
            && self.made_of.as_ref() == Some(&made_of)
        {
            return made.clone();
        }
        if let Some(made) = self.heard_more(&made_of, items, now) {
            self.made_of = Some(made_of);
            return made;
        }
        let me = cx.entity().downgrade();
        let busy = head
            .session
            .as_ref()
            .is_some_and(|session| session.turn_running);
        let (blocks, streams) = self.model.blocks(head, items, now);
        self.streams_in = Some(streams);
        let cards = self.cards(placed, cx);
        let made = Rc::new(Made {
            draws: Rc::new(Draws {
                own_app: None,
                newest_artifacts: newest_in_blocks(&blocks),
                thread_id: self.model.thread_id().to_owned(),
                task_id: None,
                project: head.project.name.clone(),
                worktree: None,
                session: head.session.clone(),
                names: self.model.names(),
                signed: Some(words().app.conversation.signed.coordinator.into()),
                card: Some({
                    let cards = cards.clone();
                    Rc::new(move |id, task, _, _| Some(card(id, task, &cards)))
                }),
                small: None,
                automation: Some(self.automation(head, cx)),
                cards: self.model.cards().clone(),
                retryable: head.retryable == Some(true),
                ways_out: !busy,
                undoable: HashSet::new(),
                answers: self.answers.clone(),
                trusting: BTreeMap::new(),
                asking: None,
                editor: false,
                agents_off: self.model.agents_off(),
                reads: self.parts.clone(),
                previews: self.model.composing().previews.clone(),
                pushing: HashSet::new(),
                opens_comments: false,
                found: self.found.clone(),
                here: None,
                now,
                versions: Rc::new(|_| String::new()),
                on: Rc::new(move |act, _, cx| {
                    let _ = me.update(cx, |this, cx| this.act(act, cx));
                }),
            }),
            cards,
            held: held_by_failed(&blocks),
            blocks: blocks.into_iter().map(Rc::new).collect(),
        });
        let mut keys = vec![KitBlock {
            key: "opening".into(),
            ..KitBlock::default()
        }];
        keys.extend((0..made.blocks.len()).map(|at| made.key(at)));
        keys.push(KitBlock {
            key: "closing".into(),
            ..KitBlock::default()
        });
        self.blocks.set(keys);
        // What is in view is laid out as it is now: its words streamed, its clock ticked.
        self.blocks.list().remeasure();
        self.made = Some(made.clone());
        self.made_of = Some(made_of);
        made
    }

    /// Its blocks where only what streams moved since they were made, and it changes nothing but the words of the turn
    /// running: that one is made again, and every other stays as it was. None where they are to be made again.
    fn heard_more(
        &mut self,
        made_of: &MadeOf<CoordinatorSnapshot, Vec<ThreadItem>>,
        items: &[ThreadItem],
        now: Timestamp,
    ) -> Option<Rc<Made>> {
        let made = self.made.clone()?;
        if !self.made_of.as_ref()?.but_streams(made_of) {
            return None;
        }
        let turn = match self.model.hears(self.streams_in.as_mut()?, items, now) {
            Heard::Nothing => return Some(made),
            Heard::More(turn) => turn,
            Heard::Else => return None,
        };
        let (at, blocks) = with_turn(&made.blocks, turn)?;
        let made = Rc::new(Made {
            blocks,
            held: made.held.clone(),
            cards: made.cards.clone(),
            draws: made.draws.clone(),
        });
        // Under what opens the thread. The message before it says how its answer begins.
        for at in at.saturating_sub(1)..=at {
            self.blocks.set_one(at + 1, made.key(at));
        }
        self.blocks.list().remeasure();
        self.made = Some(made.clone());
        Some(made)
    }
}

impl Render for TalkScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<TalkScreen>) -> impl IntoElement {
        if let Some(thread) = self.thread.clone() {
            self.model.read(&thread);
        }
        let Some(head) = self.model.head() else {
            return match self.model.conversation().error() {
                None => el(&STYLES, "reading").element(ThreadMeasure::new().child(
                    ThreadSkeleton::new("talk-reading", words().app.shared.pending.thread),
                )),
                Some(error) => el(&STYLES, "loading").element(read_failed(
                    "talk-failed",
                    error,
                    self.model.workspace().reads(),
                )),
            }
            .into_any_element();
        };
        // A message found by a search: the conversation opens on it.
        if self.shown
            && let Some(item) = take_for(self.model.thread_id())
        {
            self.asides.back();
            self.show_item(item, cx);
        }
        self.ticks.shown(self.shown, self.model.moves(&head));
        self.see();
        if self.shown {
            self.draft_versions.check();
        }
        // A canvas the coordinator publishes or opens beside its conversation opens as it arrives.
        if self.shown
            && self.thread.as_ref().is_some_and(|thread| thread.held.read)
            && let Some(canvas) = self.arrivals.heard(&self.model.items())
        {
            self.open_canvas(canvas, cx);
        }
        let open = self.asides.open();
        let now = althar_words::clock::now();
        let pill = self.pill(&open, now, cx);
        if self.flights.under_way() {
            window.request_animation_frame();
        }
        let every = self.browsing.over("plan-models");
        let under = |face: AnyElement| {
            // The conversations' tabs come first, read and by Tab, and are drawn over what they are of.
            let pane = div().relative().size_full().flex().flex_col();
            let pane = pane.children(pill.map(InFront::new)).child(face);
            pane.children(every).into_any_element()
        };
        match &open {
            AsideOpen::Aside { thread_id, .. } => {
                let aside = self.aside_conversation(thread_id, cx);
                return under(aside.into_any_element());
            }
            AsideOpen::New { .. } => {
                let face = self.new_aside();
                let face = el(&STYLES, "coordinatorFace").element(face);
                return under(face.into_any_element());
            }
            AsideOpen::Coordinator => {}
        }
        // With a stand-in for each draft that is a task, its card not read yet, where it will be.
        let placed = self.model.drafting().placed(&self.model.items());
        let made = self.made(&head, &placed, now, cx);
        if std::mem::take(&mut self.focuses_found)
            && let Some((_, focus)) = &self.found
        {
            focus.focus(window, cx);
        }
        let count = made.blocks.len();
        let moves = messages_of(made.blocks.iter().map(Rc::as_ref));
        let queued = self.model.queued(&head, &self.model.items());
        let folding = self.folding.of(&self.model.items());
        let stood = self
            .stands
            .of(&made.blocks, |block| matches!(block, Block::You(_)));
        let appears = std::mem::take(&mut self.appears);
        let earlier = (
            self.earlier.reading(),
            self.earlier.failed().map(str::to_owned),
        );
        // Where a cleared view begins: none while there is more of it to read before.
        let view = &head.view;
        let cleared = cleared_line_shown(view.cleared, self.model.earlier(), view.earlier_open)
            .then(|| (self.model.clone(), view.earlier_open));
        // With the conversation from before it open, the line brings itself to the top: the way back is there.
        let back = cleared.as_ref().is_some_and(|(_, open)| *open);
        if back && !std::mem::replace(&mut self.earlier_open, back) {
            self.blocks.to_top();
        }
        self.earlier_open = back;
        // A new project's first word: what its tasks will need later, while its conversation hasn't begun.
        let new = self.model.items().is_empty() && !self.model.earlier() && !view.cleared;
        let first = new.then(|| (self.first_card.clone(), head.project.name.clone()));
        // The thread's last turn or wait: a failed one has its ways out.
        let last = made
            .blocks
            .iter()
            .rposition(|block| matches!(**block, Block::Turn(_) | Block::Waiting(_)));
        let held = match head.retryable {
            Some(true) => made.held.clone(),
            _ => 0..0,
        };
        let (me, drawn) = (cx.entity().downgrade(), made.clone());
        let roomed = placed.shown.is_empty();
        let unsent = self.unsent.clone();
        let rows = RowsOf::new(
            &head,
            &placed.items,
            self.heard,
            self.model.conversation().pending(),
        );
        let tick = self.tick(&head, now);
        let (rows_made, rows_held) = (made.clone(), held.clone());
        let opens = (
            earlier.clone(),
            first.is_some(),
            (cleared.as_ref()).map(|(_, open)| *open),
        );
        let list = VirtualBlocks::new(&self.blocks, move |at, window, cx| {
            if at == 0 {
                let me = me.clone();
                let mut opening: Vec<Held> = first
                    .as_ref()
                    .and_then(|(card, project)| card.draw(project))
                    .map(Held::any)
                    .into_iter()
                    .collect();
                opening.extend(earlier_turns(&earlier, move |cx| {
                    let _ = me.update(cx, |this, cx| this.read_earlier(cx).detach());
                }));
                opening.extend(cleared.as_ref().map(cleared_line));
                return opening;
            }
            match drawn.blocks.get(at - 1) {
                Some(block) => drawn.draws.block(
                    block,
                    Some(at - 1) == last,
                    held.contains(&(at - 1)),
                    window,
                    cx,
                ),
                None => {
                    let mut closing: Vec<Held> = unsent_bring_in(&unsent).into_iter().collect();
                    closing
                        .extend((placed.shown.iter()).map(|draft| drafting(draft, &drawn.cards)));
                    closing.push(Held::El(clear()));
                    closing
                }
            }
        })
        // Its blocks; what opens the conversation and what closes it are drawn with it.
        .drawn_from(move |at| {
            if at == 0 {
                return Some(DrawnOf::new(opens.clone()).every_frame());
            }
            // What the person said moves between the thread and the queue, by the frame.
            let moves = |at: usize| {
                matches!(
                    rows_made.blocks.get(at).map(Rc::as_ref),
                    Some(Block::You(_))
                )
            };
            ((1..=count).contains(&at) && !moves(at - 1)).then(|| {
                DrawnOf::around(Row {
                    of: rows.clone(),
                    block: rows_made.blocks[at - 1].clone(),
                    last: Some(at - 1) == last,
                    held: rows_held.contains(&(at - 1)),
                    times: rows_made.draws.times(&rows_made.blocks[at - 1], tick),
                })
            })
        })
        .ending(move |at| {
            if at == 0 || at > count {
                Ending::default()
            } else {
                (made.blocks.get(at - 1))
                    .map(|block| ending_of(block))
                    .unwrap_or_default()
            }
        })
        .roomed(roomed)
        .label(words().app.projects.project_view.conversation);
        let face = TaskFace::new("coordinator-face")
            .under(true)
            .clear_of(PILL)
            .blocks(&self.blocks, list)
            .selecting({
                let (model, asides) = (self.model.clone(), self.asides.clone());
                quote_selected(&self.selection, self.voice.as_ref(), move |words| {
                    model.composer().quote(words)
                })
                .on_ask(move |words, _, _| asides.begin(Some(words.to_owned())))
            })
            .composer(parts::view(&self.composer));
        // Code or a file opened since takes a canvas's place, as a canvas opened takes theirs.
        if self.canvas.is_some() && self.opened.is_open() && !self.opened.code().is_on_top() {
            self.canvas = None;
            self.beside = None;
        }
        // Over a page of the project's, which shows again once that is closed.
        let opened = self.opened.clone();
        let beside = self.beside.clone().filter(|_| !opened.is_open());
        let page = beside.is_some() || opened.is_page();
        opened.code().set_steps(opened.code().is_open().then(|| {
            let steps = cx.entity().downgrade();
            Steps {
                items: self.said().into(),
                go: Rc::new(move |by, _, cx| {
                    let _ = steps.update(cx, |this, cx| this.step(by > 0, cx));
                }),
            }
        }));
        let me = cx.entity();
        let face = (self.benches).lay(face, page, window, cx, |width, _, _| match beside {
            Some(beside) => Some(opened.code().over(div().size_full().child(beside))),
            None => opened.is_open().then(|| {
                let draw =
                    move |this: &mut TalkScreen, window: &mut Window, cx: &mut Context<_>| {
                        let ran = ran_last(&this.model.items());
                        let now = althar_words::clock::now();
                        this.opened
                            .panel(width, now, &ran, &|_| String::new(), window, cx)
                            .unwrap_or_else(|| div().into_any_element())
                    };
                parts::part_of("beside", width.to_bits(), &me, draw).into_any_element()
            }),
        });
        let of = (
            self.opened.code().said(),
            self.model.thread_id().to_owned(),
            self.canvas.clone(),
            links(Some(&self.project_id), cx),
        );
        let mut kept = std::mem::take(&mut self.shell);
        let shell = kept.of(of, || {
            let mut shell = self.opened.shell_of_files();
            shell.opened_canvas = self.canvas.clone().map(Into::into);
            let links = cx.weak_entity();
            let opens_link = move |url: SharedString, cx: &mut App| {
                let act = ThreadAct::OpenUrl(url.to_string());
                let _ = links.update(cx, |this, cx| this.act(act, cx));
            };
            opens_links(&mut shell, Some(&self.project_id), opens_link, cx);
            let opens = cx.weak_entity();
            shell.open_canvas = Some(Rc::new(move |canvas: CanvasRef, _, cx| {
                let open = OpenCanvas {
                    canvas_id: canvas.canvas_id.to_string(),
                    version: canvas.version,
                    follow: false,
                };
                let _ = opens.update(cx, |this, cx| this.open_canvas(open, cx));
            }));
            shell
        });
        self.shell = kept;
        under(
            el(&STYLES, "coordinatorFace")
                .element(ThreadShellProvider::new(
                    shell,
                    moving(self.model.thread_id(), &queued, moves, face)
                        .revision(stood)
                        .under(folding)
                        .appear(appears),
                ))
                .children(
                    self.opened
                        .lightbox()
                        .map(|open| althar_kit::css::El::new().element(open)),
                )
                .into_any_element(),
        )
    }
}

/// Whether a block of the conversation's shows an item: its own, or a part of its turn.
fn holds_item(block: &Block, item: &str) -> bool {
    block.id() == item
        || matches!(block, Block::Turn(turn) if turn.parts.iter().any(|part| part.id() == item))
}

/// The coordinator's composer's pick, as who leads a new aside.
fn lead_of(choice: Choice) -> PlanStep {
    PlanStep {
        agent_id: choice.agent_id,
        effort: Some(choice.effort),
        key: PlanStepKey::Implement,
        model: choice.model,
        skipped: false,
        extra: Default::default(),
    }
}

/// Where a press on an aside takes the person: a task made of it, and back from it where it wasn't made after all, while
/// they are still on it.
fn ways(project_id: &str, workspace: &str, goes: &Goes, cx: &App) -> AsideWays {
    let place = {
        let workspace = workspace.to_owned();
        move |thread: &str| Place::thread(thread).in_workspace(workspace.clone())
    };
    let home = Place::project(project_id).in_workspace(workspace);
    let tells = |make: Rc<dyn Fn(&str) -> Going>| -> Rc<dyn Fn(&str)> {
        let (goes, later) = (goes.clone(), cx.to_async());
        Rc::new(move |thread: &str| {
            let (goes, going) = (goes.clone(), make(thread));
            later
                .spawn(async move |cx| cx.update(|cx| goes.tell(going, cx)))
                .detach();
        })
    };
    let there = place.clone();
    AsideWays {
        on_task: tells(Rc::new(move |thread| Going::To(place(thread)))),
        on_task_refused: tells(Rc::new(move |thread| Going::Back {
            from: there(thread),
            to: home.clone(),
        })),
    }
}

/// An open aside's move to the board, over its composer, once the board has it: when it was asked, or that it quotes the
/// coordinator.
fn moves_of(
    asides: &AsidesModel,
    head: &ThreadSnapshot,
    items: &[ThreadItem],
) -> Option<AnyElement> {
    let task = &head.task;
    if task.scratch != Some(true) || task.phase == Some(TaskPhase::Settled) || !asides.movable() {
        return None;
    }
    let (moves, id) = (asides.clone(), task.id.clone());
    let mut shown = KitMoves::new("aside-moves", move |_, _| moves.make_task(&id));
    let (request, started) = (task.request.as_deref(), task.started_at.as_deref());
    if let Some(note) = note_of(request, started, items, althar_words::clock::now()) {
        shown = shown.note(note);
    }
    Some(shown.into_any_element())
}

/// Why the person's last move on an aside failed, until they dismiss it.
pub fn move_failed(moves: &AsideMoves) -> Option<AnyElement> {
    let failed = moves.failed()?;
    let dismisses = moves.clone();
    let dismiss = LinkButton::new("aside-dismiss", asides_text().dismiss)
        .on_click(move |_, _, _| dismisses.dismiss());
    Some(
        el(&STYLES, "failure")
            .element(Problem::new("aside-failed", failed).action(dismiss))
            .into_any_element(),
    )
}

/// What a new aside quotes of the coordinator, over the composer, with a way to drop it.
fn quoted(asides: &AsidesModel, quote: &str) -> impl IntoElement + use<> {
    let drops = asides.clone();
    el(&ASIDES, "quote")
        .glyph(Icon::new(IconName::Quote).size(12.))
        .child(el(&ASIDES, "quoteText").text(glimpse_of(quote)))
        .element(
            IconButton::new("drop-quote", IconName::Close, asides_text().drop_quote)
                .size(IconButtonSize::Small)
                .on_click(move |_, _, _| drops.drop_quote()),
        )
}

/// Where the cleared view begins, at the top of the thread: the conversation from before it, and its Undo.
fn cleared_line((model, open): &(Rc<TalkModel>, bool)) -> Held {
    let (shows, backs, undoes) = (model.clone(), model.clone(), model.clone());
    Held::any(ClearedLine::new(
        "cleared-line",
        *open,
        move |_, _| shows.show_earlier(true),
        move |_, _| backs.show_earlier(false),
        move |_, _| undoes.undo_clear(),
    ))
}

/// A bringing in the runtime never got: what was picked, why it didn't go, and Try again.
fn unsent_bring_in(unsent: &Rc<UnsentBringIn>) -> Option<Held> {
    let kept = unsent.kept()?;
    let missed = kept.names.into_iter().map(|name| Missed {
        name,
        ..Missed::default()
    });
    let again = unsent.clone();
    let line = NotBroughtIn::new("unsent-bring-in", unsent.title())
        .missed(missed.collect())
        .on_try_again(move |_, _| again.try_again())
        .tried(unsent.trying().then_some(Tried::Trying))
        .error(unsent.error());
    Some(Held::El(el(&STYLES, "unsent").element(line)))
}

/// What opens over the window from the composer: no row of its grid, which would part it from the row above.
fn over(opened: impl IntoElement) -> impl IntoElement {
    div().absolute().child(opened)
}

/// What opens a run's address.
type OnAddress = Rc<dyn Fn(&str, &mut App)>;
type OnCanvas = Rc<dyn Fn(OpenCanvas, &mut App)>;

/// What is done with a message or an attachment of the composer's, by its id.
type OnMessage = Rc<dyn Fn(&TalkModel, &str)>;

/// The coordinator's composer, an entity of its own: what is typed draws it alone.
pub struct TalkComposer {
    model: Rc<TalkModel>,
    saved: Saved,
    voice: Option<Voice>,
    /// The help asked for with a run that failed, until it is taken.
    helping: HelpMeFix,
    goes: Goes,
    /// What the question about clearing the chat is open on.
    asking: Option<ClearKind>,
    asides: AsidesModel,
    /// It is under the board, the conversation hidden.
    docked: bool,
    /// What is open on the composer's edge, one at a time: the runs' chip, or a merging pill, pinned there while the thread
    /// scrolls on.
    pinned: PinnedMerges,
    /// The project's repositories, for the offer a fork's makes over the composer.
    repositories: RepositoriesModel,
    /// Its agent's context, being compacted from the ring.
    compacting: Rc<Compacting>,
    browsing: Browsing,
    /// Opens a run's address beside the conversation.
    opens: OnAddress,
    /// Shows a canvas beside the conversation.
    shows: OnCanvas,
    sent: Rc<dyn Fn(&mut App)>,
    _telling: Task<()>,
    _hears: Hears,
}

impl TalkComposer {
    /// What a comment's chip opens: the canvas it is on, on its version, or the page, where it was pointed at.
    fn reopens(&self) -> Reopens {
        let head = self.model.head();
        let page = reopens(head.map(|head| head.project.id.clone()).unwrap_or_default());
        let shows = self.shows.clone();
        Rc::new(move |comment, window, cx| {
            let CommentOn::Canvas(spot) = &comment.on else {
                return page(comment, window, cx);
            };
            let open = OpenCanvas {
                canvas_id: spot.canvas_id.clone(),
                version: Some(spot.version as u32),
                follow: false,
            };
            shows(open, cx);
        })
    }

    /// Puts a prompt about a failed run in it, unsent, with the end of what it printed.
    pub fn help(&self, run: &Fix, output: Option<String>) {
        let busy = (self.model.head())
            .and_then(|head| Some(head.session.as_ref()?.turn_running))
            .unwrap_or_default();
        self.helping.help(run, output.ok_or(()).map(Some), busy);
    }

    /// Who it tells: the conversation open, or, under the board with the conversation hidden, the coordinator always.
    fn talking_to(&self) -> AsideOpen {
        match self.docked {
            true => COORDINATOR,
            false => self.asides.open(),
        }
    }

    /// The person's first words in a new aside, sent to it with the images, files and comments waiting beside them, and it
    /// opens. All of it comes back where it couldn't go, the line over the composer saying why. False where an image or
    /// file can't go yet, when the composer says why and keeps it all.
    fn start_aside(&self, body: &str, cx: &mut Context<TalkComposer>) -> bool {
        let model = self.model.clone();
        let receiver = match model.head() {
            Some(head) => self.receiver(&head),
            None => return false,
        };
        let Some(message) = model.composer().take(&receiver, body) else {
            return false;
        };
        model.composing().drafts.sent(model.draft());
        let saying = self.asides.say(&message.words, body, &message.outgoing);
        // What comes back is as the person wrote it.
        let (body, moves) = (body.to_owned(), self.asides.moves().clone());
        cx.spawn(async move |_, _| {
            let Err(unsaid) = saying.await else {
                return (message.kept)();
            };
            (model.composing().drafts).set_text(model.draft(), |now| with_queued(now, &body));
            (message.back)();
            if let Unsaid::Failed(failed) = unsaid {
                moves.start_failed(&failed.words());
            }
        })
        .detach();
        true
    }

    /// `/aside` with words: a new aside opens, and the words are its first, as + and then typing them would do.
    fn start_aside_from(&self, words: &str, cx: &mut Context<TalkComposer>) {
        self.asides.begin(None);
        if matches!(self.asides.open(), AsideOpen::New { .. }) {
            // What can't go yet waits with the words, in the new aside's composer.
            if !self.start_aside(words, cx) {
                let drafts = &self.model.composing().drafts;
                drafts.set_text(self.model.draft(), |_| words.to_owned());
            }
        }
    }

    /// Whose what is dictated here is, for the pill that carries it, and the project whose names it spells.
    fn says_whose(&self, head: &CoordinatorSnapshot) {
        let Some(voice) = &self.voice else { return };
        let text = &words().app.projects.project_view;
        let workspace = self.model.workspace();
        let to = Destination {
            to: text.carried_to(&head.project.name),
            back: Some(Place::project(&head.project.id).in_workspace(&workspace.id)),
            // What the person says to the coordinator starts it if it isn't running, so it goes from anywhere.
            thread: Some((workspace.clone(), head.thread_id.clone())),
            send: text.carried_send.to_owned(),
            take: text.carried_take.to_owned(),
        };
        voice.about(Some(to), Some((workspace, &head.project.id)));
    }

    fn receiver(&self, head: &CoordinatorSnapshot) -> Receiver {
        // A new aside's words go to who leads it, whoever has the coordinator.
        let receiving = match self.talking_to() {
            AsideOpen::New { .. } => self.asides.lead().map(|lead| lead.agent_id),
            _ => self.model.receiving(head),
        };
        let models = self.model.models();
        Receiver {
            name: receiving
                .as_deref()
                .map(|id| {
                    self.model
                        .agents()
                        .and_then(|agents| {
                            agents
                                .iter()
                                .find(|agent| agent.id == id)
                                .map(|agent| agent.name.clone())
                        })
                        .unwrap_or_else(|| id.to_owned())
                })
                .unwrap_or_default(),
            takes: takes_images(
                models.as_ref().map(|models| models.as_slice()),
                receiving.as_deref(),
            ),
        }
    }

    /// What the composer sends: asking to clear the chat is not said to the coordinator; anything else goes with its
    /// images and comments, unless they can't go yet, when the composer says why and keeps it all.
    pub fn submit(&mut self, body: &str, now: bool, cx: &mut Context<TalkComposer>) {
        let Some(head) = self.model.head() else {
            return;
        };
        let asks = command(body, head.view.forgettable);
        if !asks.is_command() && matches!(self.talking_to(), AsideOpen::New { .. }) {
            self.start_aside(body, cx);
            cx.notify();
            return;
        }
        if asks.is_command() {
            if let super::clear_chat::Command::Asks(asking) = asks {
                self.asking = asking;
            }
            self.model.composing().drafts.sent(self.model.draft());
            cx.notify();
            return;
        }
        // Heard once it is taken: what can't go yet stays, and so does where the person is.
        let taken = Rc::new(Cell::new(false));
        let takes = taken.clone();
        let model = self.model.clone();
        self.model.composer().submit(
            body,
            now,
            Sending {
                receiver: self.receiver(&head),
                after: self.model.last_sequence(),
                deliver: Box::new(move |words, now, outgoing| model.say(&words, now, &outgoing)),
                taken: Some(Box::new(move || takes.set(true))),
                lines_kept: None,
            },
        );
        if taken.get() {
            (self.sent)(cx);
        }
        cx.notify();
    }

    fn commands(
        &self,
        head: &CoordinatorSnapshot,
        me: &WeakEntity<TalkComposer>,
        cx: &mut App,
    ) -> Vec<ComposerCommand> {
        let clears = &words().app.conversation.composer_commands.clear;
        let busy = head
            .session
            .as_ref()
            .is_some_and(|session| session.turn_running);
        let (compacts, stops) = (self.model.clone(), self.model.clone());
        let asides = {
            let (me, later) = (me.clone(), cx.to_async());
            Rc::new(move |words: &str| {
                let (me, words) = (me.clone(), words.to_owned());
                later
                    .spawn(async move |cx| {
                        let _ = me.update(cx, |this, cx| this.start_aside_from(&words, cx));
                    })
                    .detach();
            })
        };
        commands_of(vec![
            Some(aside_command_of(asides)),
            // A goal is said to it, for a task, where its home takes goals: one of an older release takes none.
            (self.model.workspace().calls().sets_goals()).then(|| {
                let (me, later) = (me.clone(), cx.to_async());
                coordinator_goal_of(Rc::new(move |body: &str| {
                    let (me, body) = (me.clone(), body.to_owned());
                    later
                        .spawn(async move |cx| {
                            let _ = me.update(cx, |this, cx| this.submit(&body, false, cx));
                        })
                        .detach();
                }))
            }),
            self.model_command(head),
            compact_command_of(
                head.session.as_ref(),
                Rc::new(move || compacts.conversation().compact()),
            ),
            interrupt_command_of(
                busy,
                words().app.projects.project_view.coordinator_in_sentence,
                Rc::new(move || stops.interrupt()),
            ),
            head.view.forgettable.then(|| {
                let (me, later) = (me.clone(), cx.to_async());
                let asks = Rc::new(move || {
                    let me = me.clone();
                    // Heard on this pane once the command has run.
                    later
                        .spawn(async move |cx| {
                            let _ = me.update(cx, |this, cx| this.ask(ClearKind::View, cx));
                        })
                        .detach();
                });
                press_of("clear", clears.does, "remove", asks, None)
            }),
        ])
    }

    /// The project's own runs, the ones of no task, as a task's chip says its own; none with none up.
    fn runs(&self, head: &CoordinatorSnapshot, me: &WeakEntity<TalkComposer>) -> Option<Behind> {
        let own: Vec<_> = (head.launches.iter())
            .filter(|launch| launch.task_id.is_none())
            .cloned()
            .collect();
        own.iter().find(|launch| launch.ended.is_none())?;
        let processes = pill_of(&[], &own, althar_words::clock::now(), true);
        let (stops, opens, me) = (self.model.clone(), self.opens.clone(), me.clone());
        Some(
            Behind::new(
                "talk-behind",
                BehindProps {
                    processes,
                    open: Some(self.pinned.edge().as_deref() == Some(RUNS)),
                    ..BehindProps::default()
                },
            )
            .on_stop(move |id, _, _| {
                if let Some(run) = run_id_of(id) {
                    stops.conversation().stop_launch(run);
                }
            })
            .on_open_url(move |id, _, cx| {
                let run = run_id_of(id).and_then(|id| own.iter().find(|one| one.id == id));
                if let Some(url) = run.and_then(|run| run.url.as_deref()) {
                    opens(url, cx);
                }
            })
            .on_open_change(move |open, _, cx| {
                let _ = me.update(cx, |this, cx| {
                    this.pinned.opens(RUNS, open);
                    cx.notify();
                });
            }),
        )
    }

    /// `/model`: who the coordinator runs on, as its picker chooses it.
    fn model_command(&self, head: &CoordinatorSnapshot) -> Option<ComposerCommand> {
        let (known, agents) = (self.model.models(), self.model.agents()?);
        let picks = self.model.clone();
        model_command_of(
            known.as_ref().map_or(&[][..], |known| known.as_slice()),
            words().app.projects.project_view.coordinator_in_sentence,
            &agents,
            self.model.chosen(head).as_ref(),
            Rc::new(move |choice| {
                let session = picks.conversation().session();
                picks.lead().choose(session.as_ref(), choice);
            }),
        )
    }

    /// Asks whether to clear the chat, opened on `kind`.
    fn ask(&mut self, kind: ClearKind, cx: &mut Context<TalkComposer>) {
        self.asking = Some(kind);
        cx.notify();
    }

    /// The question about clearing the chat, while it is asked.
    fn clear_dialog(
        &self,
        head: &CoordinatorSnapshot,
        me: &WeakEntity<TalkComposer>,
    ) -> Option<ClearChatDialog> {
        let asking = self.asking?;
        let (model, closes) = (self.model.clone(), me.clone());
        Some(
            ClearChatDialog::new(
                "clear-chat",
                head.view.clearable,
                move |kind, _, _| model.clear(kind == KitClear::Forget),
                move |_, cx| {
                    let _ = closes.update(cx, |this, cx| {
                        this.asking = None;
                        cx.notify();
                    });
                },
            )
            .start_on(match asking {
                ClearKind::View => KitClear::View,
                ClearKind::Forget => KitClear::Forget,
            }),
        )
    }

    /// The lines about who answers, and what went wrong, on the composer's edge.
    fn notice(&self, head: &CoordinatorSnapshot) -> Vec<AnyElement> {
        let text = &words().app.projects.project_view;
        let names = self.model.names();
        let session = head.session.as_ref();
        let held = session.is_some_and(|session| session.held);
        let mut lines: Vec<AnyElement> = Vec::new();
        lines.extend(move_failed(self.asides.moves()));
        if let Some(error) = self.model.conversation().error() {
            let dismisses = self.model.clone();
            lines.push(
                el(&STYLES, "failure")
                    .element(
                        Problem::new("talk-error", error).action(
                            LinkButton::new("talk-dismiss", text.dismiss)
                                .on_click(move |_, _, _| dismisses.conversation().dismiss_error()),
                        ),
                    )
                    .into_any_element(),
            );
        }
        if let (Some(waiting), Some(session)) = (self.model.lead().waiting(session), session) {
            let from = names
                .model(Some(&session.agent_id), session.model.as_deref(), None)
                .name;
            let to = names
                .model(Some(&waiting.agent_id), waiting.model.as_deref(), None)
                .name;
            let keeps = self.model.clone();
            lines.push(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(SharedString::from(text.handing_over(&to, &from)))
                    .child(
                        LinkButton::new("talk-keep", text.keep(&from))
                            .on_click(move |_, _, _| keeps.lead().keep()),
                    )
                    .into_any_element(),
            );
        } else if !held && self.model.agents().is_some_and(|agents| agents.is_empty()) {
            let goes = self.goes.clone();
            let agents =
                LinkButton::new("talk-agents", text.sign_one_in).on_click(move |_, _, cx| {
                    goes.tell(Going::OpenSettings(Some("agents".into())), cx)
                });
            lines.push(said(text.needs_agent.into(), agents));
        } else if !held
            && let Some(was) = head.suggested.as_ref().filter(|one| !one.available)
            && let Some(chosen) = self.model.chosen(head)
        {
            // What it ran on last is signed out: who answers instead, and the way back.
            let agents = self.model.agents().unwrap_or_default();
            let named = (agents.iter().find(|agent| agent.id == chosen.agent_id))
                .map_or(chosen.agent_id.as_str(), |agent| agent.name.as_str());
            let (goes, agent) = (self.goes.clone(), was.agent_id.clone());
            let signs = LinkButton::new("talk-sign-in", text.sign_in).on_click(move |_, _, cx| {
                let (agent, account) = (agent.clone(), None);
                goes.tell(Going::SignIn { agent, account }, cx)
            });
            lines.push(said(text.signed_out(&was.agent_name, named), signs));
        }
        if let Some(back) = self.pinned.back() {
            lines.push(merging_back(&back));
        }
        lines
    }
}

/// A line's words and its way on, together.
fn said(words: String, way: LinkButton) -> AnyElement {
    div()
        .flex()
        .flex_wrap()
        .gap_1()
        .child(SharedString::from(words))
        .child(way)
        .into_any_element()
}

impl Render for TalkComposer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<TalkComposer>) -> impl IntoElement {
        let text = &words().app.projects.project_view;
        let me = cx.entity().downgrade();
        let Some(head) = self.model.head() else {
            return div().into_any_element();
        };
        self.says_whose(&head);
        let items = self.model.items();
        let model = self.model.clone();
        let session = head.session.as_ref();
        // A new aside: its first words go to it, on the lead its picker shows, with nothing of the coordinator's on it.
        let talking = self.talking_to();
        let new = matches!(talking, AsideOpen::New { .. });
        let lead = (new.then(|| self.asides.lead()).flatten()).map(|lead| {
            Choice::new(
                &lead.agent_id,
                lead.model.as_deref(),
                lead.effort.flatten().as_deref(),
            )
        });
        let busy = !new && session.is_some_and(|session| session.turn_running);
        let receiver = self.receiver(&head);
        model.composer().set_agent(
            (lead.as_ref().map(|lead| lead.agent_id.clone()))
                .or_else(|| model.receiving(&head))
                .as_deref(),
        );
        let drafts = model.composing().drafts.clone();
        let draft = model.draft().to_owned();
        let queued = Rc::new(match new {
            true => Vec::new(),
            false => model.queued(&head, &items),
        });
        let (images, files, note) = kit::attachments(&model.images().props(&receiver));
        let props = ComposerProps {
            value: drafts.text(&draft).into(),
            placeholder: match &talking {
                AsideOpen::New { quote: None, .. } => asides_text().new_placeholder.into(),
                AsideOpen::New { .. } => asides_text().quote_placeholder.into(),
                _ if busy && model.steers() => text.placeholder_busy_steer.into(),
                _ if busy => text.placeholder_busy.into(),
                _ => text.placeholder.into(),
            },
            busy,
            steer: model.steers(),
            queued: queued.iter().map(kit::queued).collect(),
            suggestion: self.helping.suggestion().map(Into::into),
            images,
            files,
            file_note: note,
            stop: Some(
                (words().app.conversation.composer_commands.interrupt)
                    .does(text.coordinator_in_sentence)
                    .into(),
            ),
            ..ComposerProps::default()
        };
        let heard = |then: fn(&mut TalkComposer, SharedString, &mut Context<TalkComposer>)| {
            let me = me.clone();
            Rc::new(move |words: SharedString, _: &mut Window, cx: &mut App| {
                let _ = me.update(cx, |this, cx| then(this, words, cx));
            }) as Rc<dyn Fn(SharedString, &mut Window, &mut App)>
        };
        let with = |act: OnMessage| {
            let model = model.clone();
            Rc::new(move |id: SharedString, _: &mut Window, _: &mut App| act(&model, &id))
                as Rc<dyn Fn(SharedString, &mut Window, &mut App)>
        };
        let (editing, sending, stops) = (queued.clone(), queued.clone(), model.clone());
        let handlers = ComposerHandlers {
            on_change: Some(heard(|this, words, cx| {
                let draft = this.model.draft().to_owned();
                this.model
                    .composing()
                    .drafts
                    .set_text(&draft, |_| words.to_string());
                cx.notify();
            })),
            on_submit: Some(heard(|this, words, cx| this.submit(&words, false, cx))),
            on_send_now: Some(heard(|this, words, cx| this.submit(&words, true, cx))),
            on_stop_agent: busy.then(|| {
                Rc::new(move |_: &mut Window, _: &mut App| stops.interrupt())
                    as Rc<dyn Fn(&mut Window, &mut App)>
            }),
            on_edit_queued: Some(with(Rc::new(move |model, id| {
                model.composer().edit(id, &editing)
            }))),
            on_send_queued_now: Some(with(Rc::new(move |model, id| {
                model
                    .composer()
                    .send_queued_now(id, &sending, model.last_sequence())
            }))),
            on_unqueue: Some(with(Rc::new(|model, id| {
                model.conversation().take_back(id, || {});
            }))),
            on_add_files: Some({
                let (adds, receiver) = (model.clone(), receiver.clone());
                Rc::new(move |files, _, _: &mut Window, cx: &mut App| {
                    adds.images().add(kit::added(files), &receiver, &host(cx));
                })
            }),
            on_remove_image: Some(with(Rc::new(|model, id| model.images().remove_image(id)))),
            on_remove_file: Some(with(Rc::new(|model, id| model.images().remove_file(id)))),
            ..ComposerHandlers::default()
        };
        let asks = model.clone();
        let mut composer = Composer::new("coordinator-composer", props)
            .takes_focus(move || asks.composing().drafts.take_focus(asks.draft()))
            .handlers(handlers)
            .history(kit::history(&drafts.history(&draft)))
            .comments(comment_chips(
                &model.composing().comments,
                &draft,
                &self.reopens(),
            ))
            .commands(match new {
                true => Vec::new(),
                false => (self.commands(&head, &me, cx).iter())
                    .map(kit::command)
                    .collect(),
            })
            .picks(model.composer().picks().iter().map(kit::picks).collect());
        for notice in self.notice(&head) {
            composer = composer.notice(notice);
        }
        if let AsideOpen::New {
            quote: Some(quote), ..
        } = &talking
        {
            composer = composer.above(quoted(&self.asides, quote));
        }
        if !new {
            self.pinned.show(&items);
            if let Some(offer) = fork_offer(&self.repositories) {
                composer = composer.above(offer);
            }
            if let Some(runs) = self.runs(&head, &me) {
                composer = composer.above(runs);
            }
            let opens = me.clone();
            let pills = merging_pills(&self.pinned, move |which, open, cx| {
                let _ = opens.update(cx, |this, cx| {
                    this.pinned.opens(which, open);
                    cx.notify();
                });
            });
            for pill in pills {
                composer = composer.above(pill);
            }
        }
        // A new aside has used nothing of the coordinator's context.
        let compacts = model.clone();
        let ring = context_meter(
            "coordinator-context",
            session.filter(|_| !new),
            &model.names(),
            Used {
                usage: head.usage.as_deref(),
                heading: words().app.projects.project_view.usage_heading,
            },
            &self.compacting,
            move || compacts.conversation().compacts(),
        );
        if let Some(ring) = ring {
            let me = me.clone();
            composer = composer.meter(ring.on_clear(move |_, cx| {
                let _ = me.update(cx, |this, cx| this.ask(ClearKind::Forget, cx));
            }));
        }
        if let Some(agents) = model.agents().filter(|agents| !agents.is_empty())
            && let Some(choice) = lead.or_else(|| model.chosen(&head))
        {
            let known = model.models();
            let (picks, asides) = (model.clone(), self.asides.clone());
            let on_change: OnChoice = Rc::new(move |choice, _, _| {
                // A new aside's pick is its own: the coordinator's stays as it was.
                if new {
                    return asides.choose(lead_of(choice));
                }
                let session = picks.conversation().session();
                picks.lead().choose(session.as_ref(), choice);
            });
            let picker = model_choice(
                "coordinator-model",
                if new {
                    asides_text().lead
                } else {
                    text.coordinator
                },
                known.as_ref().map_or(&[][..], |known| known.as_slice()),
                &agents,
                &choice,
                &self.saved,
                on_change.clone(),
            );
            let known = known.as_ref().map_or(&[][..], |known| known.as_slice());
            let picker = (self.browsing).offer(picker, known, &agents, &choice, on_change);
            composer = composer.picker(picker);
        }
        let composer = dictating(composer, self.voice.as_ref(), &self.goes, window, cx);
        let mut drawn = el(&STYLES, "composer").element(composer);
        if let Some(dialog) = self.clear_dialog(&head, &me) {
            drawn = drawn.element(over(dialog));
        }
        if let Some(browser) = self.browsing.over("coordinator-models") {
            drawn = drawn.element(over(browser));
        }
        drawn.into_any_element()
    }
}
