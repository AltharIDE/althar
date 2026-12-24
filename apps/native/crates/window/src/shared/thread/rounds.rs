//! A task's thread in rounds (the renderer's `shared/thread/rounds.ts`, ADR-042). A round starts with an ask: what the
//! person said, what the coordinator passed on, a review's findings, Althar asking the lead to settle a conflict. The lead
//! answers in at most three parts: what it said first, when it said it soon and before changing anything (its
//! acknowledgement); its work, what it said on the way among it; and its result, what it said last, with what its report
//! showed. While it works, what it writes now stands where its result will, and the rest shows under its work's header;
//! once it is writing after its report, that is its answer, and its work folds (ADR-099). What Althar did along the way, a
//! branch made or a loop stopped, is work too; what the person should know is a line of its own.
//!
//! The thread's items are read as blocks (`blocks`), in stretches that end at a report, so what was said after a report
//! stays after it; then each run of one agent's turns is a round.
//!
//! A review is a line of the thread: the person rarely needs what it said. The lead settling it is the round after it,
//! and folds into that line too once a later round of the lead's hands the work over again; the lead's latest handoff,
//! on the work or on settling a review, always stands open.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::LazyLock;

use althar_contract::{
    CheckLogShown, HomeEventStepResult, NoticeItemContent, NoticeItemContentLink,
    NoticeItemContentRole, NoticeItemContentSeverity, NoticeItemContentStep, ThreadItem,
};
use althar_words::{args::SetupShown, words};
use regex::Regex;

use super::blocks::{ArrivalBlock, Block, DividerBlock, Streaming, ThreadSource, blocks_of};
use super::lines::fold_lines::{Foldable, LinesBlock};
use super::model::{ToolKind, ToolState, carried_on, relayed};
use super::parts::{
    Doing, NoticePart, Part, SetupStanding, doing_of, length, millis, setup_standing,
};
use super::turn_time::{Spent, duration, spent_of, turn_of_items};
use crate::shared::items::handed::{Handed, PartHanded, handed_by};
use crate::shared::items::model::id_of;
use crate::shared::words::took_between;

/// A message, with what it handed back beside it: the documents and files its work wrote or pointed at, and its own
/// pictures.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub id: String,
    pub text: String,
    pub handed: Handed,
    /// Still being written.
    pub live: bool,
}

/// One thing in a round's work, in order: a step, what it said on the way, or what Althar did along the way. A part is a
/// tool call, a thought, a plan or a message.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum WorkStep {
    Part(Part),
    Aside { id: String, text: String },
}

impl WorkStep {
    pub fn id(&self) -> &str {
        match self {
            WorkStep::Part(part) => part.id(),
            WorkStep::Aside { id, .. } => id,
        }
    }

    /// As the renderer names the kind.
    pub fn kind(&self) -> &'static str {
        match self {
            WorkStep::Part(part) => part.kind(),
            WorkStep::Aside { .. } => "aside",
        }
    }
}

/// All the work of a round, as its one line says it.
#[derive(Clone, Debug, PartialEq)]
pub struct Work {
    pub id: String,
    pub steps: Vec<WorkStep>,
    /// How long, from its first step to its result, or until now while it runs.
    pub took: String,
    pub live: bool,
    /// What it did, counted: "edited 3 files, ran 4 commands".
    pub counts: String,
    /// While it works: what it is doing now, in one line; none while it writes.
    pub doing: Option<Doing>,
    /// Once it is over, where its time went, as the runtime kept it for its turns.
    pub spent: Option<Spent>,
}

/// A step's report, where the lead handed one in: what it built, and what it showed.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub id: String,
    pub result: HomeEventStepResult,
}

/// Pictures it showed the person, in order, where it showed them: before its result, or after it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ShownPictures {
    /// Each a `Part::Pictures`.
    pub before: Vec<Part>,
    pub after: Vec<Part>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Round {
    pub id: String,
    pub agent_id: Option<String>,
    /// The model its own turn ran on, where the runtime recorded it.
    pub model: Option<String>,
    pub at: String,
    pub ack: Option<Said>,
    pub work: Option<Work>,
    /// What it said last, once the round is over.
    pub result: Option<Said>,
    /// While it runs: what it is writing now, the last thing it did, where its result will stand.
    pub writing: Option<Said>,
    /// It is writing after its report, its answer: its work is over, and folds.
    pub answered: bool,
    /// Its report, where it handed one in.
    pub report: Option<Report>,
    /// The error its agent's turn ended with, said in the open: there's no answer to come.
    pub failed: Option<NoticePart>,
    /// What it handed back along the way, where it has no result to stand with: shown under its work.
    pub handed: Handed,
    pub shown: ShownPictures,
    /// The canvases it drew or opened, and the artifacts it started, in order (each a `Part::Canvas` or
    /// `Part::Artifact`).
    pub drawn: Vec<Part>,
    pub live: bool,
    /// Everything its lead did, in order: what a document it wrote was last changed by is read from them.
    pub parts: Vec<Part>,
}

/// Althar, saying something the person should know: a conflict, checks.
#[derive(Clone, Debug, PartialEq)]
pub struct AltharLine {
    pub id: String,
    pub text: String,
    pub tone: NoticeItemContentSeverity,
    pub links: Option<Vec<NoticeItemContentLink>>,
    /// What the line is built on, such as a host's raw answer: folded under it.
    pub details: Option<String>,
    /// The failed checks it names.
    pub logs: Option<Vec<CheckLogShown>>,
    /// A task the line is about, which it links to: its thread and its title.
    pub task: Option<(String, String)>,
}

/// A reviewer's verdict and findings, in its own voice, on the model its review ran; with the lead's round settling them,
/// where a later round of the lead's handed the work over since.
#[derive(Clone, Debug, PartialEq)]
pub struct Verdict {
    pub id: String,
    pub at: String,
    pub model: Option<String>,
    pub result: HomeEventStepResult,
    pub settle: Option<Box<Round>>,
}

#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum RoundBlock {
    /// Any block the thread has, other than a turn, a step and a divider.
    Block(Block),
    Round(Box<Round>),
    /// What the coordinator passed on to the lead: an ask, in a line of what it is and the rest.
    Relayed {
        id: String,
        title: Option<String>,
        body: String,
    },
    Althar(AltharLine),
    /// Its folder went, or came back: a line across the thread, a change of scene.
    Folder {
        id: String,
        text: String,
    },
    /// A step of the work: a change started, a stamped row of its own.
    WorkStep {
        id: String,
        step: NoticeItemContentStep,
    },
    Verdict(Box<Verdict>),
    /// The pull request the task opened or pushed to.
    Published {
        id: String,
        at: String,
        result: HomeEventStepResult,
    },
}

impl RoundBlock {
    pub fn as_round(&self) -> Option<&Round> {
        match self {
            RoundBlock::Round(round) => Some(round),
            _ => None,
        }
    }
}

impl Foldable for RoundBlock {
    fn kind(&self) -> &'static str {
        match self {
            RoundBlock::Block(block) => block.kind(),
            RoundBlock::Round(_) => "round",
            RoundBlock::Relayed { .. } => "relayed",
            RoundBlock::Althar(_) => "althar",
            RoundBlock::Folder { .. } => "folder",
            RoundBlock::WorkStep { .. } => "work_step",
            RoundBlock::Verdict(_) => "verdict",
            RoundBlock::Published { .. } => "published",
        }
    }

    fn id(&self) -> &str {
        match self {
            RoundBlock::Block(block) => block.id(),
            RoundBlock::Round(round) => &round.id,
            RoundBlock::Althar(line) => &line.id,
            RoundBlock::Verdict(verdict) => &verdict.id,
            RoundBlock::Relayed { id, .. }
            | RoundBlock::Folder { id, .. }
            | RoundBlock::WorkStep { id, .. }
            | RoundBlock::Published { id, .. } => id,
        }
    }

    fn as_arrival(&self) -> Option<&ArrivalBlock> {
        match self {
            RoundBlock::Block(Block::Arrival(arrival)) => Some(arrival),
            _ => None,
        }
    }

    fn from_lines(lines: LinesBlock) -> Self {
        RoundBlock::Block(Block::Lines(lines))
    }

    fn as_lines(&self) -> Option<&LinesBlock> {
        match self {
            RoundBlock::Block(Block::Lines(lines)) => Some(lines),
            _ => None,
        }
    }

    fn lines_mut(&mut self) -> Option<&mut LinesBlock> {
        match self {
            RoundBlock::Block(Block::Lines(lines)) => Some(lines),
            _ => None,
        }
    }
}

/// Althar's housekeeping, by its role; before roles, by what it said.
const ASIDES: [&str; 5] = [
    "on a branch of its own",
    "on branches of its own",
    "is a change now",
    "times in a row to the same end",
    "showed no sign of work",
];

#[derive(PartialEq)]
enum Role {
    Relayed,
    Aside,
    Folder,
    News,
}

fn role_of(content: &NoticeItemContent) -> Role {
    if content.role == Some(NoticeItemContentRole::Folder) {
        Role::Folder
    } else if relayed(
        &content.title,
        content.role.as_ref().map(|role| role.as_str()),
    ) {
        Role::Relayed
    } else if content.role == Some(NoticeItemContentRole::Aside)
        || (content.role.is_none() && ASIDES.iter().any(|phrase| content.title.contains(phrase)))
    {
        Role::Aside
    } else {
        Role::News
    }
}

/// A step of the work of a kind this window knows: one a newer workspace says that it doesn't is drawn as Althar's own
/// line.
fn known_step(step: &Option<NoticeItemContentStep>) -> Option<&NoticeItemContentStep> {
    step.as_ref().filter(|step| step.kind.is_known())
}

fn changes(kind: ToolKind) -> bool {
    matches!(kind, ToolKind::Edit | ToolKind::Create | ToolKind::Delete)
}

/// What a stretch of work did, counted, in the words a person uses: "edited 3 files, read 2 files, ran 4 commands".
pub fn counts_of(steps: &[WorkStep]) -> String {
    let tools: Vec<_> = steps
        .iter()
        .filter_map(|step| match step {
            WorkStep::Part(Part::Tool(tool)) => Some(tool),
            _ => None,
        })
        .collect();
    let looked = tools
        .iter()
        .filter(|tool| tool.tool_kind == ToolKind::Read && !tool.pictures.is_empty())
        .count();
    let distinct = |picked: Vec<&str>| picked.into_iter().collect::<HashSet<_>>().len();
    let read = distinct(
        tools
            .iter()
            .filter(|tool| tool.tool_kind == ToolKind::Read && tool.pictures.is_empty())
            .map(|tool| tool.target.as_str())
            .collect(),
    );
    let edited = distinct(
        tools
            .iter()
            .filter(|tool| changes(tool.tool_kind))
            .map(|tool| tool.target.as_str())
            .collect(),
    );
    let ran = tools
        .iter()
        .filter(|tool| tool.tool_kind == ToolKind::Run)
        .count();
    let skills = |reported: bool| {
        distinct(
            tools
                .iter()
                .filter(|tool| tool.state == ToolState::Done)
                .filter_map(|tool| {
                    tool.skills
                        .as_ref()
                        .filter(|skills| skills.reported == reported)
                })
                .flat_map(|skills| skills.names.iter().map(String::as_str))
                .collect(),
        )
    };
    let (loaded, read_skills) = (skills(true), skills(false));
    let said = &words().app.conversation.rounds;
    let mut counted: Vec<String> = Vec::new();
    for (count, say) in [
        (loaded, said.loaded_skills(loaded as f64)),
        (read_skills, said.read_skills(read_skills as f64)),
        (edited, said.edited(edited as f64)),
        (read, said.read(read as f64)),
        (looked, said.looked_at(looked as f64)),
        (ran, said.ran(ran as f64)),
    ] {
        if count > 0 {
            counted.push(say);
        }
    }
    let counted: Vec<&str> = counted.iter().map(String::as_str).collect();
    said.counts(&counted)
}

/// What Althar says of files, said shorter: a list of them becomes how many.
pub fn shorter(text: &str) -> String {
    static LIST: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r", in ((?:[A-Za-z0-9_./@-]+, )+[A-Za-z0-9_./@-]+)").unwrap());
    LIST.replace_all(text, |found: &regex::Captures| {
        let list = &found[1];
        format!(
            "{}{}",
            words()
                .app
                .conversation
                .rounds
                .in_files(list.split(", ").count() as f64),
            if list.ends_with('.') { "." } else { "" }
        )
    })
    .into_owned()
}

/// How soon after its round starts what the lead says first counts as its acknowledgement.
const ACK_WITHIN: f64 = 3.0 * 60_000.0;

/// What a round is made of while it is gathered: its lead, when it started, and everything it did, in order.
#[derive(Clone)]
struct Gathering {
    id: String,
    agent_id: Option<String>,
    model: Option<String>,
    at: String,
    steps: Vec<WorkStep>,
    report: Option<Report>,
    /// How many of its steps came before its report: what it said after that is its result.
    reported_after: usize,
}

/// A message or a thought with nothing in it: no words, no pictures, no files.
fn is_empty(part: &Part) -> bool {
    match part {
        Part::Message(message) => {
            message.text.trim().is_empty()
                && message.pictures.is_empty()
                && message.files.is_empty()
        }
        Part::Thought(thought) => thought.text.trim().is_empty(),
        _ => false,
    }
}

/// The round its lead's turn runs in, as it was last made: what streams on in it is put in it, and it alone is made again.
pub struct AtWork {
    gathered: Gathering,
    at: HashMap<String, String>,
    worktree: Option<String>,
}

impl AtWork {
    /// The round's id.
    pub fn id(&self) -> &str {
        &self.gathered.id
    }

    /// Puts in how far a message or a thought of it has come, which said `was`: whether that is all it changes of the
    /// thread. Not where it said nothing until now or says nothing any more, as a round holds only what a person could see;
    /// nor where the round didn't show what was heard of it, as the store was ahead.
    pub fn hear(&mut self, id: &str, was: &str, text: &str) -> bool {
        if was.trim().is_empty() || text.trim().is_empty() || length(text) < length(was) {
            return false;
        }
        let held = self
            .gathered
            .steps
            .iter_mut()
            .rev()
            .find_map(|step| match step {
                WorkStep::Part(Part::Message(message)) if message.id == id => {
                    Some(&mut message.text)
                }
                WorkStep::Part(Part::Thought(thought)) if thought.id == id => {
                    Some(&mut thought.text)
                }
                _ => None,
            });
        match held {
            Some(held) if held == was => {
                text.clone_into(held);
                true
            }
            _ => false,
        }
    }

    /// The round as of `now`.
    pub fn round(&self, now: &str) -> Round {
        // Where its time went is said once it is over.
        let spending = |_: Vec<&str>| None;
        let worktree = self.worktree.as_deref();
        round_of(&self.gathered, true, &self.at, worktree, now, &spending)
    }
}

/// A thread's blocks with the round at work as it is now, and where that stands: every other is the very one it was. None
/// where the round isn't one of them.
pub fn with_at_work(
    blocks: &[Rc<RoundBlock>],
    round: Box<Round>,
) -> Option<(usize, Vec<Rc<RoundBlock>>)> {
    let at = blocks
        .iter()
        .rposition(|block| (block.as_round()).is_some_and(|was| was.live && was.id == round.id))?;
    let mut now = blocks.to_vec();
    now[at] = Rc::new(RoundBlock::Round(round));
    Some((at, now))
}

/// A task's thread in rounds, oldest first, with what is still being written but not yet read at the end.
pub fn rounds_of(
    source: &ThreadSource,
    streaming: &Streaming,
    ago: &dyn Fn(&str) -> String,
    now: &str,
) -> Vec<RoundBlock> {
    rounds_at_work(source, streaming, ago, now).0
}

/// The same, with the round its lead is at work in, to be made again by itself as its words stream.
pub fn rounds_at_work(
    source: &ThreadSource,
    streaming: &Streaming,
    ago: &dyn Fn(&str) -> String,
    now: &str,
) -> (Vec<RoundBlock>, Option<AtWork>) {
    let items = source.items;
    let (turn_running, worktree) = (source.turn_running, source.worktree);
    let mut at: HashMap<String, String> = HashMap::new();
    for item in items {
        if let Some(common) = super::blocks::common(item) {
            at.insert(id_of(item).to_owned(), common.created_at.to_owned());
        }
    }
    for (id, streamed) in streaming {
        at.entry(id.clone()).or_insert_with(|| streamed.at.clone());
    }
    // Where a round's time went: its items' turns, as the runtime kept them.
    let turn_of = turn_of_items(items);
    let spending = |ids: Vec<&str>| -> Option<Spent> {
        let kept = source.turns?;
        spent_of(
            ids.into_iter()
                .filter_map(|id| turn_of.get(id).map(String::as_str)),
            kept,
        )
    };
    // In stretches that end at a report, so `blocks_of` never folds what was said after one into the turn before it.
    let mut stretches: Vec<&[ThreadItem]> =
        (items.split_inclusive(|item| matches!(item, ThreadItem::StepResultItem(_)))).collect();
    // After a report as after none, the last is what follows it, though nothing has.
    if (items.last()).is_none_or(|last| matches!(last, ThreadItem::StepResultItem(_))) {
        stretches.push(&[]);
    }
    // When the newest of what came before the last stretch was written: what was asked in it may have waited behind that.
    let before_last = items.len() - stretches.last().map_or(0, |last| last.len());
    let earlier = items[..before_last].iter().fold(0.0_f64, |newest, item| {
        newest.max(super::blocks::common(item).map_or(0.0, |common| millis(common.created_at)))
    });
    let earlier_at = jiff::Timestamp::from_millisecond(earlier as i64)
        .map(|at| at.strftime("%Y-%m-%dT%H:%M:%S%.3fZ").to_string())
        .unwrap_or_default();
    let mut blocks: Vec<Block> = Vec::new();
    for (index, stretch) in stretches.iter().enumerate() {
        let last = index == stretches.len() - 1;
        let each = ThreadSource {
            items: stretch,
            turn_running: turn_running && last,
            worktree,
            queue: Some(source.queue.unwrap_or(turn_running) && last),
            outputs: source.outputs,
            turn_started: if last { source.turn_started } else { None },
            // What opens the thread is answered in its first stretch, when that is all there is yet.
            opened_at: if last && index == 0 {
                source.opened_at
            } else {
                None
            },
            reading: last && source.reading,
            resending: source.resending,
            reading_locally: last && source.reading_locally,
            turn_ended: if last { source.turn_ended } else { None },
            earlier_at: (last && index > 0).then_some(earlier_at.as_str()),
            turns: source.turns,
            sendings: source.sendings,
        };
        let heard = if last {
            streaming.clone()
        } else {
            Streaming::new()
        };
        blocks.extend(blocks_of(&each, &heard, ago, now));
    }
    // What a line of Althar's says, as the notice it was.
    let notice_of = |block: &DividerBlock| -> NoticeItemContent {
        items
            .iter()
            .find_map(|item| match item {
                ThreadItem::NoticeItem(notice) if notice.id == block.id => {
                    Some(notice.content.clone())
                }
                _ => None,
            })
            .unwrap_or_else(|| {
                serde_json::from_value(serde_json::json!({
                    "source": "runtime", "severity": "info", "title": block.text, "description": null,
                }))
                .expect("a notice")
            })
    };
    // The lead's turn runs in its last round, unless its reply to what it was last asked is still waited for.
    let last_turn: isize = if blocks
        .iter()
        .any(|block| matches!(block, Block::Waiting(_)))
    {
        -1
    } else {
        blocks
            .iter()
            .rposition(|block| matches!(block, Block::Turn(_)))
            .map_or(-1, |at| at as isize)
    };
    // Nor where Althar carried the step on after it, after a restart: then the turn running is a later one that has said
    // nothing yet, and the round before it is over.
    let running = turn_running
        && !blocks[(last_turn + 1) as usize..]
            .iter()
            .any(|block| match block {
                Block::Divider(divider) => {
                    let content = notice_of(divider);
                    carried_on(content.source.as_str(), &content.title)
                }
                _ => false,
            });
    let mut out: Vec<RoundBlock> = Vec::with_capacity(blocks.len());
    let mut open: Option<Gathering> = None;
    // The round its lead's turn runs in now, by its id: it stays open for what follows the turn, as the report it hands in
    // before its answer.
    let mut live_id: Option<String> = None;
    // What Althar did between rounds goes in the next one's work.
    let mut pending: Vec<WorkStep> = Vec::new();
    let build =
        |gathered: &Gathering, live: bool| round_of(gathered, live, &at, worktree, now, &spending);
    let mut at_work: Option<Gathering> = None;
    let mut close =
        |open: &mut Option<Gathering>, live_id: &Option<String>, out: &mut Vec<RoundBlock>| {
            let Some(done) = open.take() else {
                return;
            };
            let live = Some(&done.id) == live_id.as_ref();
            out.push(RoundBlock::Round(Box::new(build(&done, live))));
            if live {
                at_work = Some(done);
            }
        };
    for (index, block) in blocks.into_iter().enumerate() {
        match block {
            Block::Turn(mut turn) => {
                // A turn that said and did nothing a person could see (an empty message, a blank thought) opens no round and
                // draws no fold: the reply that follows, as a turn of its own, is the round, on its own model and from its
                // own time. The turn at work now stays, as it may be about to say something.
                let mut parts = std::mem::take(&mut turn.parts);
                parts.retain(|part| !is_empty(part));
                if parts.is_empty() && !(running && index as isize == last_turn) {
                    continue;
                }
                if open
                    .as_ref()
                    .is_none_or(|open| open.agent_id != turn.agent_id)
                {
                    close(&mut open, &live_id, &mut out);
                    open = Some(Gathering {
                        id: turn.id.clone(),
                        agent_id: turn.agent_id.clone(),
                        model: turn.model.clone(),
                        at: turn.at.clone(),
                        steps: std::mem::take(&mut pending),
                        report: None,
                        reported_after: 0,
                    });
                }
                let gathering = open.as_mut().unwrap();
                gathering
                    .steps
                    .extend(parts.into_iter().map(WorkStep::Part));
                if running && index as isize == last_turn {
                    live_id = Some(gathering.id.clone());
                }
            }
            Block::Step(step) => {
                let result = step.result.clone();
                match result.step.as_str() {
                    "review" => {
                        close(&mut open, &live_id, &mut out);
                        out.push(RoundBlock::Verdict(Box::new(Verdict {
                            id: step.id.clone(),
                            at: step.at.clone(),
                            model: step.result.model.clone(),
                            result,
                            settle: None,
                        })));
                    }
                    "publish" => {
                        close(&mut open, &live_id, &mut out);
                        out.push(RoundBlock::Published {
                            id: step.id.clone(),
                            at: step.at.clone(),
                            result,
                        });
                    }
                    _ => {
                        if let Some(gathering) = open.as_mut() {
                            // A second report with no ask between them, as in threads from before what was passed on had its
                            // place: the first closes a round of its own, so nothing it showed is lost, and what came after
                            // it is the next round's.
                            if gathering.report.is_some() {
                                let later: Vec<WorkStep> =
                                    gathering.steps[gathering.reported_after..].to_vec();
                                let first = later.first().map(|first| first.id().to_owned());
                                let closed = Gathering {
                                    steps: gathering.steps[..gathering.reported_after].to_vec(),
                                    ..gathering.clone()
                                };
                                out.push(RoundBlock::Round(Box::new(build(&closed, false))));
                                let id = first.clone().unwrap_or_else(|| step.id.clone());
                                if Some(&gathering.id) == live_id.as_ref() {
                                    live_id = Some(id.clone());
                                }
                                *gathering = Gathering {
                                    id,
                                    agent_id: gathering.agent_id.clone(),
                                    model: gathering.model.clone(),
                                    at: match &first {
                                        None => step.at.clone(),
                                        Some(first) => {
                                            ago(at.get(first).map_or(now, String::as_str))
                                        }
                                    },
                                    steps: later,
                                    report: None,
                                    reported_after: 0,
                                };
                            }
                            gathering.report = Some(Report {
                                id: step.id.clone(),
                                result,
                            });
                            gathering.reported_after = gathering.steps.len();
                        } else {
                            out.push(RoundBlock::Round(Box::new(Round {
                                id: step.id.clone(),
                                agent_id: result.agent_id.clone(),
                                model: result.model.clone(),
                                at: step.at.clone(),
                                ack: None,
                                work: None,
                                result: None,
                                writing: None,
                                answered: false,
                                report: Some(Report {
                                    id: step.id.clone(),
                                    result,
                                }),
                                failed: None,
                                handed: handed_by(&[], worktree),
                                shown: ShownPictures::default(),
                                drawn: Vec::new(),
                                live: false,
                                parts: Vec::new(),
                            })));
                        }
                    }
                }
            }
            Block::Divider(divider) => {
                let content = notice_of(&divider);
                // A step of the work is a row of its own, between rounds.
                if let Some(step) = known_step(&content.step) {
                    close(&mut open, &live_id, &mut out);
                    out.push(RoundBlock::WorkStep {
                        id: divider.id.clone(),
                        step: step.clone(),
                    });
                    continue;
                }
                match role_of(&content) {
                    Role::Relayed => {
                        close(&mut open, &live_id, &mut out);
                        static LEAD: LazyLock<Regex> =
                            LazyLock::new(|| Regex::new(r"^From the coordinator:\s*").unwrap());
                        static NAMED: LazyLock<Regex> = LazyLock::new(|| {
                            Regex::new(r"(?s)^([^.:]{4,80}?), from the person:\s*(.*)$").unwrap()
                        });
                        let body = content
                            .description
                            .clone()
                            .unwrap_or_else(|| LEAD.replace(&divider.text, "").into_owned());
                        let named = NAMED.captures(&body);
                        out.push(RoundBlock::Relayed {
                            id: divider.id.clone(),
                            title: named.as_ref().map(|named| named[1].to_owned()),
                            body: named.map_or(body.clone(), |named| named[2].to_owned()),
                        });
                    }
                    Role::Aside => {
                        let aside = WorkStep::Aside {
                            id: divider.id.clone(),
                            text: divider.text.clone(),
                        };
                        match open.as_mut() {
                            Some(open) => open.steps.push(aside),
                            None => pending.push(aside),
                        }
                    }
                    Role::Folder => {
                        close(&mut open, &live_id, &mut out);
                        out.push(RoundBlock::Folder {
                            id: divider.id.clone(),
                            text: divider.text.clone(),
                        });
                    }
                    Role::News => {
                        close(&mut open, &live_id, &mut out);
                        out.push(RoundBlock::Althar(AltharLine {
                            id: divider.id.clone(),
                            text: shorter(&divider.text),
                            tone: if content.severity == NoticeItemContentSeverity::Info {
                                NoticeItemContentSeverity::Info
                            } else {
                                NoticeItemContentSeverity::Warning
                            },
                            links: divider.links.clone(),
                            details: divider.details.clone(),
                            logs: divider.logs.clone(),
                            task: content
                                .task
                                .as_ref()
                                .map(|task| (task.thread_id.clone(), task.title.clone())),
                        }));
                    }
                }
            }
            Block::Setup { id, setup } => {
                // Set up as it should be, it is Althar's housekeeping: with the next round's work. Under way or failed, it
                // stands alone.
                if setup_standing(&setup) == SetupStanding::Done {
                    let cloned: Option<Vec<&str>> = setup
                        .cloned
                        .as_ref()
                        .map(|cloned| cloned.iter().map(String::as_str).collect());
                    let copied: Option<Vec<&str>> = setup
                        .copied
                        .as_ref()
                        .map(|copied| copied.iter().map(String::as_str).collect());
                    let aside = WorkStep::Aside {
                        id,
                        text: words()
                            .app
                            .conversation
                            .thread_blocks
                            .setup
                            .done(&SetupShown {
                                kept: setup.kept,
                                repository: &setup.repository,
                                cloned: cloned.as_deref(),
                                copied: copied.as_deref(),
                            }),
                    };
                    match open.as_mut() {
                        Some(open) => open.steps.push(aside),
                        None => pending.push(aside),
                    }
                    continue;
                }
                close(&mut open, &live_id, &mut out);
                out.push(RoundBlock::Block(Block::Setup { id, setup }));
            }
            other => {
                close(&mut open, &live_id, &mut out);
                out.push(RoundBlock::Block(other));
            }
        }
    }
    close(&mut open, &live_id, &mut out);
    let at_work = at_work.map(|gathered| AtWork {
        gathered,
        at,
        worktree: worktree.map(str::to_owned),
    });
    (with_settled(out), at_work)
}

/// Whether a block is a round its lead reported in, on its work or on settling a review: a handoff.
fn hands_over(block: Option<&RoundBlock>) -> bool {
    matches!(block, Some(RoundBlock::Round(round))
        if round.report.as_ref().is_some_and(|report| matches!(report.result.step.as_str(), "implement" | "settle")))
}

/// Each review with the round its lead settled it in, right after it, where a later round handed the work over again:
/// the latest handoff stands open.
fn with_settled(blocks: Vec<RoundBlock>) -> Vec<RoundBlock> {
    let latest: isize = (0..blocks.len())
        .rev()
        .find(|at| hands_over(blocks.get(*at)))
        .map_or(-1, |at| at as isize);
    let mut out: Vec<RoundBlock> = Vec::with_capacity(blocks.len());
    let mut blocks = blocks.into_iter().enumerate().peekable();
    while let Some((at, block)) = blocks.next() {
        let settles = match (&block, blocks.peek()) {
            (RoundBlock::Verdict(_), Some((_, RoundBlock::Round(next)))) => {
                next.report
                    .as_ref()
                    .is_some_and(|report| report.result.step.as_str() == "settle")
                    && !next.live
                    && ((at + 1) as isize) < latest
            }
            _ => false,
        };
        if settles {
            let (_, next) = blocks.next().unwrap();
            let (RoundBlock::Verdict(mut verdict), RoundBlock::Round(round)) = (block, next) else {
                unreachable!()
            };
            verdict.settle = Some(round);
            out.push(RoundBlock::Verdict(verdict));
        } else {
            out.push(block);
        }
    }
    out
}

/// A round, from everything its lead did: its acknowledgement, its work in one line, and its result.
fn round_of(
    open: &Gathering,
    live: bool,
    at: &HashMap<String, String>,
    worktree: Option<&str>,
    now: &str,
    spending: &dyn Fn(Vec<&str>) -> Option<Spent>,
) -> Round {
    // An error its agent's turn ended with is said in the open; any other notice of its own stays in the work, as
    // Althar's do.
    let failed_at = open.steps.len().checked_sub(1).filter(|last| {
        !live
            && matches!(&open.steps[*last], WorkStep::Part(Part::Notice(notice))
                if notice.tone == NoticeItemContentSeverity::Error)
    });
    let failed = failed_at.and_then(|at| match &open.steps[at] {
        WorkStep::Part(Part::Notice(notice)) => Some(notice.clone()),
        _ => None,
    });
    // What it said after its report, by where it stands among its steps.
    let after_report: HashSet<&str> = open.steps[open.reported_after.min(open.steps.len())..]
        .iter()
        .map(WorkStep::id)
        .collect();
    // Pictures it showed the person stand open in the round, not in its work.
    let pictures: Vec<(usize, &Part)> = open
        .steps
        .iter()
        .enumerate()
        .filter_map(|(at, step)| match step {
            WorkStep::Part(part @ Part::Pictures { .. }) => Some((at, part)),
            _ => None,
        })
        .collect();
    // The canvases it drew stand open too, under its work.
    let drawn: Vec<Part> = open
        .steps
        .iter()
        .filter_map(|step| match step {
            WorkStep::Part(part @ (Part::Canvas { .. } | Part::Artifact { .. })) => {
                Some(part.clone())
            }
            _ => None,
        })
        .collect();
    let steps: Vec<WorkStep> = open
        .steps
        .iter()
        .enumerate()
        .filter_map(|(at, step)| match step {
            _ if Some(at) == failed_at => None,
            WorkStep::Part(Part::Pictures { .. } | Part::Canvas { .. } | Part::Artifact { .. }) => {
                None
            }
            WorkStep::Part(Part::Notice(notice)) => Some(WorkStep::Aside {
                id: notice.id.clone(),
                text: notice.text.clone(),
            }),
            other => Some(other.clone()),
        })
        .collect();
    let messages: Vec<&crate::shared::thread::parts::MessagePart> = steps
        .iter()
        .filter_map(|step| match step {
            WorkStep::Part(Part::Message(message)) if !message.text.trim().is_empty() => {
                Some(message)
            }
            _ => None,
        })
        .collect();
    // What it is writing now: while it runs, the message it is on.
    let writing = if live {
        messages.iter().rev().find(|message| message.live).copied()
    } else {
        None
    };
    let time = |id: &str| millis(at.get(id).map_or(now, String::as_str));
    let start = steps.first().map_or(millis(now), |first| time(first.id()));
    let position = |id: &str| steps.iter().position(|step| step.id() == id);
    let first_change = steps.iter().position(
        |step| matches!(step, WorkStep::Part(Part::Tool(tool)) if changes(tool.tool_kind)),
    );
    let reported = open.report.as_ref().map(|report| time(&report.id));
    // Its result: what it said last, once it's over, unless its report came after that, which is then the result.
    let last = if live { None } else { messages.last().copied() };
    let result =
        last.filter(|last| open.report.is_none() || after_report.contains(last.id.as_str()));
    // Its acknowledgement: what it said first, if soon, before it changed anything, with work after it (or work to come),
    // and not its result.
    let first = messages.first().copied();
    let followed = first.is_some_and(|first| {
        position(&first.id).is_some_and(|at| {
            steps[at + 1..]
                .iter()
                .any(|step| matches!(step, WorkStep::Part(Part::Tool(_) | Part::Plan { .. })))
        })
    });
    let ack = first.filter(|first| {
        Some(first.id.as_str()) != result.map(|result| result.id.as_str())
            && Some(first.id.as_str()) != writing.map(|writing| writing.id.as_str())
            && (live || followed)
            && time(&first.id) - start < ACK_WITHIN
            && first_change.is_none_or(|change| position(&first.id).is_some_and(|at| at < change))
    });
    let is_one = |step: &WorkStep, of: Option<&crate::shared::thread::parts::MessagePart>| {
        of.is_some_and(|of| of.id == step.id())
    };
    let work: Vec<WorkStep> = steps
        .iter()
        .filter(|step| !is_one(step, ack) && !is_one(step, result) && !is_one(step, writing))
        .cloned()
        .collect();
    // Writing after its report, it is answering: its work is over.
    let answered = writing
        .is_some_and(|writing| open.report.is_some() && after_report.contains(writing.id.as_str()));
    // What its work wrote or pointed at, and what it handed over in what it said on the way, stand with its result; not the
    // pictures its tools looked at.
    let files: Vec<PartHanded> = work
        .iter()
        .filter_map(|step| match step {
            WorkStep::Part(Part::Tool(tool)) if !tool.files.is_empty() => Some(PartHanded {
                id: tool.id.clone(),
                pictures: Vec::new(),
                files: tool.files.clone(),
                undone: tool.state != ToolState::Done,
                target: Some(tool.target.clone()),
            }),
            WorkStep::Part(Part::Message(message))
                if !message.pictures.is_empty() || !message.files.is_empty() =>
            {
                Some(PartHanded {
                    id: message.id.clone(),
                    pictures: message.pictures.clone(),
                    files: message.files.clone(),
                    ..PartHanded::default()
                })
            }
            _ => None,
        })
        .collect();
    let said = |message: &crate::shared::thread::parts::MessagePart, with_files: bool| {
        let mut handed = if with_files {
            files.clone()
        } else {
            Vec::new()
        };
        handed.push(PartHanded {
            id: message.id.clone(),
            pictures: message.pictures.clone(),
            files: message.files.clone(),
            ..PartHanded::default()
        });
        Said {
            id: message.id.clone(),
            text: message.text.clone(),
            live: message.live,
            handed: handed_by(&handed, worktree),
        }
    };
    let last_step = work.last();
    let until = match result {
        None => reported.unwrap_or_else(|| last_step.map_or(start, |step| time(step.id()))),
        Some(result) => time(&result.id),
    };
    let spent = if live {
        None
    } else {
        spending(open.steps.iter().map(WorkStep::id).collect())
    };
    let result_at =
        result.and_then(|result| open.steps.iter().position(|step| step.id() == result.id));
    let before: Vec<Part> = pictures
        .iter()
        .filter(|(at, _)| result_at.is_none_or(|result| *at < result))
        .map(|(_, part)| (*part).clone())
        .collect();
    let after: Vec<Part> = pictures
        .iter()
        .filter(|(at, _)| result_at.is_some_and(|result| *at > result))
        .map(|(_, part)| (*part).clone())
        .collect();
    let to_ms = |ms: f64| (!ms.is_nan()).then_some(ms as i64);
    Round {
        id: open.id.clone(),
        agent_id: open.agent_id.clone(),
        model: open.model.clone(),
        at: open.at.clone(),
        ack: ack.map(|ack| said(ack, false)),
        // At work with nothing done yet, it has a line all the same: it is at work.
        work: (!(work.is_empty() && !live)).then(|| Work {
            id: format!("work:{}", open.id),
            took: match &spent {
                None => took_between(
                    to_ms(work.first().map_or(start, |first| time(first.id()))),
                    to_ms(if live && !answered {
                        millis(now)
                    } else {
                        until
                    }),
                ),
                Some(spent) => duration(spent.work),
            },
            live,
            counts: counts_of(&work),
            doing: if live {
                let parts: Vec<Part> = work
                    .iter()
                    .filter_map(|step| match step {
                        WorkStep::Part(part) => Some(part.clone()),
                        WorkStep::Aside { .. } => None,
                    })
                    .collect();
                doing_of(&parts, writing.is_some())
            } else {
                None
            },
            spent: spent.clone(),
            steps: work.clone(),
        }),
        result: result.map(|result| said(result, true)),
        writing: writing.map(|writing| said(writing, false)),
        answered,
        report: open.report.clone(),
        failed,
        handed: handed_by(if result.is_none() { &files } else { &[] }, worktree),
        // Where it showed them: after its result where it said that first.
        shown: ShownPictures { before, after },
        drawn,
        live,
        parts: open
            .steps
            .iter()
            .enumerate()
            .filter_map(|(at, step)| match step {
                WorkStep::Part(part) if Some(at) != failed_at => Some(part.clone()),
                _ => None,
            })
            .collect(),
    }
}

/// A message's list of the screenshots shown under it, a table of their names ("| A1 | The first message lands… |"),
/// says again what their captions say: it goes, with the line that brings it in. Other tables stay.
pub fn without_shot_list(text: &str, names: &HashSet<String>) -> String {
    if names.is_empty() || !text.contains('|') {
        return text.to_owned();
    }
    static NAMED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Z]\d+$").unwrap());
    static BRINGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)screenshot|shots").unwrap());
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out: Vec<&str> = Vec::new();
    let mut at = 0;
    let blank = |out: &mut Vec<&str>| {
        while out.last().is_some_and(|last| last.trim().is_empty()) {
            out.pop();
        }
    };
    while at < lines.len() {
        let line = lines[at];
        if !line.trim_start().starts_with('|') {
            out.push(line);
            at += 1;
            continue;
        }
        let mut end = at;
        while end < lines.len() && lines[end].trim_start().starts_with('|') {
            end += 1;
        }
        let firsts: Vec<&str> = lines[(at + 2).min(end)..end]
            .iter()
            .map(|row| row.split('|').nth(1).map_or("", str::trim))
            .collect();
        let named = firsts
            .iter()
            .filter(|cell| names.contains(**cell) || NAMED.is_match(cell))
            .count();
        if !firsts.is_empty() && named as f64 / firsts.len() as f64 > 0.6 {
            blank(&mut out);
            let before = out.last().copied().unwrap_or("");
            if BRINGS.is_match(before) || before.trim().ends_with(':') {
                out.pop();
            }
            // The blank line after the table keeps what came before apart from what follows.
            blank(&mut out);
        } else {
            out.extend(&lines[at..end]);
        }
        at = end;
    }
    out.join("\n")
}
