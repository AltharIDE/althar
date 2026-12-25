//! The board, drawn (the renderer's `features/board/BoardView.tsx`, its `BoardView` and the rows and cards around it) on
//! the kit's board area: the lanes, their heads and counts, and each card, row and call as the card makers say it
//! ([`cards`](super::cards)). One drawing function and its helpers, no model: the screen that owns the board calls
//! [`board`] from its `render`, and hears what the person asks of it as a [`BoardIntent`].

use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use althar_contract::{BoardCall, BoardTask, CanvasSummary};
use althar_kit::css::{self, El, Module, el};
use althar_kit::foundations::vocabulary::{
    BoardLane, Outcome, TaskKind, TaskStatus as KitStatus, TrackStep, Wait,
};
use althar_kit::foundations::{Brand as KitBrand, CodeHost, IconName};
use althar_kit::motion::list_motion::{Lists, Options as MotionOptions, Version, list_motion};
use althar_kit::primitives::{
    AgentsWhy, Button, ButtonSize, ButtonVariant, LinkButton, MenuItem, MergeButton,
    MergeFeelStage, NextStep, NextSteps, Problem, ProblemSize, Tooltip, TrackItem as KitTrackItem,
    held_back_words,
};
use althar_kit_board::{
    ArtifactTile, Board, BoardCard, BoardCardProps, BoardChangeMark, BoardColumn,
    BoardFolds as KitFolds, BoardRunsOn, BranchChip, BranchChipProps, CallCard as KitCallCard,
    CallCardProps, CallCardWords, ChangeMarkTone, Choice as KitChoice, Fact as KitFact, FactLine,
    FactTone, FileChips, FindingsProps, FoldedRow, FoldedRowProps, HandedFile, KeptRow,
    KeptRowProps, LaneChoice, LaneCount, LaneOrder, LaneShelf, MoveAnswer, NextLine, NextLineProps,
    NextLineRow, NextLineSplit, NextRow, NextRowProps, Place, PullChip, PullChipProps,
    Question as KitQuestion, SaidBy, ScratchChat, ScratchShelf, ScratchShelfProps, SettleWays,
    SettleWaysProps, SettledAction, SettledRow, SettledRowProps, Thumb as KitThumb, Thumbs,
    ThumbsProps, Way, board_divider, board_empty, board_list, started_by,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement as _, Role, ScrollHandle, SharedString,
    Styled as _, Window, div, px,
};

use super::arrived::Arrived;
use super::artifacts::{Question as ArtifactQuestion, tile_of};
use super::cards::RunsOn;
use super::cards::calls::{CallCard, call_card_of};
use super::cards::running::step_word_of;
use super::cards::{
    Acting, Card, Corner, Fact, FactIcon, Foot, Kind, MarkTone, MergeFeel, Next, Object, Press,
    TrackState, abandoned_card_of, issues_card_of, kind_word_of, permission_card_of, ready_card_of,
    running_card_of, running_in, stamp, stopped_card_of, text, waiting_card_of,
};
use super::folds::BoardFolds;
use super::landing::Landing;
use super::lanes::{Lanes, RunningOrder, Task, Waiting, yours_of};
use super::model::AnswersArtifact;
use crate::features::team::view::{RowTeam, team_menu};
use crate::features::team::{How, can_hold, team_change_of};
use crate::shared::calls::takes_done;
use crate::shared::items::drawn::picture_of;
use crate::shared::models::agents::{
    at_once_words, busy_words, held_why_words, in_line_words, reconnects_words, waits_words,
    worker_wait_words,
};
use crate::shared::tasks::canvas_of;
use crate::shared::tasks::kit_status::kit_status;
use crate::shared::tasks::standing::Tone;
use crate::shared::tasks::waiting::ReadyTask;
use crate::shared::tasks::{Waiting as Blocked, abandoned_blocker, blocker_words, is_folded};
use crate::shared::words::{Brand, ago, clock};
use crate::styles;
use crate::views::opens;
use crate::views::style::{colour, theme};

static STYLES: Module = styles::module("renderer/features/board/Board.module.css");

/// A lane's narrowest beside the conversation, in px (Project.module.css's `--lane-min`).
const BESIDE: f32 = 186.;

/// Which of Settled's tabs shows, while something is kept for later.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shelf {
    #[default]
    Settled,
    Kept,
}

/// Closing settled tasks' pull requests from their rows: the one closing now, and the last that failed and why
/// (`ClosingPullRequests`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Closing<'a> {
    pub busy: Option<&'a str>,
    /// The task whose close failed, and why.
    pub failed: Option<(&'a str, &'a str)>,
}

/// What the board draws, as its screen gives it.
pub struct BoardShown<'a> {
    pub lanes: &'a Lanes,
    pub acting: &'a Acting<'a>,
    pub agent_name: &'a dyn Fn(Option<&str>) -> String,
    /// The time now, ISO, for countdowns and how long work has run.
    pub now: &'a str,
    /// Beside the conversation, where its lanes may be narrower.
    pub beside: bool,
    pub folds: &'a BoardFolds,
    pub scrolls: &'a LaneScrolls,
    pub order: RunningOrder,
    pub arrived: &'a Arrived,
    pub more_settled: bool,
    /// Titles as they are drawn now, where an agent renames a task.
    pub titles: Titles,
    /// What makes its cards taller or shorter, beside which lanes they are in: another as that changes.
    pub revision: u64,
    /// The card something flies to, or has just come down on.
    pub landing: Option<Landing>,
    pub line_failed: Option<&'a str>,
    /// The thread open beside the board.
    pub current: Option<&'a str>,
    pub can_sign_in: bool,
    /// Which of Settled's tabs shows (`useState`, the screen's).
    pub shelf: Shelf,
    /// Closing settled tasks' pull requests; none where they can't be.
    pub closing: Option<Closing<'a>>,
    /// Puts the person in the coordinator's composer, from Up next while it has nothing on it (`onTalk`).
    pub can_talk: bool,
    /// Opens this computer's load and agents, from Up next's line over what is held back (`onPlaces`).
    pub can_see_places: bool,
    /// The agents the person turned off: a step stuck on one's sign-in offers none (`useAgentsOff`).
    pub agents_off: &'a BTreeSet<String>,
    /// The worker a task runs on, by the worker's id; none until the workspace's workers are read.
    pub worker: &'a dyn Fn(&str) -> Option<RunsOn>,
    /// This computer, or the workspace's, as what holds work back at its start (`useWorkspaceName`'s title).
    pub place: &'a str,
    /// The project's canvases, which its artifacts' tiles are drawn of; none until they are read.
    pub canvases: &'a [CanvasSummary],
    /// Why the last answer to an artifact's call couldn't go, by the call's id.
    pub unanswered: &'a dyn Fn(&str) -> Option<String>,
    /// Answers an artifact's question with a choice, from its tile.
    pub answer: AnswersArtifact,
    /// Every task of the board, an artifact's chat set aside or left in another lane among them.
    pub tasks: &'a [BoardTask],
    /// Why the last task the person abandoned from its row wasn't.
    pub abandon_failed: Option<&'a str>,
    /// Its rows start a plan, hold it, and change its team; none where nothing here can.
    pub team: Option<Teams>,
}

/// How far each lane is scrolled, kept while the board is out of sight behind a task or another tab.
#[derive(Clone, Default)]
pub struct LaneScrolls {
    pub next: ScrollHandle,
    pub running: ScrollHandle,
    pub yours: ScrollHandle,
    pub settled: ScrollHandle,
}

/// What the rows of Up next offer of a plan's team.
#[derive(Clone, Default)]
pub struct Teams {
    /// Each plan's team in a line, by its task.
    pub lines: HashMap<String, String>,
    /// Plans starting or being held: they offer neither until they have.
    pub starting: HashSet<String>,
}

/// What a press on the board asks of its screen.
#[derive(Clone, Debug, PartialEq)]
pub enum BoardIntent {
    /// Opens a task, by its thread (`onOpen`).
    Open {
        thread_id: String,
    },
    /// What a card does without opening its task: push, merge, ship, done, keep, resolve now, carry on, sign in.
    Card {
        task_id: String,
        press: Press,
    },
    /// Answers a call (`allow`) from where the board shows it.
    Answer {
        attention_id: String,
        allow: bool,
    },
    Fold(BoardFolds),
    Order(RunningOrder),
    /// Settled's tab (`useState`'s `setShelf`).
    Shelf(Shelf),
    ShowOlder,
    OldestFirst,
    CancelTurn {
        thread_id: String,
    },
    /// Starts a row held back now, whatever is free (`line.startAnyway`).
    StartAnyway {
        task_id: String,
    },
    /// Abandons a task, once asked.
    Abandon {
        task_id: String,
    },
    /// Opens an artifact in its room (`askToOpen`), by its canvas, or, before its first version, its chat's task.
    OpenArtifact {
        id: String,
    },
    /// Asks before a row's task is abandoned.
    AskAbandon {
        task_id: String,
    },
    /// Starts a plan, or holds it, from its row (`team.start`, `team.hold`).
    StartPlan {
        plan_id: String,
    },
    HoldPlan {
        plan_id: String,
    },
    /// Opens a task's team (`team.change`).
    ChangeTeam {
        task_id: String,
    },
    /// Resumes a task folded into another, telling its lead `note` (`sendBack(work, note, true)`).
    Resume {
        task_id: String,
        note: String,
    },
    /// Closes a settled task's pull request, still open on its host (`closing.close`).
    ClosePullRequest {
        task_id: String,
        url: String,
    },
    /// Puts the person in the coordinator's composer (`onTalk`).
    Talk,
    /// Opens this computer's load and agents (`onPlaces`).
    Places,
}

/// What a press asks of the screen.
pub type On = Rc<dyn Fn(BoardIntent, &mut Window, &mut App)>;

/// Puts tasks of the line at their places, one after the other (`onMove`), and answers for the row the person moved: the
/// line keeps the order it shows once all are taken, and goes back at the first that isn't. It is given the app alone, as
/// the kit's line hears a move inside the window's own update.
pub type OnMove = Rc<dyn Fn(Vec<(String, usize)>, &mut App) -> MoveAnswer>;

/// What the drawing carries to each card, row and handler.
#[derive(Clone)]
struct Draw {
    on: On,
    on_move: OnMove,
    current: Option<String>,
    /// The worker each task runs on, by the task's id, where it isn't the workspace.
    runs_on: Rc<HashMap<String, RunsOn>>,
    titles: Titles,
    landing: Option<Landing>,
    /// The lists its cards and rows move in, from lane to lane.
    lists: Lists,
}

/// Titles an agent's rename is typing itself into, by the task's id.
pub type Titles = Rc<HashMap<String, SharedString>>;

impl Draw {
    /// A task's title as it is drawn now: typed in where an agent renames it, and shown at once where the person did.
    fn titled(&self, task_id: &str, title: &str) -> SharedString {
        (self.titles.get(task_id).cloned()).unwrap_or_else(|| title.to_owned().into())
    }

    fn title(&self, work: &BoardTask) -> SharedString {
        self.titled(&work.task_id, &work.title)
    }

    /// A handler that asks the screen for `intent`.
    fn tell(&self, intent: BoardIntent) -> impl Fn(&mut Window, &mut App) + 'static {
        let on = self.on.clone();
        move |window, cx| on(intent.clone(), window, cx)
    }

    fn open(&self, thread_id: &str) -> impl Fn(&mut Window, &mut App) + 'static {
        self.tell(BoardIntent::Open {
            thread_id: thread_id.to_owned(),
        })
    }

    fn is_current(&self, thread_id: &str) -> bool {
        self.current.as_deref() == Some(thread_id)
    }
}

/// An element's id, stable by what it draws.
fn id_of(kind: &str, key: &str) -> ElementId {
    ElementId::from(SharedString::from(format!("{kind}-{key}")))
}

// ---------------------------------------------------------------------------------------------------------------------
// What a card is made of, on the kit's parts.

fn kind_of(kind: Kind) -> TaskKind {
    match kind {
        Kind::Change => TaskKind::Change,
        Kind::Review => TaskKind::Review,
        Kind::Plain => TaskKind::Plain,
    }
}

fn mark_tone(tone: MarkTone) -> ChangeMarkTone {
    match tone {
        MarkTone::Signal => ChangeMarkTone::Signal,
        MarkTone::Live => ChangeMarkTone::Live,
        MarkTone::Danger => ChangeMarkTone::Danger,
        MarkTone::Ok => ChangeMarkTone::Ok,
        MarkTone::Still => ChangeMarkTone::Still,
    }
}

fn track_state(state: TrackState) -> TrackStep {
    match state {
        TrackState::Done => TrackStep::Done,
        TrackState::Now => TrackStep::Now,
        TrackState::Seen => TrackStep::Seen,
        TrackState::Next => TrackStep::Next,
    }
}

fn fact_tone(tone: Tone) -> FactTone {
    match tone {
        Tone::Quiet => FactTone::Quiet,
        Tone::Ok => FactTone::Ok,
        Tone::Warm => FactTone::Warm,
        Tone::Danger => FactTone::Danger,
        Tone::Live => FactTone::Live,
    }
}

fn fact_icon(icon: FactIcon) -> IconName {
    match icon {
        FactIcon::Branch => IconName::Branch,
        FactIcon::Up => IconName::Up,
        FactIcon::Close => IconName::Close,
        FactIcon::Stop => IconName::Stop,
        FactIcon::Check => IconName::Check,
        FactIcon::Pr => IconName::Pr,
    }
}

fn brand_of(brand: Brand) -> KitBrand {
    match brand {
        Brand::GitHub => KitBrand::GitHub,
        Brand::GitLab => KitBrand::GitLab,
        Brand::Bitbucket => KitBrand::Bitbucket,
        Brand::Linear => KitBrand::Linear,
        Brand::Jira => KitBrand::Jira,
        Brand::Confluence => KitBrand::Confluence,
        Brand::Atlassian => KitBrand::Atlassian,
        Brand::Trello => KitBrand::Trello,
        Brand::ClickUp => KitBrand::ClickUp,
    }
}

fn fact(base: &str, at: usize, one: &Fact) -> AnyElement {
    let mut fact = KitFact::new(id_of(base, &format!("fact-{at}")), one.words.clone())
        .tone(fact_tone(one.tone));
    if let Some(icon) = one.icon {
        fact = fact.icon(fact_icon(icon));
    }
    if one.alert {
        fact = fact.role(Role::Alert);
    }
    fact.into_any_element()
}

fn foot(base: &str, foot: &Foot) -> AnyElement {
    match foot {
        Foot::Fact(one) => fact(base, 0, one),
        Foot::FactLine(facts) => FactLine::new(
            id_of(base, "facts"),
            facts
                .iter()
                .enumerate()
                .map(|(at, one)| fact(base, at, one)),
        )
        .into_any_element(),
        Foot::Findings { count, detail } => althar_kit_board::Findings::new(FindingsProps {
            count: *count as u32,
            detail: detail.clone().map(SharedString::from),
        })
        .into_any_element(),
    }
}

fn object(base: &str, one: &Object) -> AnyElement {
    match one {
        Object::Pull(pull) => {
            let mut chip = PullChip::new(PullChipProps {
                host: Some(CodeHost {
                    name: pull.host.name.into(),
                    brand: Some(brand_of(pull.host.brand)),
                }),
                repo: pull.repo.clone().map(SharedString::from),
                number: pull.number as u32,
                add: pull.size.map(|size| size.add as u32),
                del: pull.size.map(|size| size.del as u32),
                by: pull.by.clone().map(SharedString::from),
            });
            // A host that doesn't count a number as `#`, as GitLab does, says its own prefix.
            if let Some(prefix) = pull.prefix.clone() {
                chip = chip.number_words(move |number| format!("{prefix}{}", number as i64));
            }
            chip.into_any_element()
        }
        Object::Branch(branch) => BranchChip::new(BranchChipProps {
            name: branch.name.clone().into(),
            add: branch.size.map(|size| size.add as u32),
            del: branch.size.map(|size| size.del as u32),
        })
        .into_any_element(),
        Object::Thumbs(thumbs) => Thumbs::new(
            id_of(base, "thumbs"),
            ThumbsProps {
                pictures: thumbs
                    .iter()
                    .map(|thumb| KitThumb {
                        id: thumb.id.clone().into(),
                        src: thumb.src.clone().into(),
                        name: thumb.name.clone().into(),
                    })
                    .collect(),
                making: 0,
            },
        )
        .into_any_element(),
        Object::FileChips(files) => FileChips::new(
            id_of(base, "files"),
            files
                .iter()
                .map(|file| HandedFile {
                    path: file.path.clone().into(),
                    add: file.add.map(|add| add as u32),
                })
                .collect(),
        )
        .into_any_element(),
        // styles: Board.module.css once compiled (`.chips`: a column, 4px apart).
        Object::Chips(chips) => div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .children(
                chips
                    .iter()
                    .enumerate()
                    .map(|(at, chip)| object(&format!("{base}-{at}"), chip)),
            )
            .into_any_element(),
    }
}

/// What a press on a card asks of the screen, for its task.
fn pressed(draw: &Draw, task_id: &str, press: &Press) -> impl Fn(&mut Window, &mut App) + 'static {
    draw.tell(BoardIntent::Card {
        task_id: task_id.to_owned(),
        press: press.clone(),
    })
}

fn next(draw: &Draw, base: &str, task_id: &str, at: usize, one: &Next) -> AnyElement {
    let id = id_of(base, &format!("next-{at}"));
    match one {
        Next::Merge {
            words,
            label,
            busy,
            press,
            bypass,
        } => {
            let mut button = MergeButton::new(id)
                .words(words.clone())
                .strip(true)
                .busy(*busy)
                .label(label.clone())
                .on_merge({
                    let tell = pressed(draw, task_id, press);
                    move |window, cx| tell(window, cx)
                });
            if let Some(bypass) = bypass {
                let tell = pressed(draw, task_id, bypass);
                button = button.on_bypass_queue(move |window, cx| tell(window, cx));
            }
            button.into_any_element()
        }
        Next::Step {
            words,
            signal,
            busy,
            doing,
            label,
            press,
        } => {
            let mut step = NextStep::new(id, words.clone()).signal(*signal).busy(*busy);
            if let Some(doing) = doing {
                step = step.doing(doing.clone());
            }
            if let Some(label) = label {
                step = step.label(label.clone());
            }
            if let Some(press) = press {
                let tell = pressed(draw, task_id, press);
                step = step.on_press(move |window, cx| tell(window, cx));
            }
            step.into_any_element()
        }
    }
}

fn corner(draw: &Draw, base: &str, task_id: &str, one: &Corner) -> AnyElement {
    let Corner::SettleWays { done, keep, busy } = one;
    let mut ways = SettleWays::new(
        id_of(base, "settle"),
        SettleWaysProps {
            done_hint: done.as_ref().map(|(_, hint)| hint.clone().into()),
            keep_hint: keep.as_ref().map(|(_, hint)| hint.clone().into()),
            busy: busy.then_some(Way::Done),
            place: Place::Card,
            ..SettleWaysProps::default()
        },
    );
    if let Some((press, _)) = done {
        let tell = pressed(draw, task_id, press);
        ways = ways.on_done(move |window, cx| tell(window, cx));
    }
    if let Some((press, _)) = keep {
        let tell = pressed(draw, task_id, press);
        ways = ways.on_keep(move |window, cx| tell(window, cx));
    }
    ways.into_any_element()
}

/// A row or a card, drawn again only as `key`, all that it says and asks for, isn't what it was: the pointer over one, or
/// one that changed, draws no other. What a press on it asks goes to the screen, which answers by what it has then.
fn kept<K: PartialEq + 'static, E: IntoElement>(
    id: String,
    key: K,
    draw: impl Fn() -> E + 'static,
) -> AnyElement {
    css::kept(SharedString::from(id), key, move |_, _| draw()).into_any_element()
}

/// A task's card on the kit's `BoardCard`.
fn card(draw: &Draw, key: &str, task_id: &str, thread_id: &str, card: &Card) -> AnyElement {
    let drawn = {
        let says = (
            card.clone(),
            draw.titled(task_id, &card.title),
            draw.runs_on.get(task_id).cloned(),
            (thread_id.to_owned(), draw.is_current(thread_id)),
        );
        let (draw, card) = (draw.clone(), card.clone());
        let [key, task_id, thread_id] = [key, task_id, thread_id].map(str::to_owned);
        kept(format!("kept-card-{key}"), says, move || {
            card_kit(&draw, &key, &task_id, &thread_id, &card)
        })
    };
    let drawn = match draw.landing.as_ref().filter(|landing| landing.is(task_id)) {
        Some(landing) => landing.holding(drawn),
        None => drawn,
    };
    // As it was, for it to fade where it stood once it is gone.
    let was = (draw.clone(), key.to_owned(), task_id.to_owned());
    let (thread, held) = (thread_id.to_owned(), card.clone());
    let moves = key.strip_prefix(ASK).unwrap_or(key).to_owned();
    (draw.lists)
        .item(moves, div().w_full().child(opens(thread_id, drawn)))
        .copy(move |_, _| {
            let (draw, key, task_id) = &was;
            card_kit(draw, key, task_id, &thread, &held).into_any_element()
        })
        .into_any_element()
}

/// What a card's own key starts with where it is a call's, not its task's.
const ASK: &str = "ask-";

/// An item of the board's lists that isn't a card: it slides and travels by its key, and is simply gone as it goes.
fn moves(draw: &Draw, key: &str, drawn: AnyElement) -> AnyElement {
    (draw.lists)
        .item(key.to_owned(), div().w_full().child(drawn))
        .into_any_element()
}

/// What each lane draws, by the key it moves by, as [`board`] draws it: what the places of its cards stand on.
fn drawn_in(shown: &BoardShown<'_>) -> Version {
    let lanes = shown.lanes;
    let ids = |all: &[Task]| -> Vec<SharedString> {
        all.iter().map(|work| work.task_id.clone().into()).collect()
    };
    let calls =
        (lanes.calls.iter()).map(
            |call| match is_ask(call) && chat_of(shown, call).is_some() {
                true => call.task_id.clone().unwrap_or_default().into(),
                false => call.id.clone().into(),
            },
        );
    let yours = (lanes.waiting.iter())
        .map(|waiting| waiting.task.task_id.clone().into())
        .chain(calls)
        .chain(ids(&lanes.issues))
        .chain(ids(&lanes.abandoned))
        .chain(ids(&lanes.ready))
        .collect();
    let settled = match shown.shelf == Shelf::Kept && !lanes.kept.is_empty() {
        true => ("kept".into(), ids(&lanes.kept)),
        // The lane says nothing is settled yet until its count comes, and draws no row till then.
        false if lanes.settled_total > 0. || !lanes.kept.is_empty() => {
            ("settled".into(), ids(&lanes.settled))
        }
        false => ("settled".into(), Vec::new()),
    };
    vec![
        (
            "next".into(),
            ids(&lanes.next)
                .into_iter()
                .chain(ids(&lanes.stopped))
                .collect(),
        ),
        (
            "running".into(),
            (running_in(&lanes.running, shown.order).iter())
                .map(|work| work.task_id.clone().into())
                .collect(),
        ),
        ("yours".into(), yours),
        settled,
    ]
}

fn card_kit(draw: &Draw, key: &str, task_id: &str, thread_id: &str, card: &Card) -> BoardCard {
    let base = format!("card-{key}");
    let props = BoardCardProps {
        status: card.status.map(kit_status),
        word: card.word.clone().into(),
        kind: card.kind.map(kind_of),
        local: card.local,
        artifact: card.artifact,
        at: card.at.clone().map(SharedString::from),
        title: draw.titled(task_id, &card.title),
        why: card.why.clone().map(SharedString::from),
        why_one_line: card.why_one_line,
        command: card.command.clone().map(SharedString::from),
        command_whole: card.command_whole.clone().map(SharedString::from),
        problem: card.problem.clone().map(SharedString::from),
        track: card
            .track
            .iter()
            .map(|item| KitTrackItem {
                label: item.label.clone().into(),
                state: track_state(item.state),
            })
            .collect(),
        from: card.from.clone().map(SharedString::from),
        started_by: card.started_by.clone().map(SharedString::from),
        toward: card.toward.clone().map(SharedString::from),
        changes: card.changes,
        marks: card
            .marks
            .iter()
            .map(|mark| BoardChangeMark {
                name: mark.name.clone().into(),
                says: mark.says.clone().into(),
                tone: mark_tone(mark.tone),
            })
            .collect(),
        runs_on: (card.runs_on.as_ref())
            .or_else(|| draw.runs_on.get(task_id))
            .map(|runs_on| BoardRunsOn {
                name: runs_on.name.clone().into(),
                offline: runs_on.offline,
            }),
        merge: card.merge.map(|merge| match merge {
            MergeFeel::Ready => MergeFeelStage::Ready,
            MergeFeel::Merging => MergeFeelStage::Merging,
            MergeFeel::Queued => MergeFeelStage::Queued,
        }),
        current: draw.is_current(thread_id),
    };
    let mut kit = BoardCard::new(ElementId::from(SharedString::from(base.clone())), props)
        .moves(task_id.to_owned())
        .on_open(draw.open(thread_id));
    if let Some(parent) = &card.started_by_thread {
        kit = kit.on_open_started_by(draw.open(parent));
    }
    if let Some(one) = &card.object {
        kit = kit.object(object(&base, one));
    }
    if let Some(one) = &card.foot {
        kit = kit.foot(foot(&base, one));
    }
    if !card.next.is_empty() {
        kit = kit.next(
            card.next
                .iter()
                .enumerate()
                .map(|(at, one)| next(draw, &base, task_id, at, one)),
        );
    }
    if let Some(one) = &card.corner {
        kit = kit.corner(corner(draw, &base, task_id, one));
    }
    kit
}

/// A call no task on the board waits on, on the kit's `CallCard`.
fn call_card(draw: &Draw, call: &BoardCall, one: &CallCard) -> AnyElement {
    let says = (
        one.clone(),
        (call.thread_id.clone(), draw.is_current(&call.thread_id)),
        call.task_id.clone(),
    );
    let (draw, one) = (draw.clone(), one.clone());
    let (id, thread_id, task_id) = (
        call.id.clone(),
        call.thread_id.clone(),
        call.task_id.clone().unwrap_or_default(),
    );
    kept(format!("kept-call-{id}"), says, move || {
        call_card_kit(&draw, &id, &thread_id, &task_id, &one)
    })
}

fn call_card_kit(
    draw: &Draw,
    id: &str,
    thread_id: &str,
    task_id: &str,
    one: &CallCard,
) -> KitCallCard {
    let base = format!("call-{id}");
    let mut kit = KitCallCard::new(
        ElementId::from(SharedString::from(base.clone())),
        CallCardProps {
            kind: one.kind.clone().into(),
            title: one.title.clone().into(),
            because: one.because.clone().map(SharedString::from),
            problem: one.problem.clone().map(SharedString::from),
            options: one
                .options
                .iter()
                .cloned()
                .map(SharedString::from)
                .collect(),
            holds: Vec::new(),
            from: Some(one.from.clone().into()),
            at: Some(SharedString::from(one.at.clone())),
            current: draw.is_current(thread_id),
            text: CallCardWords {
                decide: one.decide.clone().map(SharedString::from),
                holds: None,
            },
        },
    )
    .on_open(draw.open(thread_id));
    if !one.next.is_empty() {
        let mut steps = NextSteps::new();
        for (at, step) in one.next.iter().enumerate() {
            steps = steps.child(next(draw, &base, task_id, at, step));
        }
        kit = kit.next(steps);
    }
    kit
}

// ---------------------------------------------------------------------------------------------------------------------
// The rows of Up next.

/// What a row of Up next is drawn from, owned: the line draws its rows as they are dragged, long after `board` returns.
struct Rows {
    draw: Draw,
    tasks: HashMap<String, Task>,
    /// Which wait for an agent's place, and which are paused for a limit or the connection.
    waiting: HashSet<String>,
    paused: HashSet<String>,
    held: HashSet<String>,
    /// Agents by id, as the board names them.
    names: HashMap<String, String>,
    now: String,
    team: Option<Teams>,
}

/// How many whole seconds until a time, never less than none.
fn seconds_until(at: &str, now: &str) -> f64 {
    let (at, now) = (stamp(at), stamp(now));
    (((at.as_millisecond() - now.as_millisecond()) as f64) / 1000.0)
        .ceil()
        .max(0.0)
}

impl Rows {
    fn name(&self, id: &str) -> String {
        self.names.get(id).cloned().unwrap_or_else(|| id.to_owned())
    }

    /// All that one row of Up next at its place is drawn from: what it waits for, and what it continues with.
    fn says(&self, work: &Task, index: usize) -> RowSays {
        let t = text();
        let starts_at = work
            .plan
            .as_ref()
            .and_then(|plan| plan.starts_at.as_deref());
        let kind = kind_word_of(work);
        let waits = self.waiting.contains(&work.task_id);
        let paused = self.paused.contains(&work.task_id);
        // Under way, it goes on with its step: a change's, as its card in Running would say it; a plain task or a review
        // just goes on. Not one that waits for its checkout: nothing of it has begun (ADR-091).
        let goes_on =
            (waits && work.in_line != Some(true)) || (paused && work.waits_for_checkout.is_none());
        let held = waits && self.held.contains(&work.task_id);
        let at = |iso: &str| clock(iso, stamp(&self.now));
        // Held back, a row that goes on says its place, as one in line does: its busy agents' count, under the number,
        // would read as room to spare.
        let reason = if waits {
            match &work.queued {
                None => t.starts_in(0.0),
                Some(queued) => match &queued.worker {
                    Some(worker) => worker_wait_words(worker, Some((queued.busy, queued.at_once))),
                    None if work.in_line == Some(true) || held => in_line_words((index + 1) as f64),
                    None => busy_words(queued),
                },
            }
        } else if paused {
            match (&work.waits_for_checkout, &work.waits, &work.reconnects) {
                (Some(wait), _, _) => crate::shared::tasks::local::after(wait),
                (None, Some(waits), _) => waits_words(
                    &self.name(&waits.agent_id),
                    &at(&waits.until),
                    None,
                    waits.left.map(|left| left.get()),
                ),
                (None, None, Some(held)) => reconnects_words(held, at),
                (None, None, None) => t.starts_in(0.0),
            }
        } else {
            match starts_at {
                None => t.held.to_owned(),
                Some(starts_at) => t.starts_in(seconds_until(starts_at, &self.now)),
            }
        };
        // A plan that waits for other tasks says what for, in place of its countdown: "Starts when Pairing merges"; and
        // that it waits on the person once one of them was abandoned, or it is held.
        let after = if waits || paused {
            None
        } else {
            blocker_words(Blocked {
                phase: Some(work.phase),
                waits_for: work.waits_for.as_deref(),
            })
        };
        let wait = if after.is_some() {
            if abandoned_blocker(Blocked {
                phase: Some(work.phase),
                waits_for: work.waits_for.as_deref(),
            })
            .is_some()
                || starts_at.is_none()
            {
                Wait::You
            } else {
                Wait::After
            }
        } else if waits || paused || starts_at.is_some() {
            Wait::Workers
        } else {
            Wait::You
        };
        let props = NextRowProps {
            place: (index + 1) as u32,
            task: work.slug.clone().into(),
            kind: kind.map(SharedString::from),
            continues: goes_on.then(|| {
                if work.kind == althar_contract::TaskKind::Change {
                    step_word_of(work).into()
                } else {
                    SharedString::default()
                }
            }),
            title: self.draw.title(work),
            wait,
            reason: after.unwrap_or(reason).into(),
            current: self.draw.is_current(&work.thread_id),
        };
        let team = self.team.as_ref().map(|teams| Team {
            line: teams.lines.get(&work.task_id).cloned(),
            starting: (work.plan.as_ref()).is_some_and(|plan| teams.starting.contains(&plan.id)),
        });
        (work.clone(), props, team, held)
    }

    fn row(&self, work: &Task, index: usize) -> AnyElement {
        let says = self.says(work, index);
        let (work, props, team, held) = says.clone();
        let kept_as = format!("kept-next-{}", work.task_id);
        let row = Row {
            draw: self.draw.clone(),
            work,
            props,
            team,
            held,
        };
        kept(kept_as, says, move || row.kit())
    }
}

/// What a row of Up next offers of its plan's team.
#[derive(Clone, PartialEq)]
struct Team {
    line: Option<String>,
    /// Its plan is starting or being held: it offers neither until it has.
    starting: bool,
}

/// What a row says, with whether it is held back ([`Row`]).
type RowSays = (Task, NextRowProps, Option<Team>, bool);

/// One row of Up next, as it is drawn: with what it says alone, as it is kept while the rest of the line changes.
struct Row {
    draw: Draw,
    work: Task,
    props: NextRowProps,
    team: Option<Team>,
    /// Held back for now, it can be started anyway.
    held: bool,
}

impl Row {
    fn kit(&self) -> AnyElement {
        let t = text();
        let work = &self.work;
        let base = format!("row-{}", work.task_id);
        let mut row = NextRow::new(
            ElementId::from(SharedString::from(base.clone())),
            self.props.clone(),
        )
        // A card names its task by its title alone: its slug says the same again, in code.
        .task_words(|_| String::new())
        .on_open(self.draw.open(&work.thread_id));
        if let Some(parent) = &work.started_by {
            row = row.foot(started_by(
                &ElementId::from(SharedString::from(base.clone())),
                parent.title.clone().into(),
                Some(Rc::new(self.draw.open(&parent.thread_id))),
            ));
        }
        row = self.team(row, work, &base);
        // Held back, it starts now as the person's own start, whatever is free: in its line's place, as Start is for a
        // plan.
        if self.held {
            row = self
                .team(row, work, &base)
                .start_words(t.start_anyway)
                .on_start(self.draw.tell(BoardIntent::StartAnyway {
                    task_id: work.task_id.clone(),
                }));
        } else {
            row = self.team(row, work, &base);
        }
        row.into_any_element()
    }

    /// A plan that hasn't begun starts, is held, or changes who does it, from its row; one starting or holding offers
    /// neither until it has.
    fn team(&self, mut row: NextRow, work: &BoardTask, base: &str) -> NextRow {
        let (Some(team), Some(plan), Some(change)) =
            (&self.team, work.plan.as_ref(), team_change_of(work))
        else {
            return row;
        };
        let free = !team.starting;
        let start = (change == How::Starts && free).then(|| BoardIntent::StartPlan {
            plan_id: plan.id.clone(),
        });
        let hold = (can_hold(work) && free).then(|| BoardIntent::HoldPlan {
            plan_id: plan.id.clone(),
        });
        if let Some(hold) = &hold {
            row = row.on_hold(self.draw.tell(hold.clone()));
        }
        // A task that has begun changes its team from its own menu, not from its row; a Local task that waits for its
        // checkout only holds.
        if change == How::Begun {
            return row;
        }
        if let Some(start) = &start {
            row = row.on_start(self.draw.tell(start.clone()));
        }
        let task_id = work.task_id.clone();
        let does = |intent: BoardIntent| {
            Box::new(self.draw.tell(intent)) as Box<dyn Fn(&mut Window, &mut App)>
        };
        row.menu(team_menu(
            base,
            RowTeam {
                line: team.line.clone(),
                start: start.map(does),
                hold: hold.map(does),
                change: does(BoardIntent::ChangeTeam {
                    task_id: task_id.clone(),
                }),
                abandon: Some(does(BoardIntent::AskAbandon { task_id })),
            },
        ))
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The lanes.

fn kit_folds(folds: &BoardFolds) -> KitFolds {
    let lanes = |names: &[String]| {
        BoardLane::ALL
            .into_iter()
            .filter(|lane| names.iter().any(|name| name == lane.as_str()))
            .collect()
    };
    KitFolds {
        collapsed: lanes(&folds.collapsed),
        opened: lanes(&folds.opened),
    }
}

fn window_folds(folds: &KitFolds) -> BoardFolds {
    let names = |lanes: &[BoardLane]| lanes.iter().map(|lane| lane.as_str().to_owned()).collect();
    BoardFolds {
        collapsed: names(&folds.collapsed),
        opened: names(&folds.opened),
    }
}

fn divider(words: impl Into<SharedString>, end: Option<AnyElement>, whole: bool) -> AnyElement {
    board_divider(El::new().text(words), end, whole).into_any_element()
}

fn problem(key: &str, words: &str) -> AnyElement {
    // styles: Board.module.css once compiled (`.failure`: 16px above, git's lines kept as lines).
    div()
        .mt(px(16.))
        .child(Problem::new(id_of("problem", key), words.to_owned()).size(ProblemSize::Default))
        .into_any_element()
}

fn up_next(shown: &BoardShown<'_>, draw: &Draw) -> BoardColumn {
    let lanes = shown.lanes;
    let t = text();
    let (continuing, free, paused) = (lanes.continuing, lanes.free, lanes.paused);
    // What waits for an agent's place, what continues and the line in the one order places are given in; then the plans.
    let waiting_rows: Vec<&Task> = lanes.next.iter().take(continuing + free).collect();
    // Of those, the ones held back for now: they would be at work with the person's number, but memory or the CPU lets
    // fewer work. They are the first in line.
    let held_rows: Vec<&Task> = waiting_rows
        .iter()
        .copied()
        .filter(|work| {
            work.queued
                .as_ref()
                .is_some_and(|queued| queued.held.is_some())
        })
        .collect();
    let held_by = held_rows.first().and_then(|work| work.queued.as_ref());
    let plan_end = lanes.next.len().saturating_sub(paused);
    let plan_rows: Vec<&Task> = lanes
        .next
        .iter()
        .skip(continuing + free)
        .take(plan_end.saturating_sub(continuing + free))
        .collect();
    // What is paused for a limit or the connection, and, under a divider of its own, what waits for its checkout.
    let paused_rows: Vec<&Task> = lanes.next.iter().skip(plan_end).collect();
    let ids = |rows: &[&Task]| -> HashSet<String> {
        rows.iter().map(|work| work.task_id.clone()).collect()
    };
    let mut names = HashMap::new();
    for work in &lanes.next {
        if let Some(waits) = &work.waits {
            names.insert(
                waits.agent_id.clone(),
                (shown.agent_name)(Some(&waits.agent_id)),
            );
        }
    }
    let rows = Rc::new(Rows {
        draw: draw.clone(),
        tasks: lanes
            .next
            .iter()
            .map(|work| (work.task_id.clone(), work.clone()))
            .collect(),
        waiting: ids(&waiting_rows),
        paused: ids(&paused_rows),
        held: ids(&held_rows),
        names,
        now: shown.now.to_owned(),
        team: shown.team.clone(),
    });
    let nothing = lanes.next.is_empty() && lanes.stopped.is_empty();
    let mut column = BoardColumn::new("lane-next", BoardLane::Next, lanes.up_next as u32)
        .scroller(shown.scrolls.next.clone())
        .filled(!nothing);
    // Chats on Scratch, off the lanes: one chip, opened in place, by their latest exchange; Clear settles one. It heads Up
    // next whether anything waits there or not; with none, nothing does, nor takes its gap.
    if !lanes.scratch.is_empty() {
        column = column.lead(scratch(shown, draw));
    }
    if nothing {
        let empty = t.up_next_empty;
        column = column.empty_parts(board_empty(
            empty.title.into(),
            Some(empty.how.into()),
            shown.can_talk.then(|| {
                let tell = draw.tell(BoardIntent::Talk);
                LinkButton::new("board-talk", empty.talk)
                    .on_click(move |_, window, cx| tell(window, cx))
                    .into_any_element()
            }),
        ));
    }
    let mut children: Vec<AnyElement> = Vec::new();
    if let Some(failed) = shown.line_failed {
        children.push(problem("line", failed));
    }
    if let Some(failed) = shown.abandon_failed {
        children.push(problem("abandon", failed));
    }
    if lanes.reordered && waiting_rows.len() > 1 {
        let tell = draw.tell(BoardIntent::OldestFirst);
        children.push(divider(
            t.your_order,
            Some(
                LinkButton::new("board-oldest-first", t.oldest_first)
                    .on_click(move |_, window, cx| tell(window, cx))
                    .into_any_element(),
            ),
            false,
        ));
    }
    if let Some(held_by) = held_by
        && let Some(held) = &held_by.held
    {
        let why = match held {
            althar_contract::PlacesWhy::Memory => AgentsWhy::Memory,
            althar_contract::PlacesWhy::Cpu => AgentsWhy::Cpu,
        };
        let at_once = at_once_words(held_by);
        let end = if shown.can_see_places {
            let tell = draw.tell(BoardIntent::Places);
            LinkButton::new("board-places", at_once)
                .on_click(move |_, window, cx| tell(window, cx))
                .into_any_element()
        } else {
            div().child(at_once).into_any_element()
        };
        // Why, at length, as the person points at it (`title`).
        let said = held_back_words(why);
        let label = match held_why_words(held_by, Some(shown.place)) {
            None => El::new().text(said),
            Some(whole) => El::new().element(Tooltip::new(
                "board-held-why",
                div().child(said).into_any_element(),
                whole,
            )),
        };
        children.push(board_divider(label, Some(end), true).into_any_element());
    }
    if waiting_rows.len() + plan_rows.len() > 0 {
        children.push(next_line(
            draw,
            &rows,
            &waiting_rows,
            &plan_rows,
            &held_rows,
            shown.scrolls.next.clone(),
        ));
    }
    // Cards apart, as the lane's others are; a list rules rows, not cards.
    for work in lanes
        .stopped
        .iter()
        .filter(|work| !is_folded(work.stopped.as_ref()))
    {
        children.push(card(
            draw,
            &work.task_id,
            &work.task_id,
            &work.thread_id,
            &stopped_card_of(work, shown.now, Some(shown.acting)),
        ));
    }
    // Its work gone on in another task: settled in all but name, a quiet row, Resume there on hover.
    let folded: Vec<AnyElement> = lanes
        .stopped
        .iter()
        .filter(|work| is_folded(work.stopped.as_ref()))
        .map(|work| {
            moves(
                draw,
                &work.task_id,
                opens(&work.thread_id, folded_row(shown, draw, work)),
            )
        })
        .collect();
    if !folded.is_empty() {
        children.push(board_list(&id_of("list", "folded"), folded).into_any_element());
    }
    let halted: Vec<&Task> = paused_rows
        .iter()
        .copied()
        .filter(|work| work.waits_for_checkout.is_none())
        .collect();
    let for_local: Vec<&Task> = paused_rows
        .iter()
        .copied()
        .filter(|work| work.waits_for_checkout.is_some())
        .collect();
    for (key, group, head) in [
        ("paused", &halted, t.paused),
        ("local", &for_local, words().app.shared.local.word),
    ] {
        if group.is_empty() {
            continue;
        }
        children.push(divider(head, None, false));
        children.push(
            board_list(
                &id_of("list", key),
                group.iter().map(|work| {
                    let index = lanes
                        .next
                        .iter()
                        .position(|one| one.task_id == work.task_id)
                        .unwrap_or_default();
                    moves(
                        draw,
                        &work.task_id,
                        opens(&work.thread_id, rows.row(work, index)),
                    )
                }),
            )
            .into_any_element(),
        );
    }
    column = column.children(children);
    column
}

/// The line up next: what waits, what continues and the plans in the one order places are given in, each row movable.
fn next_line(
    draw: &Draw,
    rows: &Rc<Rows>,
    waiting_rows: &[&Task],
    plan_rows: &[&Task],
    held_rows: &[&Task],
    scroller: ScrollHandle,
) -> AnyElement {
    let t = text();
    let plan_ids: HashSet<&str> = plan_rows.iter().map(|work| work.task_id.as_str()).collect();
    let all: Vec<&Task> = waiting_rows.iter().chain(plan_rows).copied().collect();
    let props = NextLineProps {
        rows: all
            .iter()
            .map(|work| NextLineRow {
                id: work.task_id.clone().into(),
                title: draw.title(work),
                group: Some(
                    if plan_ids.contains(work.task_id.as_str()) {
                        "planned"
                    } else {
                        "waiting"
                    }
                    .into(),
                ),
            })
            .collect(),
        // While some are held back, what waits past them has a heading of its own, by place, so it stays put as rows
        // move.
        split: (!held_rows.is_empty() && held_rows.len() < waiting_rows.len()).then(|| {
            NextLineSplit {
                group: "waiting".into(),
                first: held_rows.len(),
                rest: "after".into(),
            }
        }),
    };
    let (drawn, told) = (rows.clone(), rows.clone());
    let waiting_ids: Vec<String> = waiting_rows
        .iter()
        .map(|work| work.task_id.clone())
        .collect();
    let plan_list: Vec<String> = plan_rows.iter().map(|work| work.task_id.clone()).collect();
    let mut line = NextLine::new(
        "board-next-line",
        props,
        // While a row is dragged, each says the place it would take.
        move |id, place, _, _| match drawn.tasks.get(id) {
            Some(work) => drawn.row(work, place.saturating_sub(1)),
            None => div().into_any_element(),
        },
    )
    .told_by(move |id, place| {
        (told.tasks.get(id)).map(|work| told.says(work, place.saturating_sub(1)))
    })
    .scroller(scroller)
    .lists(draw.lists.clone())
    .head("planned", move |_, _| divider(text().planned, None, false))
    .head("after", move |_, _| {
        divider(text().waits_anyway, None, false)
    });
    // A row put below plans starts them, each at its place, so the order shown is the one places are given in.
    let on_move = draw.on_move.clone();
    let (waiting_for_move, plans_for_move) = (waiting_ids.clone(), plan_list);
    line = line.on_move(move |id, to, cx| {
        let moves = super::lanes::moves_in_line(&waiting_for_move, &plans_for_move, id, to as f64);
        Some(on_move(moves, cx))
    });
    // A plan moves only where it starts: among what waits, or at the head of the plans.
    line = line.place(move |id, to, others| {
        let waits = others
            .iter()
            .filter(|one| waiting_ids.iter().any(|waiting| waiting == one.as_ref()))
            .count();
        (waiting_ids.iter().any(|waiting| waiting == id) || to <= waits).then_some(to)
    });
    let (on, cancel) = (draw.on.clone(), rows.clone());
    line = line.more(move |id| {
        let Some(work) = cancel.tasks.get(id) else {
            return Vec::new();
        };
        if work.turn_waits != Some(true) || !cancel.waiting.contains(id) {
            return Vec::new();
        }
        let (on, thread_id) = (on.clone(), work.thread_id.clone());
        vec![
            MenuItem::new(t.cancel_turn)
                .icon(IconName::Close)
                .on_select(move |_, window, cx| {
                    on(
                        BoardIntent::CancelTurn {
                            thread_id: thread_id.clone(),
                        },
                        window,
                        cx,
                    )
                }),
        ]
    });
    line.into_any_element()
}

fn scratch(shown: &BoardShown<'_>, draw: &Draw) -> AnyElement {
    let threads: HashMap<String, String> = shown
        .lanes
        .scratch
        .iter()
        .map(|chat| (chat.task_id.clone(), chat.thread_id.clone()))
        .collect();
    let now = stamp(shown.now);
    let chats = shown
        .lanes
        .scratch
        .iter()
        .map(|chat| ScratchChat {
            id: chat.task_id.clone().into(),
            title: draw.title(chat),
            said: chat.latest.as_ref().map(|latest| althar_kit_board::Said {
                by: match latest.by {
                    althar_contract::BoardTaskLatestBy::Person => SaidBy::Person,
                    althar_contract::BoardTaskLatestBy::Lead => SaidBy::Lead,
                },
                text: latest.said.clone().into(),
            }),
            at: Some(
                ago(
                    chat.latest
                        .as_ref()
                        .map_or(&chat.created_at, |latest| &latest.at),
                    now,
                )
                .into(),
            ),
            running: chat.phase == althar_contract::TaskPhase::Running,
        })
        .collect();
    let (open, clear) = (draw.on.clone(), draw.on.clone());
    let mut shelf = ScratchShelf::new(
        "board-scratch",
        ScratchShelfProps {
            chats,
            default_open: None,
        },
    )
    .called(
        |count| words().app.projects.board_view.scratch(count),
        words().app.projects.board_view.scratch_label,
    )
    .on_open(move |id, window, cx| {
        if let Some(thread_id) = threads.get(id) {
            open(
                BoardIntent::Open {
                    thread_id: thread_id.clone(),
                },
                window,
                cx,
            );
        }
    });
    // Clearing a chat off Scratch settles it, as Done does a task.
    if shown.acting.can_mark_done {
        shelf = shelf.on_clear(move |id, window, cx| {
            clear(
                BoardIntent::Card {
                    task_id: id.to_owned(),
                    press: Press::MarkDone {
                        task_id: id.to_owned(),
                    },
                },
                window,
                cx,
            )
        });
    }
    shelf.into_any_element()
}

/// A task stopped because its work went on in another: one quiet row, its title, when, and that task, which opens it;
/// Resume at its end on hover, which tells its lead to go on, as a stopped card's does.
fn folded_row(shown: &BoardShown<'_>, draw: &Draw, work: &BoardTask) -> AnyElement {
    let t = text();
    let into = work
        .stopped
        .as_ref()
        .and_then(|stopped| stopped.into.as_ref());
    let props = FoldedRowProps {
        title: draw.title(work),
        into: into
            .map(|into| into.title.clone())
            .unwrap_or_default()
            .into(),
        at: work
            .stopped
            .as_ref()
            .and_then(|stopped| stopped.at.as_deref())
            .map(|at| ago(at, stamp(shown.now)).into()),
        current: draw.is_current(&work.thread_id),
        resuming: shown.acting.sending.contains(&work.task_id),
    };
    let says = (
        props.clone(),
        work.thread_id.clone(),
        into.map(|into| into.thread_id.clone()),
        (shown.acting.can_send_back, work.conflict_unsent.is_none()),
    );
    let mut row =
        FoldedRow::new(id_of("folded", &work.task_id), props).on_open(draw.open(&work.thread_id));
    if let Some(into) = into {
        row = row.on_open_into(draw.open(&into.thread_id));
    }
    if shown.acting.can_send_back {
        row = row.on_resume(
            draw.tell(BoardIntent::Resume {
                task_id: work.task_id.clone(),
                note: if work.conflict_unsent.is_none() {
                    t.carry_on_note
                } else {
                    t.carry_on_merging_note
                }
                .to_owned(),
            }),
        );
    }
    kept(format!("kept-folded-{}", work.task_id), says, move || {
        row.clone()
    })
}

fn running_lane(shown: &BoardShown<'_>, draw: &Draw) -> BoardColumn {
    let t = text();
    let lanes = shown.lanes;
    let order = t.running_order;
    let on = draw.on.clone();
    BoardColumn::new("lane-running", BoardLane::Running, lanes.at_work as u32)
        .scroller(shown.scrolls.running.clone())
        .filled(!lanes.running.is_empty())
        .order(LaneChoice {
            label: order.label.into(),
            options: vec![
                LaneOrder {
                    value: "oldest".into(),
                    label: order.oldest.into(),
                },
                LaneOrder {
                    value: "status".into(),
                    label: order.status.into(),
                },
            ],
            value: match shown.order {
                RunningOrder::Status => "status",
                RunningOrder::Oldest => "oldest",
            }
            .into(),
            on_change: Rc::new(move |value, window, cx| {
                on(
                    BoardIntent::Order(if value.as_ref() == "status" {
                        RunningOrder::Status
                    } else {
                        RunningOrder::Oldest
                    }),
                    window,
                    cx,
                )
            }),
        })
        .children(running_in(&lanes.running, shown.order).iter().map(|work| {
            // An artifact's own chat at work: the artifact, still (ADR-104).
            if work.artifact.is_some() {
                return moves(draw, &work.task_id, artifact(shown, draw, work, None));
            }
            card(
                draw,
                &work.task_id,
                &work.task_id,
                &work.thread_id,
                &running_card_of(work, shown.now, shown.agent_name, Some(shown.acting)),
            )
        }))
}

/// The artifact's chat a call is from, where it is one's.
fn chat_of<'a>(shown: &BoardShown<'a>, call: &BoardCall) -> Option<&'a BoardTask> {
    let id = call.task_id.as_deref()?;
    (shown.tasks.iter()).find(|task| task.task_id == id && task.artifact.is_some())
}

/// Opens an artifact in its room.
fn opens_artifact(
    shown: &BoardShown<'_>,
    draw: &Draw,
    task_id: &str,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let chat = shown.tasks.iter().find(|task| task.task_id == task_id);
    let canvas = canvas_of(shown.canvases, task_id, chat);
    draw.tell(BoardIntent::OpenArtifact {
        id: canvas.map_or_else(|| task_id.to_owned(), |canvas| canvas.id.clone()),
    })
}

/// An artifact's chat asking to be allowed something: the same compact card as a task's, its title, what it asks in a
/// line, and a press to open the artifact in its room, where it is decided (`ArtifactAsk`).
fn artifact_ask(
    shown: &BoardShown<'_>,
    draw: &Draw,
    task_id: &str,
    call: &BoardCall,
) -> AnyElement {
    let one = permission_card_of(call, true, shown.now);
    card_kit(
        draw,
        &format!("{ASK}{}", call.id),
        task_id,
        &call.thread_id,
        &one,
    )
    .on_open(opens_artifact(shown, draw, task_id))
    .into_any_element()
}

/// An artifact's own chat on the board: its tile, or, before anything is drawn, the board's own card for it
/// (`ArtifactOnBoard`).
fn artifact(
    shown: &BoardShown<'_>,
    draw: &Draw,
    work: &BoardTask,
    call: Option<&BoardCall>,
) -> AnyElement {
    let open = opens_artifact(shown, draw, &work.task_id);
    let canvas = canvas_of(shown.canvases, &work.task_id, Some(work));
    let failed = call.and_then(|call| (shown.unanswered)(&call.id));
    let Some(tile) = tile_of(work, canvas, call, failed.as_deref()) else {
        // Nothing drawn yet: nothing on it moves.
        let props = BoardCardProps {
            status: Some(KitStatus::Running),
            word: words().app.projects.artifact_on_board.drawing.into(),
            artifact: true,
            title: draw.title(work),
            ..BoardCardProps::default()
        };
        return BoardCard::new(id_of("artifact", &work.task_id), props)
            .moves(work.task_id.clone())
            .on_open(open)
            .into_any_element();
    };
    let mut kit = ArtifactTile::new(
        id_of("artifact", &work.task_id),
        tile.title,
        tile.asks,
        tile.word,
    )
    .picture(canvas.and_then(|canvas| picture_of(&canvas.latest).map(Into::into)))
    .on_open(open);
    match (tile.question, call) {
        (Some(ArtifactQuestion::Words(words)), _) => {
            kit = kit.question(KitQuestion::Words(words.into()))
        }
        (Some(ArtifactQuestion::Choices(choices)), Some(call)) => {
            let (answer, task_id) = (shown.answer.clone(), work.task_id.clone());
            let (call_id, field) = (call.id.clone(), choices.field);
            kit = kit.question(KitQuestion::Choices {
                text: choices.text.into(),
                options: (choices.options.into_iter())
                    .map(|(value, label)| KitChoice {
                        value: value.into(),
                        label: label.into(),
                    })
                    .collect(),
                on_answer: Rc::new(move |value| answer(&task_id, &call_id, &field, value)),
            });
        }
        _ => {}
    }
    kit.into_any_element()
}

/// Every task the lanes draw a card of.
fn tasks_of(lanes: &Lanes) -> impl Iterator<Item = &Task> {
    (lanes.running.iter())
        .chain(lanes.waiting.iter().map(|waiting| &waiting.task))
        .chain(&lanes.issues)
        .chain(&lanes.abandoned)
        .chain(&lanes.ready)
        .chain(&lanes.stopped)
}

/// Whether a call's card offers to sign its agent in: not one the person turned off.
fn signs_in(shown: &BoardShown<'_>, call: &BoardCall) -> bool {
    let agent = call
        .stuck
        .as_ref()
        .and_then(|stuck| stuck.agent_id.as_ref());
    shown.can_sign_in && !agent.is_some_and(|agent| shown.agents_off.contains(agent))
}

/// Whether a call asks for an answer of yes or no: a permission, or a checkout; not a question or a stuck step.
fn is_ask(call: &BoardCall) -> bool {
    call.stuck.is_none() && call.kind.as_str() != "question"
}

fn yours_lane(shown: &BoardShown<'_>, draw: &Draw) -> BoardColumn {
    let lanes = shown.lanes;
    enum Ask<'a> {
        Task(&'a Waiting),
        Call(&'a BoardCall),
    }
    // Each needs-you card in when its call came: tasks waiting on a call and calls no task waits on together.
    let mut asks: Vec<(&str, Ask<'_>)> = lanes
        .waiting
        .iter()
        .map(|waiting| (waiting.call.created_at.as_str(), Ask::Task(waiting)))
        .chain(
            lanes
                .calls
                .iter()
                .map(|call| (call.created_at.as_str(), Ask::Call(call))),
        )
        .collect();
    asks.sort_by(|a, b| a.0.cmp(b.0));
    let mut children: Vec<AnyElement> = Vec::new();
    for (_, ask) in asks {
        children.push(match ask {
            // An artifact's own chat asking: the artifact, its question answered on it (ADR-104).
            Ask::Task(waiting) if waiting.task.artifact.is_some() => {
                let task_id = &waiting.task.task_id;
                let asking = match is_ask(&waiting.call) {
                    true => artifact_ask(shown, draw, task_id, &waiting.call),
                    false => artifact(shown, draw, &waiting.task, Some(&waiting.call)),
                };
                moves(draw, task_id, asking)
            }
            Ask::Call(call) if is_ask(call) && chat_of(shown, call).is_some() => {
                let task_id = call.task_id.as_deref().unwrap_or_default();
                moves(draw, task_id, artifact_ask(shown, draw, task_id, call))
            }
            Ask::Task(waiting) => card(
                draw,
                &waiting.task.task_id,
                &waiting.task.task_id,
                &waiting.task.thread_id,
                &waiting_card_of(
                    waiting,
                    shown.agent_name,
                    signs_in(shown, &waiting.call),
                    shown.now,
                ),
            ),
            Ask::Call(call) if is_ask(call) => card(
                draw,
                &format!("ask-{}", call.id),
                call.task_id.as_deref().unwrap_or_default(),
                &call.thread_id,
                &permission_card_of(call, false, shown.now),
            ),
            Ask::Call(call) => {
                let one = call_card_of(call, shown.agent_name, signs_in(shown, call), shown.now);
                moves(
                    draw,
                    &call.id,
                    opens(&call.thread_id, call_card(draw, call, &one)),
                )
            }
        });
    }
    for work in &lanes.issues {
        children.push(card(
            draw,
            &work.task_id,
            &work.task_id,
            &work.thread_id,
            &issues_card_of(work),
        ));
    }
    for work in &lanes.abandoned {
        children.push(card(
            draw,
            &work.task_id,
            &work.task_id,
            &work.thread_id,
            &abandoned_card_of(work),
        ));
    }
    for work in &lanes.ready {
        children.push(card(
            draw,
            &work.task_id,
            &work.task_id,
            &work.thread_id,
            &ready_card_of(work, Some(shown.acting)),
        ));
    }
    BoardColumn::new("lane-you", BoardLane::Yours, yours_of(lanes) as u32)
        .scroller(shown.scrolls.yours.clone())
        .children(children)
}

/// A task kept for later, as a row in Settled's place while Kept shows: what it is and when it was kept, with Done at its
/// end where it is the person's to settle (a review with a draft settles once posted).
fn kept_row(shown: &BoardShown<'_>, draw: &Draw, work: &BoardTask) -> AnyElement {
    let t = text();
    let acting = shown.acting;
    let failed = acting.failed.get(&work.task_id);
    let done = acting.can_mark_done
        && takes_done(
            work.kind.as_str(),
            ReadyTask::of(work).reviewing,
            work.nothing_built,
        );
    let props = KeptRowProps {
        title: draw.title(work),
        at: work
            .kept_at
            .as_deref()
            .map(|at| t.kept_at(&ago(at, stamp(shown.now))))
            .unwrap_or_default()
            .into(),
        current: draw.is_current(&work.thread_id),
        done_hint: done.then(|| t.done_hint.into()),
        busy: done && acting.settling.contains(&work.task_id),
        error: failed.map(|failure| failure.message.clone().into()),
    };
    let says = (props.clone(), work.thread_id.clone(), done);
    let mut row =
        KeptRow::new(id_of("kept", &work.task_id), props).on_open(draw.open(&work.thread_id));
    if done {
        row = row.on_done(draw.tell(BoardIntent::Card {
            task_id: work.task_id.clone(),
            press: Press::MarkDone {
                task_id: work.task_id.clone(),
            },
        }));
    }
    kept(format!("kept-kept-{}", work.task_id), says, move || {
        row.clone()
    })
}

fn settled_row(shown: &BoardShown<'_>, draw: &Draw, work: &BoardTask) -> AnyElement {
    let t = text();
    let change = work.change.as_ref();
    let outcome = if change
        .is_some_and(|change| change.state == althar_contract::ChangeSummaryState::Merged)
    {
        Outcome::Merged
    } else if work.state == "abandoned" {
        Outcome::Abandoned
    } else {
        Outcome::Done
    };
    let named = change.map(|change| {
        format!(
            "{} {}{}",
            change.short,
            change.prefix,
            super::cards::whole(change.number.get())
        )
    });
    // Its pull request as its host last said: open is open, whatever became of the task (an abandoned one's is left open).
    let meta = match (&named, change) {
        (Some(named), Some(change)) => Some(match change.state {
            althar_contract::ChangeSummaryState::Merged => t.merged(named),
            althar_contract::ChangeSummaryState::Closed => t.closed(named),
            _ => t.still_open(named),
        }),
        _ => work.branch.clone(),
    };
    let closing = shown.closing;
    let closes = match (&named, change, closing) {
        (Some(named), Some(change), Some(closing))
            if change.state == althar_contract::ChangeSummaryState::Open =>
        {
            Some((named.clone(), change.url.clone(), closing))
        }
        _ => None,
    };
    let props = SettledRowProps {
        outcome,
        task: work.slug.clone().into(),
        kind: kind_word_of(work).map(SharedString::from),
        title: draw.title(work),
        meta: meta.map(SharedString::from),
        at: work
            .settled_at
            .as_deref()
            .map(|at| ago(at, stamp(shown.now)))
            .unwrap_or_default()
            .into(),
        current: draw.is_current(&work.thread_id),
        action: closes.as_ref().map(|(named, _, closing)| SettledAction {
            label: t.close_change(named).into(),
            busy: closing.busy == Some(work.task_id.as_str()),
        }),
        error: closes.as_ref().and_then(|(_, _, closing)| {
            closing
                .failed
                .filter(|(task_id, _)| *task_id == work.task_id)
                .map(|(_, message)| message.to_owned().into())
        }),
    };
    let says = (
        props.clone(),
        work.thread_id.clone(),
        closes.as_ref().map(|(_, url, _)| url.clone()),
    );
    let mut row = SettledRow::new(id_of("settled", &work.task_id), props)
        // By its title alone, as a card.
        .task_words(|_| String::new())
        .on_open(draw.open(&work.thread_id));
    if let Some((_, url, _)) = closes {
        row = row.on_action(draw.tell(BoardIntent::ClosePullRequest {
            task_id: work.task_id.clone(),
            url,
        }));
    }
    kept(format!("kept-settled-{}", work.task_id), says, move || {
        row.clone()
    })
}

fn settled_lane(shown: &BoardShown<'_>, draw: &Draw) -> BoardColumn {
    let t = text();
    let lanes = shown.lanes;
    let mut column = BoardColumn::new(
        "lane-settled",
        BoardLane::Settled,
        lanes.settled_total.max(0.0) as u32,
    )
    .scroller(shown.scrolls.settled.clone())
    .filled(lanes.settled_total > 0.0 || !lanes.kept.is_empty());
    // What was kept for later, named beside Settled in its head while there is some; pressing it shows it in Settled's
    // place.
    if !lanes.kept.is_empty() {
        let on = draw.on.clone();
        column = column.shelves(LaneChoice {
            label: t.settled_or_kept.into(),
            options: vec![
                LaneShelf {
                    value: "settled".into(),
                    label: t.settled_shelf.into(),
                    count: lanes.settled_total.max(0.0) as u32,
                    icon: None,
                },
                LaneShelf {
                    value: "kept".into(),
                    label: t.kept_shelf.into(),
                    count: lanes.kept.len() as u32,
                    icon: Some(IconName::Pin),
                },
            ],
            value: match shown.shelf {
                Shelf::Settled => "settled",
                Shelf::Kept => "kept",
            }
            .into(),
            on_change: Rc::new(move |value, window, cx| {
                on(
                    BoardIntent::Shelf(if value.as_ref() == "kept" {
                        Shelf::Kept
                    } else {
                        Shelf::Settled
                    }),
                    window,
                    cx,
                )
            }),
        });
    }
    if shown.shelf == Shelf::Kept && !lanes.kept.is_empty() {
        return column.children([board_list(
            &id_of("list", "kept"),
            lanes
                .kept
                .iter()
                .map(|work| opens(&work.thread_id, kept_row(shown, draw, work))),
        )
        .into_any_element()]);
    }
    let mut children: Vec<AnyElement> = Vec::new();
    if lanes.settled.is_empty() {
        let note = el(&STYLES, "shelfNote").tag("p").text(t.nothing_settled);
        children.push(note.into_any_element());
    }
    children.push(
        board_list(
            &id_of("list", "settled"),
            lanes.settled.iter().map(|work| {
                // Moved into Settled before, or settled before this window looked: drawn there without moving or
                // coming in.
                let row = div()
                    .w_full()
                    .child(opens(&work.thread_id, settled_row(shown, draw, work)));
                (draw.lists)
                    .item(work.task_id.clone(), row)
                    // See-through, it goes over the others on the board's own ground.
                    .backdrop(colour(theme().n_2))
                    .seen(shown.arrived.arrives_quietly(&work.task_id))
                    .into_any_element()
            }),
        )
        .into_any_element(),
    );
    if shown.more_settled {
        let tell = draw.tell(BoardIntent::ShowOlder);
        children.push(
            Button::new("board-show-older", t.show_older)
                .variant(ButtonVariant::Quiet)
                .size(ButtonSize::Small)
                .on_click(move |_, window, cx| tell(window, cx))
                .into_any_element(),
        );
    }
    column.children(children)
}

/// The board: its four lanes, each collapsed to a rail where the person collapsed it or there is no room for it.
///
/// Its cards and rows move as one list does ([`list_motion`]): each slides as its place changes, and travels as it
/// changes lanes. A row moves into Settled once ([`Arrived`]).
pub fn board(
    shown: &BoardShown<'_>,
    on: On,
    on_move: OnMove,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let lists = list_motion(
        "board-motion",
        drawn_in(shown),
        MotionOptions {
            steady: true,
            revision: shown.revision,
            ..MotionOptions::default()
        },
        window,
        cx,
    );
    let draw = Draw {
        on,
        on_move,
        current: shown.current.map(str::to_owned),
        titles: shown.titles.clone(),
        landing: shown.landing.clone(),
        lists: lists.clone(),
        runs_on: Rc::new(
            tasks_of(shown.lanes)
                .filter_map(|work| {
                    let worker = (shown.worker)(work.worker_id.as_deref()?)?;
                    Some((work.task_id.clone(), worker))
                })
                .collect(),
        ),
    };
    let lanes = shown.lanes;
    let columns = [
        up_next(shown, &draw).into_any_element(),
        running_lane(shown, &draw).into_any_element(),
        yours_lane(shown, &draw).into_any_element(),
        settled_lane(shown, &draw).into_any_element(),
    ];
    // What Settled draws has moved into it: once drawn, it arrives there no more, whatever the board does next. What is
    // drawn outside it is watched: only a task that settles while watched moves in.
    let settled_shown = shown.shelf == Shelf::Settled || lanes.kept.is_empty();
    if settled_shown {
        let ids: Vec<String> = lanes
            .settled
            .iter()
            .map(|work| work.task_id.clone())
            .collect();
        shown.arrived.mark_arrived(&ids);
    }
    let watched: Vec<String> = lanes
        .scratch
        .iter()
        .chain(&lanes.next)
        .chain(&lanes.running)
        .chain(lanes.waiting.iter().map(|waiting| &waiting.task))
        .chain(&lanes.stopped)
        .chain(&lanes.ready)
        .chain(&lanes.abandoned)
        .chain(&lanes.kept)
        .map(|work| work.task_id.clone())
        .collect();
    shown.arrived.watch(&watched);
    let counts = vec![
        LaneCount {
            lane: BoardLane::Next,
            count: lanes.up_next as u32,
            filled: Some(!lanes.next.is_empty() || !lanes.stopped.is_empty()),
        },
        LaneCount {
            lane: BoardLane::Running,
            count: lanes.at_work as u32,
            filled: Some(!lanes.running.is_empty()),
        },
        LaneCount {
            lane: BoardLane::Yours,
            count: yours_of(lanes) as u32,
            filled: None,
        },
        LaneCount {
            lane: BoardLane::Settled,
            count: lanes.settled_total.max(0.0) as u32,
            filled: Some(lanes.settled_total > 0.0 || !lanes.kept.is_empty()),
        },
    ];
    let on_folds = draw.on.clone();
    let mut kit = Board::new("board", text().label, counts, columns);
    if shown.beside {
        kit = kit.narrowest(BESIDE);
    }
    let kit = (kit.folds(kit_folds(shown.folds))).on_folds_change(move |folds, window, cx| {
        on_folds(BoardIntent::Fold(window_folds(folds)), window, cx)
    });
    lists.root(kit).into_any_element()
}
