//! What each card of the board says (`features/board/BoardView.tsx`'s card makers), as plain data: the kit's `Card` props
//! with each React node it puts in `object`, `foot`, `next` and `corner` an enum of exactly what the renderer puts there,
//! carrying the words it shows and what a press on it means (`Press`), never a closure. The view draws each on the kit's
//! parts; nothing here knows GPUI or the kit.
//!
//! This file holds what the cards share: the data they are made of, a task's track and kind, and the sentence across
//! several changes. `running` is the cards of work under way and stopped, `ready` those of work to accept, `calls` those
//! of what waits on a call of the person's.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use althar_contract::{
    BoardTask, BoardTaskChangeMark, BoardTaskChangeMarkStands, ChangeSummary, ReviewBrief, TaskKind,
};
use althar_words::types::AppProjectsBoardView;
use althar_words::words;
use jiff::Timestamp;

use super::work_actions::{Action, ActionFailure};
use crate::shared::items::images::picture_url;
use crate::shared::tasks::standing::{Icon, Tone};
use crate::shared::tasks::{TaskStatus, after_steps, is_automated_step, step_names};
use crate::shared::words::{Brand, product_brand, product_name};

pub mod calls;
pub mod ready;
pub mod running;

pub use calls::{
    abandoned_card_of, call_card_of, issues_card_of, permission_card_of, waiting_card_of,
};
pub use ready::ready_card_of;
pub use running::{running_card_of, running_in, stopped_card_of};

/// How many of what a task handed back show on its card: a row of pictures, or a few files.
const HANDED_SHOWN: usize = 3;

/// The words of a card (`text`): the board view's, and where a status says itself, the kit's.
pub fn text() -> AppProjectsBoardView {
    words().app.projects.board_view
}

/// A status in its word (`text.status`).
pub fn status_word(status: TaskStatus) -> &'static str {
    let t = words().kit.foundations.task_status;
    match status {
        TaskStatus::Running => t.running,
        TaskStatus::Yours => t.you,
        TaskStatus::Done => t.done,
        TaskStatus::Paused => t.paused,
        TaskStatus::Queued => t.queued,
        TaskStatus::Stopped => t.stopped,
    }
}

/// Why a stopped task's lead stopped, in a card's words, where something says (`text.stoppedBy`).
pub fn stopped_by() -> althar_words::types::AppSharedStepsStoppedBy {
    words().app.shared.steps.stopped_by
}

/// What a task's kind makes.
// kit: board/BoardCard once the kit is the model's to name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Change,
    Review,
    Plain,
}

/// A change's mark at a card's foot, in the colour of what it means.
// kit: board/BoardCard once the kit is the model's to name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkTone {
    /// Ready and waiting on the person.
    Signal,
    /// Its checks running.
    Live,
    Danger,
    Ok,
    /// Not shipped: a draft, or closed.
    Still,
}

/// One of a card's several changes, by its mark.
// kit: board/BoardCard once the kit is the model's to name.
#[derive(Clone, Debug, PartialEq)]
pub struct ChangeMark {
    /// The change's name, said to a screen reader and on hover.
    pub name: String,
    /// Where it stands, in words: Lane heights: checks failing.
    pub says: String,
    pub tone: MarkTone,
}

/// Where a task stands with one step of its track.
// kit: primitives/StepTrack once the kit is the model's to name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackState {
    Done,
    Now,
    Seen,
    Next,
}

/// One step: its name and where the task stands with it.
// kit: primitives/StepTrack once the kit is the model's to name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackItem {
    pub label: String,
    pub state: TrackState,
}

/// The worker a card's task runs on, where it isn't the workspace; the view fills it from the workspace's workers.
// kit: board/BoardCard once the kit is the model's to name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunsOn {
    pub name: String,
    pub offline: bool,
}

/// Where a card's merge stands, where its strip is Merge.
// kit: primitives/MergeFeel once the kit is the model's to name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MergeFeel {
    Ready,
    Merging,
    Queued,
}

/// What a press on a card means; the view makes the call (`WorkActions`) it names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Press {
    /// Merges the pull request at the head the card showed (`merge(taskId, head, url, bypassQueue)`); `bypass` merges
    /// past its queue.
    Merge {
        task_id: String,
        head: String,
        url: String,
        bypass: bool,
    },
    /// Pushes the commits up to the head the card showed (`push(taskId, head, url)`).
    Push {
        task_id: String,
        head: String,
        url: String,
    },
    Ship {
        task_id: String,
    },
    FixAfterMerge {
        task_id: String,
    },
    LeaveAfterMerge {
        task_id: String,
    },
    /// Asks the lead to resolve the conflict anyway.
    ResolveNow {
        task_id: String,
    },
    /// Tells the lead to go on, with `note` (`sendBack(task, note, true)`).
    SendBack {
        task_id: String,
        note: String,
    },
    /// Signs the agent in again (Settings, at its sign-in).
    SignIn {
        agent_id: String,
    },
    MarkDone {
        task_id: String,
    },
    Keep {
        task_id: String,
    },
}

/// A card's one fact's glyph.
// kit: foundations/IconName once the kit is the model's to name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FactIcon {
    Branch,
    Up,
    Close,
    Stop,
    Check,
    Pr,
}

impl From<Icon> for FactIcon {
    fn from(icon: Icon) -> FactIcon {
        match icon {
            Icon::Branch => FactIcon::Branch,
            Icon::Up => FactIcon::Up,
            Icon::Close => FactIcon::Close,
            Icon::Stop => FactIcon::Stop,
            Icon::Check => FactIcon::Check,
        }
    }
}

/// One fact (`<Fact>`): its glyph, its tone, its words; `alert` says it to a screen reader as it comes (`role="alert"`).
// kit: board/BoardCard once the kit is the model's to name.
#[derive(Clone, Debug, PartialEq)]
pub struct Fact {
    pub icon: Option<FactIcon>,
    pub tone: Tone,
    pub words: String,
    pub alert: bool,
}

impl Fact {
    pub fn new(tone: Tone, words: impl Into<String>) -> Fact {
        Fact {
            icon: None,
            tone,
            words: words.into(),
            alert: false,
        }
    }

    pub fn with(icon: FactIcon, tone: Tone, words: impl Into<String>) -> Fact {
        Fact {
            icon: Some(icon),
            ..Fact::new(tone, words)
        }
    }
}

/// What a card says at its foot.
#[derive(Clone, Debug, PartialEq)]
pub enum Foot {
    /// One `<Fact>` alone.
    Fact(Fact),
    /// A `<FactLine>`: its facts, side by side.
    FactLine(Vec<Fact>),
    /// What a review found (`<Findings>`): how many, in ink, then what they come to, quieter.
    Findings { count: i64, detail: Option<String> },
}

/// A code host's mark and name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Host {
    pub name: &'static str,
    pub brand: Brand,
}

/// How big a change is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub add: f64,
    pub del: f64,
}

/// A pull request as its chip shows it (`<PullChip>`): its host's mark, its repository's own name, its number in the
/// host's words (`prefix`), and its size. A review's reads someone else's: `by` says whose, and it has no repository or
/// prefix.
#[derive(Clone, Debug, PartialEq)]
pub struct Pull {
    pub host: Host,
    pub repo: Option<String>,
    pub number: i64,
    pub prefix: Option<String>,
    pub by: Option<String>,
    /// None where its host doesn't count lines: no size, rather than +0 −0.
    pub size: Option<Size>,
}

/// A branch with its size (`<BranchChip>`).
#[derive(Clone, Debug, PartialEq)]
pub struct Branch {
    pub name: String,
    pub size: Option<Size>,
}

/// A picture a task handed back, small (`<Thumbs>`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thumb {
    pub id: String,
    pub src: String,
    pub name: String,
}

/// A file a task handed back (`<FileChips>`).
#[derive(Clone, Debug, PartialEq)]
pub struct FileChip {
    pub path: String,
    pub add: Option<f64>,
}

/// The card in the card: what the task makes, at a glance.
#[derive(Clone, Debug, PartialEq)]
pub enum Object {
    Pull(Pull),
    Branch(Branch),
    Thumbs(Vec<Thumb>),
    FileChips(Vec<FileChip>),
    /// Several side by side (`<div className={s.chips}>`): what it handed back, then its branch or pull request; or its
    /// pull request, then the branch of what is in none.
    Chips(Vec<Object>),
}

/// What a card offers to do without opening its task.
#[derive(Clone, Debug, PartialEq)]
pub enum Next {
    /// `<MergeButton strip>`: Accept and merge; `bypass` is the same past its queue, where its host allows it.
    Merge {
        words: String,
        /// What a screen reader hears of it.
        label: String,
        busy: bool,
        press: Press,
        bypass: Option<Press>,
    },
    /// `<NextStep>`: one step in the strip. Without a `press` it is words, a link: the card opens its task, where it is
    /// done. `doing` says it while `busy`; `signal` is the violet one.
    Step {
        words: String,
        signal: bool,
        busy: bool,
        doing: Option<String>,
        label: Option<String>,
        press: Option<Press>,
    },
}

impl Next {
    /// A step of words only: the card opens its task.
    pub fn open(words: impl Into<String>) -> Next {
        Next::Step {
            words: words.into(),
            signal: false,
            busy: false,
            doing: None,
            label: None,
            press: None,
        }
    }
}

/// What can be done to a card, in its top corner, shown as it is hovered or has the focus.
#[derive(Clone, Debug, PartialEq)]
pub enum Corner {
    /// `<SettleWays>`: Done and Keep for later, each with its hint, where it is offered; `busy` while it is settled.
    SettleWays {
        done: Option<(Press, String)>,
        keep: Option<(Press, String)>,
        busy: bool,
    },
}

/// A task's card on the board, as the kit's `BoardCard` takes it: its props, and the slots as data.
// kit: board/BoardCard once the kit is the model's to name.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Card {
    /// Where it stands: running, in cobalt; needing you, in violet; or still.
    pub status: Option<TaskStatus>,
    /// Where it stands, in a word or two, as the caller says it: Implement, Ready to accept, Permission.
    pub word: String,
    /// What it makes: a change or a review says so; a plain task says nothing.
    pub kind: Option<Kind>,
    /// It works in the person's own checkout, Local, said with its kind's word.
    pub local: bool,
    /// It is an artifact's own chat: said with the artifact's glyph, in its kind's place.
    pub artifact: bool,
    /// How long, or since when: 9m.
    pub at: Option<String>,
    pub title: String,
    /// Under the title, where the word isn't enough to say why it needs you.
    pub why: Option<String>,
    /// `why` on one line, cut at its end where the card is narrow: a permission's.
    pub why_one_line: bool,
    /// A command it asks to run, said after `why` on the same one line, short: its first command.
    pub command: Option<String>,
    /// The command whole, for hover and the chip that holds it.
    pub command_whole: Option<String>,
    /// What went wrong, where something did: said as a problem, in place of `why`.
    pub problem: Option<String>,
    /// Its steps, where it has some worth seeing.
    pub track: Vec<TrackItem>,
    /// The automation whose run it is, by its name.
    pub from: Option<String>,
    /// The task whose lead started it, by its title.
    pub started_by: Option<String>,
    /// That task's thread, which its title in the line opens (`onOpenStartedBy`).
    pub started_by_thread: Option<String>,
    /// The branch its work goes into, where it isn't the default.
    pub toward: Option<String>,
    /// How many changes it holds, where it holds several.
    pub changes: Option<u32>,
    /// A mark for each of its several changes, beside the count.
    pub marks: Vec<ChangeMark>,
    /// The worker its task runs on, where it isn't the workspace (the view names it, from the workspace's workers).
    pub runs_on: Option<RunsOn>,
    /// Where its merge stands, where its strip is Merge.
    pub merge: Option<MergeFeel>,
    /// Open beside the board.
    pub current: bool,
    pub object: Option<Object>,
    pub foot: Option<Foot>,
    pub next: Vec<Next>,
    pub corner: Option<Corner>,
}

static NONE: LazyLock<HashSet<String>> = LazyLock::new(HashSet::new);

/// What a ready card does without opening its task, and how it stands (`CardActions`, the hook's object as plain
/// facts): the sets are the tasks each is under way for; a `can_*` says the place offers it (its function is there).
#[derive(Clone, Copy, Debug)]
pub struct Acting<'a> {
    pub pushing: &'a HashSet<String>,
    pub merging: &'a HashSet<String>,
    /// What last failed for each task, which action it was, and why.
    pub failed: &'a HashMap<String, ActionFailure>,
    pub settling: &'a HashSet<String>,
    pub resolving: &'a HashSet<String>,
    pub sending: &'a HashSet<String>,
    pub shipping: &'a HashSet<String>,
    pub answering_after_merge: &'a HashSet<String>,
    pub can_mark_done: bool,
    pub can_keep: bool,
    pub can_resolve_now: bool,
    pub can_send_back: bool,
    pub can_ship: bool,
    pub can_fix_after_merge: bool,
    pub can_leave_after_merge: bool,
}

impl<'a> Acting<'a> {
    /// Push and merge, as every place offers them, and nothing else.
    pub fn new(
        pushing: &'a HashSet<String>,
        merging: &'a HashSet<String>,
        failed: &'a HashMap<String, ActionFailure>,
    ) -> Acting<'a> {
        Acting {
            pushing,
            merging,
            failed,
            settling: &NONE,
            resolving: &NONE,
            sending: &NONE,
            shipping: &NONE,
            answering_after_merge: &NONE,
            can_mark_done: false,
            can_keep: false,
            can_resolve_now: false,
            can_send_back: false,
            can_ship: false,
            can_fix_after_merge: false,
            can_leave_after_merge: false,
        }
    }

    /// What last failed for a task, where it was the `action`.
    pub(crate) fn failure_of(&self, task_id: &str, action: Action) -> Option<&'a str> {
        self.failed
            .get(task_id)
            .filter(|failure| failure.action == action)
            .map(|failure| failure.message.as_str())
    }
}

/// The time as the TS reads it, where it passes one in as text: one that isn't a time reads as the epoch, and the words
/// of what is said from it are empty.
pub(crate) fn stamp(now: &str) -> Timestamp {
    now.parse().unwrap_or(Timestamp::UNIX_EPOCH)
}

/// A number the contract keeps as a float, said whole.
pub(crate) fn whole(number: f64) -> String {
    if number.fract() == 0.0 && number.abs() < 1e15 {
        format!("{}", number as i64)
    } else {
        number.to_string()
    }
}

/// A task's steps as its card's track names them, the one it is on, and whether they are all done: a task whose checks
/// run, whose commits are pushing, or that is being merged, has finished its steps, so none of them is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    pub steps: Vec<String>,
    pub at: usize,
    pub done: bool,
}

pub fn track_of(task: &BoardTask) -> Track {
    let step = task.step.as_deref();
    let done = is_automated_step(step);
    let planned: Vec<_> = task
        .plan
        .iter()
        .flat_map(|plan| plan.steps.iter())
        .filter(|one| !one.skipped)
        .collect();
    if planned.is_empty() {
        return Track {
            steps: vec![text().conversation.to_owned()],
            at: 0,
            done,
        };
    }
    // Publishing, and a conflict round, come after the steps; settling a review's findings is part of the review.
    let after = step == Some("publish") || after_steps(step);
    let at = if step == Some("implement") {
        position_of(&planned, althar_contract::PlanStepKey::Implement)
    } else if step.is_none() {
        0
    } else if after {
        planned.len() - 1
    } else {
        position_of(&planned, althar_contract::PlanStepKey::Review)
    };
    // A round of work after its plan is its lead's follow-up, then its review where the plan has one.
    let steps = task
        .plan
        .iter()
        .flat_map(|plan| step_names(&plan.steps, task.follow_up == Some(true)))
        .map(str::to_owned)
        .collect();
    Track { steps, at, done }
}

fn position_of(planned: &[&althar_contract::PlanStep], key: althar_contract::PlanStepKey) -> usize {
    planned.iter().position(|one| one.key == key).unwrap_or(0)
}

/// A track from step names and where the task is: the step it is on, and the furthest it had reached.
pub(crate) fn track_items(names: &[String], at: usize, seen: usize, done: bool) -> Vec<TrackItem> {
    names
        .iter()
        .enumerate()
        .map(|(i, label)| TrackItem {
            label: label.clone(),
            state: if done || i < at {
                TrackState::Done
            } else if i == at {
                TrackState::Now
            } else if i <= seen {
                TrackState::Seen
            } else {
                TrackState::Next
            },
        })
        .collect()
}

/// A task's kind, as the card names it (their words are the same).
pub(crate) fn kind_of(task: &BoardTask) -> Kind {
    match task.kind {
        TaskKind::Change => Kind::Change,
        TaskKind::Review => Kind::Review,
        TaskKind::Plain => Kind::Plain,
    }
}

/// A kind's word on a row: Change, Review, or none for a plain task.
pub fn kind_word_of(task: &BoardTask) -> Option<String> {
    let kinds = words().kit.board.board_card.kind;
    let word = match task.kind {
        TaskKind::Change => kinds.change,
        TaskKind::Review => kinds.review,
        TaskKind::Plain => kinds.plain,
    };
    let said = if task.local == Some(true) {
        words().kit.board.board_card.local(word)
    } else {
        word.to_owned()
    };
    (!said.is_empty()).then_some(said)
}

/// Where one of several changes stands, in the card's words.
fn mark_tone(stands: BoardTaskChangeMarkStands) -> MarkTone {
    use BoardTaskChangeMarkStands as S;
    match stands {
        S::Unshipped | S::Draft | S::Closed => MarkTone::Still,
        S::Checking => MarkTone::Live,
        S::Failing => MarkTone::Danger,
        S::Ready => MarkTone::Signal,
        S::Merged => MarkTone::Ok,
    }
}

pub(crate) fn fact_tone(stands: BoardTaskChangeMarkStands) -> Tone {
    use BoardTaskChangeMarkStands as S;
    match stands {
        S::Unshipped | S::Draft | S::Ready | S::Closed => Tone::Quiet,
        S::Checking => Tone::Live,
        S::Failing => Tone::Danger,
        S::Merged => Tone::Ok,
    }
}

/// What the card's one sentence across several changes says, and where they stand.
#[derive(Clone, Debug, PartialEq)]
pub struct Several {
    pub words: String,
    pub stands: BoardTaskChangeMarkStands,
}

/// The most pressing first: what the sentence names, where its changes stand apart.
const PRESSING: [BoardTaskChangeMarkStands; 7] = {
    use BoardTaskChangeMarkStands as S;
    [
        S::Failing,
        S::Unshipped,
        S::Checking,
        S::Draft,
        S::Ready,
        S::Closed,
        S::Merged,
    ]
};

/// The card's one sentence across several changes (a task is a conversation plus parts, "The card keeps one fact"):
/// what's alike counted, "Both ready to merge", "Waiting for checks on all 3"; else the most pressing named, "Lane
/// heights: checks failing", or counted where several share it. Merged and closed ones are left out while any is still
/// open.
pub fn several_said(marks: &[BoardTaskChangeMark]) -> Option<Several> {
    use BoardTaskChangeMarkStands as S;
    let open: Vec<_> = marks
        .iter()
        .filter(|mark| !matches!(mark.stands, S::Merged | S::Closed))
        .collect();
    let counted: Vec<_> = if open.is_empty() {
        marks.iter().collect()
    } else {
        open
    };
    let (stands, alike) = PRESSING.iter().find_map(|stands| {
        let alike: Vec<_> = counted
            .iter()
            .filter(|mark| mark.stands == *stands)
            .collect();
        (!alike.is_empty()).then_some((*stands, alike))
    })?;
    let t = text();
    Some(Several {
        words: match alike.as_slice() {
            [one] => t.one_stands(&one.name, stands.as_str()),
            _ => t.several_stand(stands.as_str(), alike.len() as f64, counted.len() as f64),
        },
        stands,
    })
}

/// A card's several changes, behind a mark for each, and toward a branch other than the default, quietly at its foot
/// (ADR-093).
fn toward_of(task: &BoardTask, card: &mut Card) {
    card.toward = task.toward.clone();
    // How many changes it holds, where several (a task is a conversation plus parts), behind a mark for each.
    card.changes = task
        .change_count
        .filter(|count| *count >= 2)
        .map(|count| count as u32);
    if let Some(marks) = task.change_marks.as_ref().filter(|marks| marks.len() >= 2) {
        let t = text();
        card.marks = marks
            .iter()
            .map(|mark| ChangeMark {
                name: mark.name.clone(),
                says: t.one_stands(&mark.name, mark.stands.as_str()),
                tone: mark_tone(mark.stands),
            })
            .collect();
    }
}

/// Where it came from, at its foot: the automation whose run it is, or the task whose lead started it (ADR-097).
fn from_of(task: &BoardTask, card: &mut Card) {
    card.from = task.automation.as_ref().map(|from| from.name.clone());
    if let Some(parent) = &task.started_by {
        card.started_by = Some(parent.title.clone());
        card.started_by_thread = Some(parent.thread_id.clone());
    }
}

/// The card's own props as every kind's starts: its kind, where it works, where it goes, its title and where it came
/// from.
pub(crate) fn base_of(task: &BoardTask, status: Option<TaskStatus>) -> Card {
    let mut card = Card {
        status,
        kind: Some(kind_of(task)),
        local: task.local == Some(true),
        title: task.title.clone(),
        ..Card::default()
    };
    toward_of(task, &mut card);
    from_of(task, &mut card);
    card
}

/// A pull request as its chip shows it.
pub(crate) fn pull_chip(change: &ChangeSummary) -> Object {
    Object::Pull(Pull {
        host: Host {
            name: product_name(change.product),
            brand: product_brand(change.product),
        },
        repo: Some(
            change
                .repository
                .rsplit('/')
                .next()
                .unwrap_or(&change.repository)
                .to_owned(),
        ),
        number: change.number.get() as i64,
        prefix: Some(change.prefix.clone()),
        by: None,
        // A host that doesn't count lines shows no size, rather than +0 −0.
        size: match (change.additions, change.deletions) {
            (Some(add), Some(del)) => Some(Size {
                add: add.get(),
                del: del.get(),
            }),
            _ => None,
        },
    })
}

/// Someone else's pull request a review reads, on GitHub, where reviews are read: its number whole, and whose it is.
pub(crate) fn theirs(reviewing: &ReviewBrief) -> Object {
    Object::Pull(Pull {
        host: Host {
            name: product_name(althar_contract::Product::Github),
            brand: product_brand(althar_contract::Product::Github),
        },
        repo: None,
        number: reviewing.number,
        prefix: None,
        by: Some(reviewing.author.clone()),
        size: match (reviewing.additions, reviewing.deletions) {
            (Some(add), Some(del)) => Some(Size {
                add: add as f64,
                del: del as f64,
            }),
            _ => None,
        },
    })
}

/// A branch with nothing changed (+0 −0) says nothing, so no card shows its chip; one whose size isn't known still does.
pub(crate) fn is_empty(size: Option<Size>) -> bool {
    size.is_some_and(|size| size.add == 0.0 && size.del == 0.0)
}

/// The branch of a task, with the size of what changed in it, where it has been told.
pub(crate) fn changed_of(task: &BoardTask) -> Option<Size> {
    task.changed.as_ref().map(|changed| Size {
        add: changed.add.get(),
        del: changed.del.get(),
    })
}

/// What a task handed back, as its card shows it: a row of pictures, or else a few files; nothing where it handed back
/// none.
fn handed_of(task: &BoardTask) -> Option<Object> {
    let handed = task.handed.as_ref()?;
    let pictures: Vec<Thumb> = handed
        .pictures
        .iter()
        .enumerate()
        .filter_map(|(index, picture)| {
            let digest = picture.digest.as_ref()?;
            Some(Thumb {
                id: format!("{index}-{digest}"),
                src: picture_url(digest, true),
                name: picture
                    .name
                    .clone()
                    .unwrap_or_else(|| text().picture((index + 1) as f64)),
            })
        })
        .collect();
    if !pictures.is_empty() {
        return Some(Object::Thumbs(
            pictures.into_iter().take(HANDED_SHOWN).collect(),
        ));
    }
    (!handed.files.is_empty()).then(|| {
        Object::FileChips(
            handed
                .files
                .iter()
                .take(HANDED_SHOWN)
                .map(|file| FileChip {
                    path: file.path.clone(),
                    add: file.add.map(|add| add.get()),
                })
                .collect(),
        )
    })
}

/// A card with what its task handed back beside its branch or pull request chip, in every state and kind: never in place
/// of it.
pub(crate) fn with_handed(task: &BoardTask, mut card: Card) -> Card {
    let Some(handed) = handed_of(task) else {
        return card;
    };
    card.object = Some(match card.object.take() {
        None => handed,
        Some(object) => Object::Chips(vec![handed, object]),
    });
    card
}

/// A branch chip for a task's branch, with the size of what changed in it.
pub(crate) fn branch_chip(name: &str, size: Option<Size>) -> Object {
    Object::Branch(Branch {
        name: name.to_owned(),
        size,
    })
}
