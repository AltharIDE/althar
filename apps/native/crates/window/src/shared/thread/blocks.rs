//! A thread's items as the blocks the kit draws, in order (the renderer's `shared/thread/thread.ts`, `Block` and
//! `blocksOf`): what the person said, each turn of the agent (its messages, thoughts, tool calls and plan, grouped under
//! one name), what a step reported when it ended, a task's card and an automation's in the coordinator's thread, and the
//! lines that mark a change of scene. Text still streaming replaces the stored text of its item.
//!
//! A turn's work folds (docs/plans/mvp.md, "Work is collapsed"): its tool calls, thoughts and plan, and what it said on
//! the way, under how long it worked. Only its last message stays open, or nothing when a step's result follows, since
//! the step's summary is what the person reads. While it runs, only what it is writing now stands apart, where its
//! answer will; the rest is its work, which shows how long it has worked so far, what it said on the way and what it is
//! doing now (ADR-099). Once what it writes after its work is its answer, its work is over, and folds: where the agent
//! says so (Codex), or once it is more than a word on the way (`answers`). Before it has said anything, where its reply
//! will start is held for it.
//!
//! A thought says how long it took (until whatever came next), and the message or thought the running turn is on now is
//! live: still being written, so it streams in view.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use indexmap::IndexMap;

use althar_contract::{
    ArrivalItemContent, ArtifactItemContent, AttachedFile, CheckLogShown, HeardAutomationCard,
    HomeEventStepResult, IssueChangesCard, IssueDraftCard, MergeLineItemContent,
    ModelMoveItemContent, NoticeItemContentCompactionStatus, NoticeItemContentLink,
    NoticeItemContentOffer, NoticeItemContentRole, NoticeItemContentSeverity,
    NoticeItemContentSource, Picture, PushRequestItemContent, QuestionItemContent, ReviewDraftCard,
    RunItemContent, SentLineComment, SettingChangeCard, SetupItemContent, SmallChangeItemContent,
    TaskAskItemContent, TaskCard, ThreadItem, TurnTime, Unfurl, UserMessageItemInputState,
};

use super::lines::fold_lines::LinesBlock;
use super::model::{Streamed, StreamedKind, WAIT_COUNTED, WAIT_SLOW, carried_on, relayed};
use super::parts::{
    Doing, MessagePart, Part, ThoughtPart, answers, doing_of, millis, nested, notice_text,
    part_handed, part_of, split_of, timed,
};
use super::turn_time::{Spent, spent_of, turn_of_items};
use super::writing::{AtWork, hear_in};
use crate::shared::items::handed::{Handed, OutputSoFar, handed_by};
use crate::shared::items::model::{Sendings, is_sending};
use crate::shared::words::{took, took_between};

/// Where a message the person sent stands with the agent.
// kit: foundations/Delivery once althar_kit is a dependency of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Delivery {
    /// Read, or the agent was free when it arrived.
    Delivered,
    /// Sent while the agent works: it waits until the agent is done with what it is doing.
    Queued,
    /// Sent now, while the agent works: it is stopping at a safe point to read it.
    Interrupting,
    /// No agent is on its way to read it: the one started for it couldn't start.
    NotSent,
    /// Its turn failed with the agent's service out of reach: it goes only when you try again, or say something more.
    Held,
}

/// What the person said.
#[derive(Clone, Debug, PartialEq)]
pub struct YouBlock {
    pub id: String,
    /// The identity the message moves by.
    pub r#move: String,
    pub text: String,
    pub at: String,
    pub delivery: Delivery,
    /// The links in it Althar could unfurl: issues and pull requests.
    pub links: Vec<Unfurl>,
    /// The images the person sent with it.
    pub pictures: Vec<Picture>,
    /// The files and folders the person sent with it.
    pub files: Vec<AttachedFile>,
    /// What they said of lines of the task's diff, each with its code.
    pub comments: Option<Vec<SentLineComment>>,
}

/// One turn of an agent.
#[derive(Clone, Debug, PartialEq)]
pub struct TurnBlock {
    pub id: String,
    pub agent_id: Option<String>,
    /// The model its turn ran on, where the runtime recorded it.
    pub model: Option<String>,
    pub at: String,
    /// Everything it did and said, in order.
    pub parts: Vec<Part>,
    /// What folds: all but its last message.
    pub work: Vec<Part>,
    /// What stays open under the fold: its last message, unless a step's result follows.
    pub said: Vec<Part>,
    /// It is still running.
    pub live: bool,
    /// It runs, and what it writes now is its answer: its work is over, and folds (`answers`).
    pub answering: bool,
    /// How long it worked.
    pub took: String,
    /// While it runs, what it is doing now, in one line; none while it writes.
    pub doing: Option<Doing>,
    /// What it handed back beside its words.
    pub handed: Handed,
    /// Once it is over, where its time went; none where none of its turns kept it.
    pub spent: Option<Spent>,
}

/// A line across the thread, a change of scene.
#[derive(Clone, Debug, PartialEq)]
pub struct DividerBlock {
    pub id: String,
    pub text: String,
    /// Something went wrong, or needs the person: said as a problem.
    pub tone: NoticeItemContentSeverity,
    /// Words in the text that are links, and what the line is built on, folded under it.
    pub links: Option<Vec<NoticeItemContentLink>>,
    pub details: Option<String>,
    /// The failed checks it names.
    pub logs: Option<Vec<CheckLogShown>>,
}

/// The agent compacting its context.
#[derive(Clone, Debug, PartialEq)]
pub struct CompactedBlock {
    pub id: String,
    pub status: NoticeItemContentCompactionStatus,
    pub summary: Option<String>,
    pub span: Option<String>,
    pub error: Option<String>,
}

/// A review a lead or the coordinator offers a task: its line and its buttons.
#[derive(Clone, Debug, PartialEq)]
pub struct OfferBlock {
    pub id: String,
    pub text: String,
    pub detail: Option<String>,
    pub offer: NoticeItemContentOffer,
}

/// What a step reported when it ended.
#[derive(Clone, Debug, PartialEq)]
pub struct StepBlock {
    pub id: String,
    pub at: String,
    /// The model its step ran on, where the runtime recorded it.
    pub model: Option<String>,
    pub result: HomeEventStepResult,
}

/// Something heard from outside: a comment on the task's pull request, its checks, its merge.
#[derive(Clone, Debug, PartialEq)]
pub struct ArrivalBlock {
    pub id: String,
    pub at: String,
    /// When it was heard, as an instant: the latest of them, where several say the same.
    pub when: String,
    pub arrival: ArrivalItemContent,
    pub count: usize,
}

/// The agent's turn runs on what it was last asked, and it hasn't said anything yet: where its reply will start, held
/// for it, with how long it has been once that is worth saying, and whether that is longer than usual.
#[derive(Clone, Debug, PartialEq)]
pub struct WaitingBlock {
    pub id: String,
    pub took: Option<String>,
    pub slow: bool,
}

/// A thread's items as blocks. A block is read where it stands and passed by reference, so the cards' size isn't boxed.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum Block {
    You(YouBlock),
    Turn(Box<TurnBlock>),
    Divider(DividerBlock),
    Compacted(CompactedBlock),
    /// The person stopped the agent's turn here.
    Interrupted {
        id: String,
    },
    Offer(OfferBlock),
    Step(StepBlock),
    Card {
        id: String,
        card: TaskCard,
    },
    Arrival(ArrivalBlock),
    /// A question an agent asked the person, standing on its own, as the turn waited on it.
    Question {
        id: String,
        at: String,
        question: QuestionItemContent,
    },
    /// A run of the project Althar started, where it was asked for.
    Run {
        id: String,
        run: RunItemContent,
    },
    /// An issue the coordinator drafted, filed only when the person says.
    Draft {
        id: String,
        draft: IssueDraftCard,
    },
    /// Changes to issues the coordinator, a lead or Althar proposed.
    Changes {
        id: String,
        changes: IssueChangesCard,
    },
    /// Althar setting up the task's worktree, before its lead starts.
    Setup {
        id: String,
        setup: SetupItemContent,
    },
    /// The lead asking the person to push its new commits to the task's pull request.
    Push {
        id: String,
        at: String,
        request: PushRequestItemContent,
    },
    /// A review the lead drafted of someone else's pull request, posted only when the person says.
    Review {
        id: String,
        review: ReviewDraftCard,
    },
    /// An automation the coordinator proposed or changed.
    Automation {
        id: String,
        automation: HeardAutomationCard,
    },
    /// The coordinator asking the person to stop, hold, restart or settle a task.
    TaskAsk {
        id: String,
        ask: TaskAskItemContent,
    },
    /// An agent's change to a setting: a line with Undo, or a card the person presses first.
    Setting {
        id: String,
        change: SettingChangeCard,
    },
    /// A small change's card.
    SmallChange {
        id: String,
        card: SmallChangeItemContent,
    },
    /// Auto's line on moving the lead to a lighter model, with the way back.
    ModelMove {
        id: String,
        r#move: ModelMoveItemContent,
    },
    /// The merge line for a branch: one card, kept current in place.
    MergeLine {
        id: String,
        line: MergeLineItemContent,
    },
    /// What Althar did between two messages, as one line.
    Lines(LinesBlock),
    /// A later version of an artifact this thread started, arrived as a picture of its own.
    Artifact {
        id: String,
        artifact: ArtifactItemContent,
    },
    Waiting(WaitingBlock),
}

impl Block {
    pub fn id(&self) -> &str {
        match self {
            Block::You(block) => &block.id,
            Block::Turn(block) => &block.id,
            Block::Divider(block) => &block.id,
            Block::Compacted(block) => &block.id,
            Block::Offer(block) => &block.id,
            Block::Step(block) => &block.id,
            Block::Arrival(block) => &block.id,
            Block::Waiting(block) => &block.id,
            Block::Lines(block) => &block.id,
            Block::Interrupted { id }
            | Block::Card { id, .. }
            | Block::Question { id, .. }
            | Block::Run { id, .. }
            | Block::Draft { id, .. }
            | Block::Changes { id, .. }
            | Block::Setup { id, .. }
            | Block::Push { id, .. }
            | Block::Review { id, .. }
            | Block::Automation { id, .. }
            | Block::TaskAsk { id, .. }
            | Block::Setting { id, .. }
            | Block::SmallChange { id, .. }
            | Block::ModelMove { id, .. }
            | Block::MergeLine { id, .. }
            | Block::Artifact { id, .. } => id,
        }
    }

    /// As the renderer names the kind.
    pub fn kind(&self) -> &'static str {
        match self {
            Block::You(_) => "you",
            Block::Turn(_) => "turn",
            Block::Divider(_) => "divider",
            Block::Compacted(_) => "compacted",
            Block::Interrupted { .. } => "interrupted",
            Block::Offer(_) => "offer",
            Block::Step(_) => "step",
            Block::Card { .. } => "card",
            Block::Arrival(_) => "arrival",
            Block::Question { .. } => "question",
            Block::Run { .. } => "run",
            Block::Draft { .. } => "draft",
            Block::Changes { .. } => "changes",
            Block::Setup { .. } => "setup",
            Block::Push { .. } => "push",
            Block::Review { .. } => "review",
            Block::Automation { .. } => "automation",
            Block::TaskAsk { .. } => "task_ask",
            Block::Setting { .. } => "setting",
            Block::SmallChange { .. } => "small_change",
            Block::ModelMove { .. } => "model_move",
            Block::MergeLine { .. } => "merge_line",
            Block::Lines(_) => "lines",
            Block::Artifact { .. } => "artifact",
            Block::Waiting(_) => "waiting",
        }
    }

    pub fn as_turn(&self) -> Option<&TurnBlock> {
        match self {
            Block::Turn(turn) => Some(turn),
            _ => None,
        }
    }
}

/// Text still being written, by the item it will be, in the order it was first heard (a JavaScript `Map`'s order).
pub type Streaming = IndexMap<String, Streamed>;

/// What the window hears of text being written (`shared/items/streamed.rs`' by-id map), in the order it was first heard,
/// by when that was.
pub fn streaming_in_order(heard: &BTreeMap<String, Streamed>) -> Streaming {
    let mut each: Vec<(&String, &Streamed)> = heard.iter().collect();
    each.sort_by(|a, b| millis(&a.1.at).total_cmp(&millis(&b.1.at)));
    each.into_iter()
        .map(|(id, streamed)| (id.clone(), streamed.clone()))
        .collect()
}

/// What blocks are made from: a thread's items, whether its agent is mid-turn, and the worktree its paths are under.
#[derive(Clone, Default)]
pub struct ThreadSource<'a> {
    pub items: &'a [ThreadItem],
    pub turn_running: bool,
    pub worktree: Option<&'a str>,
    /// What waits its turn is in the composer's queue, not here: see `queue_shown`. The turn running, when not said.
    pub queue: Option<bool>,
    /// Commands' output as far as it has come, by their tool call's item, while they run.
    pub outputs: Option<&'a HashMap<String, OutputSoFar>>,
    /// When the turn running started, by the runtime's clock: what the wait for its first word is counted from.
    pub turn_started: Option<&'a str>,
    /// When what opens the thread was asked, where it isn't one of its items, as a task's request.
    pub opened_at: Option<&'a str>,
    /// What waits after the agent's last reply is being read now, with nothing to wait behind.
    pub reading: bool,
    /// The person just sent again what wasn't sent: it shows as on its way, not as not sent.
    pub resending: bool,
    /// A locally sent first message is starting an absent session.
    pub reading_locally: bool,
    /// When the agent's last turn ended, by the runtime's clock.
    pub turn_ended: Option<&'a str>,
    /// When the newest of what comes before these items was written, where they are the last stretch of a longer thread.
    pub earlier_at: Option<&'a str>,
    /// Where each turn's time went, by its id, as the snapshot carries them.
    pub turns: Option<&'a HashMap<String, TurnTime>>,
    /// The window-wide state of what the person sent (`shared/items/items.ts`' module state).
    pub sendings: Option<&'a Sendings>,
}

/// An item's fields every kind shares: when it was written, whose it was, and the model its turn ran on.
pub(crate) struct Common<'a> {
    pub(crate) created_at: &'a str,
    agent_id: Option<&'a str>,
    model: Option<&'a str>,
    turn: Option<&'a str>,
}

macro_rules! common_of {
    ($item:expr, $($variant:ident),+) => {
        match $item {
            $(ThreadItem::$variant(each) => Some(Common {
                created_at: &each.created_at,
                agent_id: each.agent_id.as_deref(),
                model: each.model.as_deref(),
                turn: each.turn.as_deref(),
            }),)+
            ThreadItem::Unknown(_) => None,
        }
    };
}

pub(crate) fn common(item: &ThreadItem) -> Option<Common<'_>> {
    common_of!(
        item,
        SettingItem,
        SmallChangeItem,
        ModelMoveItem,
        MergeLineItem,
        UserMessageItem,
        AgentTextItem,
        ToolCallItem,
        PlanItem,
        NoticeItem,
        StepResultItem,
        TaskItem,
        ArrivalItem,
        QuestionItem,
        RunItem,
        IssueDraftItem,
        SetupItem,
        PushRequestItem,
        ReviewDraftItem,
        IssueChangesItem,
        AutomationItem,
        PicturesItem,
        TaskAskItem,
        CanvasItem,
        ArtifactItem
    )
}

/// Each branch's newest merge card, which the pill on the composer's edge holds while it moves.
fn newest_cards(items: &[ThreadItem]) -> HashSet<String> {
    let mut newest: BTreeMap<&str, &str> = BTreeMap::new();
    for item in items {
        if let ThreadItem::MergeLineItem(item) = item {
            newest.insert(&item.content.key, &item.id);
        }
    }
    newest.into_values().map(str::to_owned).collect()
}

/// A card with every pull request in: what happened, which stands where it was asked.
fn all_in(line: &MergeLineItemContent) -> bool {
    line.rows.iter().all(|row| row.state.as_str() == "merged")
}

/// Whether news is only that: it says the same again, with no words of someone's to lose.
fn folds(kind: &str) -> bool {
    matches!(kind, "checks" | "merged" | "closed" | "ready")
}

/// Where the news repeats the line just before it (same kind, outcome, pull request by its address and sender, and the
/// same failures, nothing between), one line with the latest time and a count. The records keep both.
pub fn fold_arrival(last: Option<&Block>, next: ArrivalBlock) -> ArrivalBlock {
    let Some(Block::Arrival(last)) = last else {
        return next;
    };
    let (a, b) = (&last.arrival, &next.arrival);
    let same = folds(b.kind.as_str())
        && a.kind == b.kind
        && a.r#where == b.r#where
        && a.url == b.url
        && a.from == b.from
        && (a.failed.map_or(0.0, |failed| failed.get()) == 0.0)
            == (b.failed.map_or(0.0, |failed| failed.get()) == 0.0)
        // A failure is read by its details, so only runs that show the same ones fold.
        && a.failing == b.failing
        && a.logs == b.logs;
    if same {
        ArrivalBlock {
            id: last.id.clone(),
            count: last.count + 1,
            ..next
        }
    } else {
        next
    }
}

/// When a turn began and last grew.
struct Span {
    from: String,
    to: String,
}

/// What a thread's blocks are made of while they are gathered.
struct Gathering<'a> {
    source: &'a ThreadSource<'a>,
    ago: &'a dyn Fn(&str) -> String,
    blocks: Vec<Block>,
    spans: HashMap<String, Span>,
    delivery_of: HashMap<String, Option<String>>,
    /// When each part was first heard, by its id: how long a thought took is read from them.
    at_of: HashMap<String, String>,
}

impl Gathering<'_> {
    fn delivery(&self, id: &str) -> Option<&str> {
        self.delivery_of.get(id).and_then(|kept| kept.as_deref())
    }

    fn add(
        &mut self,
        agent_id: Option<&str>,
        at: &str,
        part: Part,
        model: Option<&str>,
        delivery: Option<&str>,
    ) {
        self.at_of.insert(part.id().to_owned(), at.to_owned());
        if let Some(Block::Turn(last)) = self.blocks.last() {
            let started = self.source.turn_started;
            let joins = last.agent_id.as_deref() == agent_id
                && (model.is_none() || last.model.is_none() || last.model.as_deref() == model)
                && (delivery.is_none() || self.delivery(&last.id) == delivery)
                && started.is_none_or(|started| {
                    millis(at) < millis(started)
                        || millis(self.spans.get(&last.id).map_or(at, |span| span.to.as_str()))
                            >= millis(started)
                });
            if joins {
                let id = last.id.clone();
                if let Some(delivery) = delivery {
                    self.delivery_of
                        .insert(id.clone(), Some(delivery.to_owned()));
                }
                if let Some(Block::Turn(last)) = self.blocks.last_mut() {
                    last.parts.push(part);
                }
                if let Some(span) = self.spans.get_mut(&id) {
                    span.to = at.to_owned();
                }
                return;
            }
        }
        let id = part.id().to_owned();
        self.blocks.push(Block::Turn(Box::new(TurnBlock {
            id: id.clone(),
            agent_id: agent_id.map(str::to_owned),
            model: model.map(str::to_owned),
            at: (self.ago)(at),
            parts: vec![part],
            work: Vec::new(),
            said: Vec::new(),
            live: false,
            answering: false,
            took: String::new(),
            doing: None,
            handed: handed_by(&[], None),
            spent: None,
        })));
        self.spans.insert(
            id.clone(),
            Span {
                from: at.to_owned(),
                to: at.to_owned(),
            },
        );
        self.delivery_of.insert(id, delivery.map(str::to_owned));
    }
}

/// Whether two turns are the same agent's, on the same model and delivery, so what closes a step folds into the turn
/// before it.
fn same_run(before: &TurnBlock, block: &TurnBlock, gathering: &Gathering) -> bool {
    before.agent_id == block.agent_id
        && (before.model.is_none() || block.model.is_none() || before.model == block.model)
        && match (
            gathering.delivery(&before.id),
            gathering.delivery(&block.id),
        ) {
            (Some(a), Some(b)) => a == b,
            _ => true,
        }
}

/// The blocks of a thread, oldest first, with what is still being written but not yet read at the end.
pub fn blocks_of(
    source: &ThreadSource,
    streaming: &Streaming,
    ago: &dyn Fn(&str) -> String,
    now: &str,
) -> Vec<Block> {
    blocks_at_work(source, streaming, ago, now).0
}

/// The same, with the turn running, to be made again by itself as its words stream.
pub fn blocks_at_work(
    source: &ThreadSource,
    streaming: &Streaming,
    ago: &dyn Fn(&str) -> String,
    now: &str,
) -> (Vec<Block>, Option<TurnAtWork>) {
    let turn_running = source.turn_running;
    let worktree = source.worktree;
    let queue = source.queue.unwrap_or(turn_running);
    let no_outputs = HashMap::new();
    let outputs = source.outputs.unwrap_or(&no_outputs);
    let no_sendings = Sendings::default();
    let sendings = source.sendings.unwrap_or(&no_sendings);
    let mut gathering = Gathering {
        source,
        ago,
        blocks: Vec::with_capacity(source.items.len()),
        spans: HashMap::new(),
        delivery_of: HashMap::new(),
        at_of: HashMap::new(),
    };
    /// What the agent was last asked, in the thread: what the person said it has, or what the coordinator passed on.
    struct Asked {
        id: String,
        created_at: String,
    }
    let mut asked: Option<Asked> = None;
    // When the newest item so far was written; and whether what was last asked waited behind something newer, as a turn at
    // work.
    let mut newest = source.earlier_at.map_or(0.0, millis);
    let mut waited_behind = false;
    // Whether what was last asked is still on its way to the agent: the window's copy of what the person sent, or queued in
    // the store.
    let mut on_its_way = false;
    // Where Althar last carried a step on after a restart, among the blocks.
    let mut restarted_at: isize = -1;
    // Each branch's newest merge card, which the pill on the composer's edge holds while it moves.
    let newest_card = newest_cards(source.items);

    for item in source.items {
        let Some(fields) = common(item) else {
            continue;
        };
        let before = newest;
        newest = newest.max(millis(fields.created_at));
        // The agent asking the person something: its question stands in its place.
        if let ThreadItem::ToolCallItem(call) = item
            && call.content.asks == Some(true)
        {
            continue;
        }
        let created = fields.created_at;
        match item {
            ThreadItem::UserMessageItem(message) => {
                let input = message.input.as_ref();
                let state = input.map(|input| &input.state);
                // What waits its turn shows in the composer's queue, where it can be edited or taken back; what was taken
                // back is gone. One held for the person stays where it is, saying it waits for them.
                let queued = state == Some(&UserMessageItemInputState::Queued);
                let flag = |pick: fn(&althar_contract::UserMessageItemInput) -> Option<bool>| {
                    input.and_then(pick) == Some(true)
                };
                let held = flag(|input| input.held);
                let claimed = flag(|input| input.claimed);
                let unsent = flag(|input| input.unsent);
                let interrupting = input.is_some_and(|input| input.interrupting);
                if state == Some(&UserMessageItemInputState::Withdrawn)
                    || (queue
                        && queued
                        && !held
                        && !interrupting
                        && !claimed
                        && !(source.reading_locally && sendings.locally_reading(item)))
                {
                    continue;
                }
                // Being read now, it is the agent's already, in the store's word a moment later. One no agent is on its way
                // to read says so, with Send again, unless the person just sent it again. One its failed turn held for the
                // person waits for them, with Try again.
                let delivery = if queued && held {
                    Delivery::Held
                } else if queued && unsent && !source.resending {
                    Delivery::NotSent
                } else if queued && !claimed && (interrupting || !source.reading) {
                    if interrupting {
                        Delivery::Interrupting
                    } else {
                        Delivery::Queued
                    }
                } else {
                    Delivery::Delivered
                };
                let content = &message.content;
                gathering.blocks.push(Block::You(YouBlock {
                    id: message.id.clone(),
                    r#move: sendings.message_move(item),
                    text: content.text.clone(),
                    at: ago(created),
                    delivery,
                    links: content.links.clone(),
                    pictures: content.pictures.clone(),
                    files: content.files.clone(),
                    comments: content
                        .comments
                        .clone()
                        .filter(|comments| !comments.is_empty()),
                }));
                if delivery == Delivery::Delivered {
                    asked = Some(Asked {
                        id: message.id.clone(),
                        created_at: created.to_owned(),
                    });
                    waited_behind = before > millis(created);
                    on_its_way = is_sending(&message.id) || queued;
                }
                continue;
            }
            ThreadItem::ArrivalItem(arrival) => {
                let next = ArrivalBlock {
                    id: arrival.id.clone(),
                    at: ago(created),
                    when: created.to_owned(),
                    arrival: arrival.content.clone(),
                    count: 1,
                };
                let folded = fold_arrival(gathering.blocks.last(), next);
                if folded.count > 1 {
                    let last = gathering.blocks.len() - 1;
                    gathering.blocks[last] = Block::Arrival(folded);
                } else {
                    gathering.blocks.push(Block::Arrival(folded));
                }
                continue;
            }
            ThreadItem::StepResultItem(step) => {
                // The step ended with this: the turn that did the work ran until now.
                if let Some(Block::Turn(last)) = gathering.blocks.last()
                    && let Some(span) = gathering.spans.get_mut(&last.id)
                {
                    span.to = created.to_owned();
                }
                gathering.blocks.push(Block::Step(StepBlock {
                    id: step.id.clone(),
                    at: ago(created),
                    model: step.content.model.clone(),
                    result: step.content.clone(),
                }));
                continue;
            }
            ThreadItem::TaskItem(each) => {
                gathering.blocks.push(Block::Card {
                    id: each.id.clone(),
                    card: each.content.clone(),
                });
                continue;
            }
            ThreadItem::QuestionItem(each) => {
                gathering.blocks.push(Block::Question {
                    id: each.id.clone(),
                    at: ago(created),
                    question: each.content.clone(),
                });
                continue;
            }
            ThreadItem::RunItem(each) => {
                gathering.blocks.push(Block::Run {
                    id: each.id.clone(),
                    run: each.content.clone(),
                });
                continue;
            }
            ThreadItem::IssueDraftItem(each) => {
                gathering.blocks.push(Block::Draft {
                    id: each.id.clone(),
                    draft: each.content.clone(),
                });
                continue;
            }
            ThreadItem::IssueChangesItem(each) => {
                gathering.blocks.push(Block::Changes {
                    id: each.id.clone(),
                    changes: each.content.clone(),
                });
                continue;
            }
            ThreadItem::SetupItem(each) => {
                gathering.blocks.push(Block::Setup {
                    id: each.id.clone(),
                    setup: each.content.clone(),
                });
                continue;
            }
            ThreadItem::PushRequestItem(each) => {
                let settled = each.content.settled_at.as_deref().unwrap_or(created);
                gathering.blocks.push(Block::Push {
                    id: each.id.clone(),
                    at: ago(settled),
                    request: each.content.clone(),
                });
                continue;
            }
            ThreadItem::ReviewDraftItem(each) => {
                gathering.blocks.push(Block::Review {
                    id: each.id.clone(),
                    review: each.content.clone(),
                });
                continue;
            }
            ThreadItem::AutomationItem(each) => {
                gathering.blocks.push(Block::Automation {
                    id: each.id.clone(),
                    automation: each.content.clone(),
                });
                continue;
            }
            ThreadItem::TaskAskItem(each) => {
                gathering.blocks.push(Block::TaskAsk {
                    id: each.id.clone(),
                    ask: each.content.clone(),
                });
                continue;
            }
            ThreadItem::SettingItem(each) => {
                gathering.blocks.push(Block::Setting {
                    id: each.id.clone(),
                    change: each.content.clone(),
                });
                continue;
            }
            ThreadItem::SmallChangeItem(each) => {
                gathering.blocks.push(Block::SmallChange {
                    id: each.id.clone(),
                    card: each.content.clone(),
                });
                continue;
            }
            ThreadItem::ModelMoveItem(each) => {
                gathering.blocks.push(Block::ModelMove {
                    id: each.id.clone(),
                    r#move: each.content.clone(),
                });
                continue;
            }
            ThreadItem::ArtifactItem(each) => {
                // Started here, it is part of the turn that started it; a later version arrives as a picture of its own.
                if each.content.version.is_some() {
                    gathering.blocks.push(Block::Artifact {
                        id: each.id.clone(),
                        artifact: each.content.clone(),
                    });
                    continue;
                }
            }
            ThreadItem::MergeLineItem(each) => {
                // A card still moving is the pill's, on the composer's edge; one all in stands where it was asked.
                if !newest_card.contains(&each.id) || all_in(&each.content) {
                    gathering.blocks.push(Block::MergeLine {
                        id: each.id.clone(),
                        line: each.content.clone(),
                    });
                }
                continue;
            }
            ThreadItem::NoticeItem(each) => {
                let content = &each.content;
                // An errand that merges, moving on: what it waits for joins the pill, and its line folds there.
                if content.errand.as_ref().is_some_and(|errand| errand.quiet) {
                    continue;
                }
                // A restart is Althar's business, not the person's; earlier versions said so in the thread.
                if content.source == NoticeItemContentSource::Runtime
                    && content.title == "Althar restarted."
                {
                    continue;
                }
                // The agent's context compacted: a line of its own, with what it kept behind it.
                if content.role == Some(NoticeItemContentRole::Compacted) {
                    let compaction = content.compaction.as_ref();
                    gathering.blocks.push(Block::Compacted(CompactedBlock {
                        id: each.id.clone(),
                        status: compaction
                            .map_or(NoticeItemContentCompactionStatus::Completed, |compaction| {
                                compaction.status
                            }),
                        summary: compaction.and_then(|compaction| compaction.summary.clone()),
                        span: content.description.clone(),
                        error: compaction.and_then(|compaction| compaction.error.clone()),
                    }));
                    continue;
                }
                // The person stopped the turn: said where it stopped.
                if content.role == Some(NoticeItemContentRole::Interrupted) {
                    gathering.blocks.push(Block::Interrupted {
                        id: each.id.clone(),
                    });
                    continue;
                }
                // A review offered a task stands on its own with its buttons.
                if let Some(offer) = &content.offer {
                    gathering.blocks.push(Block::Offer(OfferBlock {
                        id: each.id.clone(),
                        text: content.title.clone(),
                        detail: content.description.clone(),
                        offer: offer.clone(),
                    }));
                    continue;
                }
                // What Althar itself says, such as a change of agent, is a line across the thread.
                if content.source == NoticeItemContentSource::Runtime {
                    gathering.blocks.push(Block::Divider(DividerBlock {
                        id: each.id.clone(),
                        text: notice_text(content),
                        tone: if content.severity == NoticeItemContentSeverity::Info {
                            NoticeItemContentSeverity::Info
                        } else {
                            NoticeItemContentSeverity::Warning
                        },
                        links: content.links.clone(),
                        details: content.details.clone(),
                        logs: content.logs.clone(),
                    }));
                    if carried_on(content.source.as_str(), &content.title) {
                        restarted_at = gathering.blocks.len() as isize - 1;
                    }
                    if relayed(
                        &content.title,
                        content.role.as_ref().map(|role| role.as_str()),
                    ) {
                        asked = Some(Asked {
                            id: each.id.clone(),
                            created_at: created.to_owned(),
                        });
                        waited_behind = before > millis(created);
                        on_its_way = false;
                    }
                    continue;
                }
            }
            _ => {}
        }
        if let Some(part) = part_of(item, streaming, turn_running, worktree, outputs) {
            gathering.add(fields.agent_id, created, part, fields.model, fields.turn);
        }
    }

    // A message the store has placed but the window hasn't read yet shows from its first words.
    let read: HashSet<&str> = source
        .items
        .iter()
        .filter_map(|item| match item {
            ThreadItem::Unknown(_) => None,
            other => Some(crate::shared::items::model::id_of(other)),
        })
        .collect();
    for (id, streamed) in streaming {
        if read.contains(id.as_str()) {
            continue;
        }
        let part = match streamed.kind {
            StreamedKind::AgentThought => Part::Thought(ThoughtPart {
                id: id.clone(),
                text: streamed.text.clone(),
                took: None,
                live: false,
            }),
            StreamedKind::AgentMessage => Part::Message(MessagePart {
                id: id.clone(),
                text: streamed.text.clone(),
                live: false,
                answer: None,
                pictures: Vec::new(),
                files: Vec::new(),
            }),
        };
        gathering.add(Some(&streamed.agent_id), &streamed.at, part, None, None);
    }

    // The turn running is the last one, unless what the agent was last asked came after it: then the last is over, and the
    // running one hasn't said anything yet; or none runs yet, as the agent starts to read it.
    let blocks = std::mem::take(&mut gathering.blocks);
    let last_turn = blocks
        .iter()
        .rposition(|block| matches!(block, Block::Turn(_)))
        .map_or(-1, |at| at as isize);
    let last_span = (last_turn >= 0)
        .then(|| gathering.spans.get(blocks[last_turn as usize].id()))
        .flatten();
    let starting_turn = turn_running
        && source.turn_started.is_some_and(|started| {
            last_span.is_some_and(|span| millis(started) > millis(&span.to))
        });
    // Where what it was last asked stands: among the blocks, or before them all, where it opens the thread from outside it.
    let asked_at: Option<f64> = match &asked {
        Some(asked) => Some(
            blocks
                .iter()
                .rposition(|block| block.id() == asked.id)
                .map_or(-1.0, |at| at as f64),
        ),
        None => source.opened_at.map(|_| -0.5),
    };
    let asked_when: Option<String> = if starting_turn {
        source.turn_started.map(str::to_owned)
    } else {
        asked
            .as_ref()
            .map(|asked| asked.created_at.clone())
            .or_else(|| source.opened_at.map(str::to_owned))
    };
    // Between turns it is waited on only on its way to the agent, or given to it with no turn ended since: a turn that
    // ended on it, interrupted or with nothing said, has answered it as far as it will.
    let over = !on_its_way
        && match (source.turn_ended, &asked_when) {
            (Some(ended), Some(when)) => millis(ended) >= millis(when),
            _ => false,
        };
    // The person stopped the turn on it: answered as far as it will be, even where the session starting next knows of no
    // turn ended.
    let stopped_at = blocks
        .iter()
        .rposition(|block| matches!(block, Block::Interrupted { .. }))
        .map_or(-1.0, |at| at as f64);
    let stopped = asked_at.is_some_and(|at| stopped_at > at && stopped_at > last_turn as f64);
    let waiting = starting_turn
        || (asked_at.is_some_and(|at| at > last_turn as f64)
            && !stopped
            && (turn_running || (source.reading && !over)));
    // Nor where Althar carried the step on after it, after a restart: the turn running is a later one that has said nothing
    // yet.
    let running_turn: isize = if turn_running && !waiting && restarted_at < last_turn {
        last_turn
    } else {
        -1
    };

    // What an agent says after its step's result, closing its turn, folds with the work that led to it. A run it starts on
    // its own after, with tool calls or a plan, is work of its own: it folds under its own time, and its last message shows.
    let mut merged: Vec<Block> = Vec::with_capacity(blocks.len());
    for (index, block) in blocks.into_iter().enumerate() {
        let closing = match (
            &block,
            merged.len().checked_sub(2).and_then(|at| merged.get(at)),
            merged.last(),
        ) {
            (Block::Turn(block), Some(Block::Turn(before)), Some(Block::Step(_))) => {
                same_run(before, block, &gathering)
                    && !block
                        .parts
                        .iter()
                        .any(|part| matches!(part, Part::Tool(_) | Part::Plan { .. }))
            }
            _ => false,
        };
        if !closing || index as isize == running_turn {
            merged.push(block);
            continue;
        }
        let Block::Turn(block) = block else {
            continue;
        };
        let before_at = merged.len() - 2;
        let before_id = merged[before_at].id().to_owned();
        let after = gathering.spans.get(&block.id).map(|span| span.to.clone());
        if let (Some(span), Some(after)) = (gathering.spans.get_mut(&before_id), after) {
            span.to = after;
        }
        if let Block::Turn(before) = &mut merged[before_at] {
            before.parts.extend(block.parts);
        }
    }

    // Each turn folds its work; the one still running says what it is doing now.
    let live: isize = if running_turn == -1 {
        -1
    } else {
        merged
            .iter()
            .rposition(|block| matches!(block, Block::Turn(_)))
            .map_or(-1, |at| at as isize)
    };
    // The last turn, over, ran until the runtime says it ended, where that is after its last part and nothing came since
    // but its step's result: a turn stopped while it thought thought until then. Others ran until their last part.
    let last_over = merged
        .iter()
        .rposition(|block| matches!(block, Block::Turn(_)))
        .map_or(-1, |at| at as isize);
    let end_of = |index: usize, span: &Span| -> String {
        let Some(ended) = source.turn_ended else {
            return span.to.clone();
        };
        if index as isize != last_over
            || index as isize == live
            || millis(ended) <= millis(&span.to)
        {
            return span.to.clone();
        }
        // The line that says the person stopped it comes after it too.
        let since = merged[index + 1..]
            .iter()
            .all(|block| matches!(block, Block::Step(_) | Block::Interrupted { .. }));
        let asked_before = asked_when
            .as_deref()
            .is_none_or(|when| millis(when) <= millis(&span.to));
        if since && asked_before {
            ended.to_owned()
        } else {
            span.to.clone()
        }
    };
    // Each item's turn, by which a block over is told where its time went.
    let turn_of = turn_of_items(source.items);
    let mut drawn: Vec<Block> = Vec::with_capacity(merged.len() + 1);
    for (index, block) in merged.iter().enumerate() {
        let Block::Turn(turn) = block else {
            drawn.push(block.clone());
            continue;
        };
        let span = gathering.spans.get(&turn.id).map(|known| Span {
            from: known.from.clone(),
            to: end_of(index, known),
        });
        let running = index as isize == live;
        let spent = match source.turns {
            Some(turns) if !running => spent_of(
                turn.parts
                    .iter()
                    .filter_map(|part| turn_of.get(part.id()).map(String::as_str)),
                turns,
            ),
            _ => None,
        };
        let before_step = !running && matches!(merged.get(index + 1), Some(Block::Step(_)));
        let folded = folded(
            turn,
            span.as_ref(),
            &gathering.at_of,
            (running, before_step),
            worktree,
            now,
        );
        drawn.push(Block::Turn(Box::new(TurnBlock { spent, ..folded })));
    }
    let at_work = usize::try_from(live).ok().and_then(|live| {
        let span = gathering.spans.remove(merged[live].id());
        match merged.swap_remove(live) {
            Block::Turn(turn) => Some(TurnAtWork {
                turn,
                span,
                at_of: std::mem::take(&mut gathering.at_of),
                worktree: worktree.map(str::to_owned),
            }),
            _ => None,
        }
    });
    let Some(asked_when) = asked_when.filter(|_| waiting) else {
        return (drawn, at_work);
    };
    // Counted from when it was asked, through the agent's start where it starts for it. Where it waited behind something
    // first, as what the person sent while the agent was at work, or a task's request behind its setup, from when the turn
    // on it started, or from when it was asked where that is later, as when the turn heard of is the one before; uncounted
    // until then.
    let since: Option<f64> = if starting_turn || (asked.is_some() && !waited_behind) {
        Some(millis(&asked_when))
    } else {
        match source.turn_started {
            Some(started) if turn_running => Some(millis(started).max(millis(&asked_when))),
            _ => None,
        }
    };
    let waited = since.map_or(0.0, |since| (millis(now) - since) / 1000.0);
    drawn.push(Block::Waiting(WaitingBlock {
        // One of its own, whatever it waits on, so it never starts again as the store's copy of a message takes the
        // window's place.
        id: "waiting".to_owned(),
        took: since
            .filter(|_| waited >= WAIT_COUNTED)
            .map(|since| took_between(Some(since as i64), Some(millis(now) as i64))),
        slow: waited >= WAIT_SLOW,
    }));
    (drawn, at_work)
}

/// A turn as its fold and what stays open under it: its work, what it said, and for how long. While it is `running`, what
/// it is doing as of `now`.
fn folded(
    turn: &TurnBlock,
    span: Option<&Span>,
    at_of: &HashMap<String, String>,
    (running, before_step): (bool, bool),
    worktree: Option<&str>,
    now: &str,
) -> TurnBlock {
    let ended = span.map(|span| span.to.as_str());
    let parts = nested(timed(&turn.parts, at_of, running, ended));
    let (work, said) = split_of(&parts, before_step, running);
    // Running, what it writes after its work may be its answer: its work is over then, as long as it took until it began
    // it.
    let writing = if running { parts.last() } else { None };
    let answer = match writing {
        Some(Part::Message(message))
            if !work.is_empty() && answers(&message.text, message.answer) =>
        {
            Some(message)
        }
        _ => None,
    };
    let until: Option<&str> = match answer {
        None if running => Some(now),
        None => ended,
        Some(answer) => Some(at_of.get(&answer.id).map_or(now, String::as_str)),
    };
    let handed_parts: Vec<_> = turn.parts.iter().map(part_handed).collect();
    TurnBlock {
        took: match (span, until) {
            (Some(span), Some(until)) => took(&span.from, until),
            _ => String::new(),
        },
        doing: if running {
            doing_of(&work, matches!(writing, Some(Part::Message(_))))
        } else {
            None
        },
        handed: handed_by(&handed_parts, worktree),
        live: running,
        answering: answer.is_some(),
        parts,
        work,
        said,
        ..turn.clone()
    }
}

/// The turn running, as it was last made (`writing`).
pub struct TurnAtWork {
    turn: Box<TurnBlock>,
    span: Option<Span>,
    at_of: HashMap<String, String>,
    worktree: Option<String>,
}

impl AtWork for TurnAtWork {
    type Made = TurnBlock;

    fn hear(&mut self, id: &str, was: &str, text: &str) -> bool {
        hear_in(self.turn.parts.iter_mut(), id, was, text)
    }

    fn made(&self, now: &str) -> TurnBlock {
        let turn = folded(
            &self.turn,
            self.span.as_ref(),
            &self.at_of,
            (true, false),
            self.worktree.as_deref(),
            now,
        );
        // Where its time went is said once it is over.
        TurnBlock {
            spent: None,
            ..turn
        }
    }
}

/// A thread's blocks with the turn at work as it is now, and where that stands: every other is the very one it was. None
/// where the turn isn't one of them.
pub fn with_turn(blocks: &[Rc<Block>], turn: TurnBlock) -> Option<(usize, Vec<Rc<Block>>)> {
    let at = blocks
        .iter()
        .rposition(|block| (block.as_turn()).is_some_and(|was| was.live && was.id == turn.id))?;
    let mut now = blocks.to_vec();
    now[at] = Rc::new(Block::Turn(Box::new(turn)));
    Some((at, now))
}

/// What the person said that the thread's failed last turn took and holds for them: that turn's Try again is the one for
/// it, so its own line offers none. Held behind turns since, its line is the only place to try it again. The blocks it is
/// in, straight before that turn (the renderer's `ThreadBlocks`, `onFailed`); none where the last turn didn't fail.
pub fn held_by_failed(blocks: &[Block]) -> std::ops::Range<usize> {
    let none = 0..0;
    let Some(last) =
        (blocks.iter()).rposition(|block| matches!(block, Block::Turn(_) | Block::Waiting(_)))
    else {
        return none;
    };
    let failed = match &blocks[last] {
        Block::Turn(turn) if !turn.live => matches!(
            turn.said.last(),
            Some(Part::Notice(notice)) if notice.tone == NoticeItemContentSeverity::Error
        ),
        _ => false,
    };
    if !failed {
        return none;
    }
    let before = (blocks[..last].iter()).rposition(|block| matches!(block, Block::Turn(_)));
    before.map_or(0, |at| at + 1)..last
}
