//! A thread's items as a window holds them: read a page at a time, and changed one by one (the renderer's
//! `shared/items/items.ts`). The window-wide state the renderer kept at a module's top level (the ids given what the
//! person sent, the motion identity a message keeps, the idle-send guess) is [`Sendings`], held by the model.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};

use althar_contract::{
    AttachedFile, ConversationView, LineComment, Picture, SentLineComment, ThreadItem,
    UserMessageItem, UserMessageItemInput, UserMessageItemInputState,
};
use althar_words::words;

use crate::shared::thread::model::Streamed;

/// The `ThreadItem` variants all share `id`, `sequence`: read through one macro so no caller lists them.
macro_rules! common {
    ($item:expr, $each:ident => $read:expr, $other:expr) => {
        match $item {
            ThreadItem::SettingItem($each) => $read,
            ThreadItem::SmallChangeItem($each) => $read,
            ThreadItem::ModelMoveItem($each) => $read,
            ThreadItem::MergeLineItem($each) => $read,
            ThreadItem::UserMessageItem($each) => $read,
            ThreadItem::AgentTextItem($each) => $read,
            ThreadItem::ToolCallItem($each) => $read,
            ThreadItem::PlanItem($each) => $read,
            ThreadItem::NoticeItem($each) => $read,
            ThreadItem::StepResultItem($each) => $read,
            ThreadItem::TaskItem($each) => $read,
            ThreadItem::ArrivalItem($each) => $read,
            ThreadItem::QuestionItem($each) => $read,
            ThreadItem::RunItem($each) => $read,
            ThreadItem::IssueDraftItem($each) => $read,
            ThreadItem::SetupItem($each) => $read,
            ThreadItem::PushRequestItem($each) => $read,
            ThreadItem::ReviewDraftItem($each) => $read,
            ThreadItem::IssueChangesItem($each) => $read,
            ThreadItem::AutomationItem($each) => $read,
            ThreadItem::PicturesItem($each) => $read,
            ThreadItem::TaskAskItem($each) => $read,
            ThreadItem::CanvasItem($each) => $read,
            ThreadItem::ArtifactItem($each) => $read,
            ThreadItem::Unknown(_) => $other,
        }
    };
}

/// An item's id; an item this client doesn't know is read from its own fields.
pub fn id_of(item: &ThreadItem) -> &str {
    common!(item, each => each.id.as_str(), match item {
        ThreadItem::Unknown(value) => value.get("id").and_then(|id| id.as_str()).unwrap_or_default(),
        _ => "",
    })
}

/// Where the thread places an item.
pub fn sequence_of(item: &ThreadItem) -> f64 {
    common!(item, each => each.sequence.get(), match item {
        ThreadItem::Unknown(value) => value.get("sequence").and_then(|at| at.as_f64()).unwrap_or(0.0),
        _ => 0.0,
    })
}

/// When an item came, as the thread has it.
pub fn created_at_of(item: &ThreadItem) -> &str {
    common!(item, each => each.created_at.as_str(), match item {
        ThreadItem::Unknown(value) => value.get("createdAt").and_then(|at| at.as_str()).unwrap_or_default(),
        _ => "",
    })
}

/// The runtime's turn an item came in, where it says.
pub fn turn_of(item: &ThreadItem) -> Option<&str> {
    common!(item, each => each.turn.as_deref(), match item {
        ThreadItem::Unknown(value) => value.get("turn").and_then(|turn| turn.as_str()),
        _ => None,
    })
}

/// The person's message, where the item is one.
pub fn user_message(item: &ThreadItem) -> Option<&UserMessageItem> {
    match item {
        ThreadItem::UserMessageItem(message) => Some(message),
        _ => None,
    }
}

/// A tool call's content, where the item is one.
pub fn tool_call(item: &ThreadItem) -> Option<&althar_contract::ToolCallItemContent> {
    match item {
        ThreadItem::ToolCallItem(call) => Some(&call.content),
        _ => None,
    }
}

/// What went with a queued message, in words: "2 images", "1 file", "1 image, 2 files".
pub fn attached_text(images: usize, files: usize) -> String {
    let conversation = &words().app.conversation;
    let mut parts = Vec::new();
    if images > 0 {
        parts.push(conversation.images.attached(images as f64));
    }
    if files > 0 {
        parts.push(conversation.items.attached_files(files as f64));
    }
    let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
    conversation.items.attached(&parts)
}

/// The ids the window gives what the person sent until the store's copy arrives.
const SENDING: &str = "sending:";

/// And the ids of commands (`althar_client::command_id`), which a conversation's own copy of a message goes by until then.
const COMMAND: &str = "cmd_";

/// One of the window's own copies of what the person sent.
pub fn is_sending(id: &str) -> bool {
    id.starts_with(SENDING) || id.starts_with(COMMAND)
}

/// What the person sent, as the window shows it the moment it is sent.
#[derive(Clone, Debug, Default)]
pub struct Message {
    pub text: String,
    pub queued: bool,
    pub interrupting: bool,
    /// Some of its words were dictated.
    pub dictated: bool,
    pub pictures: Vec<Picture>,
    pub files: Vec<AttachedFile>,
    /// Its comments on lines of the diff.
    pub comments: Vec<LineComment>,
}

/// What waits its turn, as the composer's queue shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Queued {
    pub id: String,
    pub r#move: String,
    pub text: String,
    pub attached: Option<String>,
    pub pictures: Vec<Picture>,
    pub files: Vec<AttachedFile>,
    pub dictated: bool,
    /// Its comments on lines of the diff, as they went.
    pub comments: Vec<LineComment>,
}

/// The session as the queue reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Session<'a> {
    pub turn_running: bool,
    pub held: bool,
    pub state: &'a str,
}

/// Whether the runtime says a first message goes now or waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accepting {
    Now,
    Queued,
}

/// The window's state about what the person sent: the renderer's module-level `sent`, `moves` and `reading`. A message
/// keeps its motion identity when the store replaces the optimistic copy; the window's idle-send guess follows it.
#[derive(Debug, Default)]
pub struct Sendings {
    sent: u64,
    moves: HashMap<String, String>,
    reading: HashSet<String>,
}

impl Sendings {
    /// The identity a message moves by: where the store's copy replaced the window's, the window's.
    pub fn message_move(&self, item: &ThreadItem) -> String {
        let id = id_of(item);
        self.moves
            .get(id)
            .cloned()
            .unwrap_or_else(|| format!("message:{id}"))
    }

    pub fn release_sending(&mut self, id: &str) {
        self.reading.remove(&format!("message:{id}"));
    }

    pub fn locally_reading(&self, item: &ThreadItem) -> bool {
        self.reading.contains(&self.message_move(item))
    }

    /// The thread's items as the store has them `now`, after they `was`: where its message took the place of the
    /// window's copy (a press's, by its command's id), the copy's identity goes with it, and so does the guess that the
    /// agent reads it: what showed as said waits, by the store, only until a session claims it.
    pub fn followed(&mut self, was: &[ThreadItem], now: &[ThreadItem]) {
        let had: HashSet<&str> = was.iter().map(id_of).collect();
        let has: HashSet<&str> = now.iter().map(id_of).collect();
        let mut gone: Vec<&ThreadItem> = (was.iter())
            .filter(|item| !has.contains(id_of(item)))
            .collect();
        for item in now {
            let Some(message) = user_message(item) else {
                continue;
            };
            if !had.contains(id_of(item)) {
                let copy = gone.iter().position(|copy| {
                    user_message(copy).is_some_and(|said| {
                        said.content.text.trim() == message.content.text.trim()
                            && message.sequence.get() > said.sequence.get() - 1.0
                    })
                });
                if let Some(copy) = copy.map(|at| gone.remove(at)) {
                    let moves = self.message_move(copy);
                    if waits_unclaimed(item) && !waits_unclaimed(copy) {
                        self.reading.insert(moves.clone());
                    }
                    self.moves.insert(id_of(item).to_owned(), moves);
                }
            }
            if !self.reading.is_empty() && !waits_unclaimed(item) {
                self.reading.remove(&self.message_move(item));
            }
        }
    }

    /// Whether any message is taken for being read, by the window alone.
    pub fn reads(&self) -> bool {
        !self.reading.is_empty()
    }

    /// Lets go of the guess for the messages that move by `moves`: they wait in the queue, as the store has them.
    pub fn release(&mut self, moves: &[String]) {
        for each in moves {
            self.reading.remove(each);
        }
    }

    /// Release the guess and update the held items, so the window redraws even when the runtime head is unchanged.
    pub fn released_readings(&mut self, items: &[ThreadItem], moves: &[String]) -> Vec<ThreadItem> {
        for each in moves {
            self.reading.remove(each);
        }
        items
            .iter()
            .map(|item| match item {
                ThreadItem::UserMessageItem(message)
                    if moves.contains(&self.message_move(item))
                        && message
                            .input
                            .as_ref()
                            .is_some_and(|input| input.claimed != Some(true)) =>
                {
                    let mut message = message.clone();
                    if let Some(input) = message.input.as_mut() {
                        input.claimed = Some(false);
                    }
                    ThreadItem::UserMessageItem(message)
                }
                _ => item.clone(),
            })
            .collect()
    }

    /// A message the window shows the moment it is sent, after what it holds, until the store's copy arrives. `now` is
    /// the time as the wire says it.
    pub fn sending(
        &mut self,
        items: &[ThreadItem],
        message: &Message,
        now: &str,
    ) -> (String, Vec<ThreadItem>) {
        self.sent += 1;
        let id = format!("{SENDING}{}", self.sent);
        if !message.queued {
            self.reading.insert(format!("message:{id}"));
        }
        let sequence = items.last().map_or(0.0, sequence_of) + 0.5;
        let comments: Vec<SentLineComment> = message
            .comments
            .iter()
            .enumerate()
            .map(|(index, comment)| SentLineComment {
                code: comment.code.clone(),
                end: comment.end,
                id: format!("{id}:{index}"),
                note: comment.note.clone(),
                path: comment.path.clone(),
                side: comment.side,
                start: comment.start,
                under: comment.under,
                extra: Default::default(),
            })
            .collect();
        let mut content = althar_contract::UndoTurnResultMessage {
            text: message.text.clone(),
            links: Vec::new(),
            pictures: message.pictures.clone(),
            files: message.files.clone(),
            ..Default::default()
        };
        if !comments.is_empty() {
            content.comments = Some(comments);
        }
        let item = ThreadItem::UserMessageItem(UserMessageItem {
            id: id.clone(),
            agent_id: None,
            created_at: now.to_owned(),
            sequence: (sequence).into(),
            content,
            input: Some(UserMessageItemInput {
                claimed: None,
                dictated: message.dictated.then_some(true),
                held: None,
                interrupting: message.interrupting,
                state: if message.queued {
                    UserMessageItemInputState::Queued
                } else {
                    UserMessageItemInputState::Delivered
                },
                unsent: None,
                extra: Default::default(),
            }),
            ..Default::default()
        });
        let mut all = items.to_vec();
        all.push(item);
        (id, all)
    }

    /// A send that failed: its copy goes. Where the store's copy of another send with the same words took its place
    /// already, that other one's copy goes instead, so what shows is what was sent.
    pub fn unsent(&mut self, items: &[ThreadItem], id: &str, text: &str) -> Vec<ThreadItem> {
        self.release_sending(id);
        if items.iter().any(|item| id_of(item) == id) {
            return items
                .iter()
                .filter(|item| id_of(item) != id)
                .cloned()
                .collect();
        }
        let other = items.iter().find(|item| {
            is_sending(id_of(item))
                && user_message(item).is_some_and(|said| said.content.text == text)
        });
        match other {
            None => items.to_vec(),
            Some(other) => items
                .iter()
                .filter(|item| id_of(item) != id_of(other))
                .cloned()
                .collect(),
        }
    }

    /// Items by id, oldest first: what arrives replaces what was there, and the store's copy of a message, the
    /// window's.
    pub fn merge_items(
        &mut self,
        current: &[ThreadItem],
        incoming: &[ThreadItem],
    ) -> Vec<ThreadItem> {
        let mut order: Vec<String> = Vec::new();
        let mut by_id: HashMap<String, ThreadItem> = HashMap::new();
        for item in current {
            let id = id_of(item).to_owned();
            if by_id.insert(id.clone(), item.clone()).is_none() {
                order.push(id);
            }
        }
        for item in incoming {
            let id = id_of(item).to_owned();
            if let Some(message) = user_message(item) {
                if let Some(previous) = by_id.get(&id) {
                    let kept = self.message_move(previous);
                    self.moves.insert(id.clone(), kept);
                }
                // A message new to the window, said since the copy was made (not an older page read), takes the
                // copy's place.
                if !by_id.contains_key(&id) {
                    let copy = order.iter().find_map(|held_id| {
                        let held = by_id.get(held_id)?;
                        let said = user_message(held)?;
                        (is_sending(held_id)
                            && said.content.text == message.content.text
                            && message.sequence.get() > said.sequence.get() - 1.0)
                            .then(|| held_id.clone())
                    });
                    if let Some(copy) = copy {
                        let copied = self.message_move(&by_id[&copy]);
                        self.moves.insert(id.clone(), copied);
                        by_id.remove(&copy);
                        order.retain(|each| *each != copy);
                    }
                }
                if message.input.as_ref().map(|input| input.state)
                    != Some(UserMessageItemInputState::Queued)
                {
                    self.reading.remove(&self.message_move(item));
                }
            }
            if by_id.insert(id.clone(), item.clone()).is_none() {
                order.push(id);
            }
        }
        let mut merged: Vec<ThreadItem> = order.iter().filter_map(|id| by_id.remove(id)).collect();
        merged.sort_by(|a, b| sequence_of(a).total_cmp(&sequence_of(b)));
        merged
    }

    /// Whether what waits its turn shows in the composer's queue: behind a turn running, or with no agent on the
    /// thread to take it, where it could wait for long. The person's own send shows there from its first frame when the
    /// runtime says it will wait (`accepting`), so a mid-turn message never shows in the thread first. A message the
    /// runtime has claimed but not begun reading yet is not shown as waiting: the agent is reading it now.
    pub fn queue_shown(
        &self,
        session: Option<Session<'_>>,
        sending: bool,
        accepting: Option<Accepting>,
        items: &[ThreadItem],
    ) -> bool {
        (sending && accepting == Some(Accepting::Queued))
            || session.is_some_and(|session| session.turn_running)
            || (session.is_none()
                && (!sending
                    || items
                        .iter()
                        .any(|item| waits_unclaimed(item) && !self.locally_reading(item))))
    }

    /// What waits its turn, oldest first, in the composer where the person can edit it or take it back, when the queue
    /// shows, with the images that went with it. A message sent now isn't there: it goes first, as soon as the turn
    /// stops.
    pub fn queued_of(
        &self,
        items: &[ThreadItem],
        shown: bool,
        reading_locally: bool,
    ) -> Vec<Queued> {
        if !shown {
            return Vec::new();
        }
        items
            .iter()
            .filter_map(|item| {
                let message = user_message(item)?;
                if !waits_unclaimed(item) || (reading_locally && self.locally_reading(item)) {
                    return None;
                }
                let content = &message.content;
                let count = content.pictures.len() + content.files.len();
                Some(Queued {
                    id: message.id.clone(),
                    r#move: self.message_move(item),
                    text: content.text.clone(),
                    attached: (count > 0)
                        .then(|| attached_text(content.pictures.len(), content.files.len())),
                    pictures: content.pictures.clone(),
                    files: content.files.clone(),
                    dictated: message.input.as_ref().and_then(|input| input.dictated) == Some(true),
                    comments: content
                        .comments
                        .iter()
                        .flatten()
                        .map(|comment| LineComment {
                            code: comment.code.clone(),
                            end: comment.end,
                            note: comment.note.clone(),
                            path: comment.path.clone(),
                            side: comment.side,
                            start: comment.start,
                            under: comment.under,
                            extra: Default::default(),
                        })
                        .collect(),
                })
            })
            .collect()
    }
}

/// A queued message the agent isn't about to read: not held, not interrupting, not claimed.
fn waits_unclaimed(item: &ThreadItem) -> bool {
    user_message(item)
        .and_then(|message| message.input.as_ref())
        .is_some_and(|input| {
            input.state == UserMessageItemInputState::Queued
                && input.held != Some(true)
                && !input.interrupting
                && input.claimed != Some(true)
        })
}

/// Whether a locally sent first message can be starting this thread's absent session.
pub fn reading_locally_of(
    session: Option<Session<'_>>,
    accepting: Option<Accepting>,
    kept: bool,
) -> bool {
    session.is_none() && accepting == Some(Accepting::Now) && !kept
}

/// Whether a place in the coordinator's thread is in the view the window shows, by its mark: a whole view takes every
/// place; a cleared one those from the mark on, and, with the earlier conversation open, those before it.
pub fn placed_in_view(view: &ConversationView, sequence: f64) -> bool {
    match view.from {
        None => true,
        Some(from) if view.earlier_open => sequence < from as f64,
        Some(from) => sequence >= from as f64,
    }
}

/// Whether an item belongs in that view. An item the window holds already (a card carried in from before the mark)
/// always does, to be kept up to date.
pub fn in_view(view: &ConversationView, held: &[ThreadItem], item: &ThreadItem) -> bool {
    placed_in_view(view, sequence_of(item)) || held.iter().any(|one| id_of(one) == id_of(item))
}

/// Whether an item is the head's rather than the thread's: a small change's card, which the read makes from its task
/// with each head, so it is current. The store, which holds the thread's items, never has it.
pub fn of_the_head(item: &ThreadItem) -> bool {
    matches!(item, ThreadItem::SmallChangeItem(_))
}

/// The items held, with the head's own as a head read again has them: one it no longer has, gone. The very items held where
/// neither has any: it is asked of every item of a thread, in each frame drawn, and a copy of a long one costs a frame.
pub fn with_heads_own<'a>(
    sendings: &mut Sendings,
    held: &'a [ThreadItem],
    head: &[ThreadItem],
) -> Cow<'a, [ThreadItem]> {
    let own: Vec<ThreadItem> = head
        .iter()
        .filter(|item| of_the_head(item))
        .cloned()
        .collect();
    if own.is_empty() && !held.iter().any(of_the_head) {
        return Cow::Borrowed(held);
    }
    let kept: Vec<ThreadItem> = held
        .iter()
        .filter(|item| !of_the_head(item))
        .cloned()
        .collect();
    Cow::Owned(sendings.merge_items(&kept, &own))
}

/// Streamed text the store now holds in full needs no streamed copy.
pub fn caught_up<'a>(
    streaming: &'a BTreeMap<String, Streamed>,
    items: &[ThreadItem],
) -> Cow<'a, BTreeMap<String, Streamed>> {
    let mut kept = streaming.clone();
    for item in items {
        let text = match item {
            ThreadItem::AgentTextItem(said) => Some(said.content.text.as_str()),
            ThreadItem::UserMessageItem(said) => Some(said.content.text.as_str()),
            _ => None,
        };
        if let (Some(live), Some(text)) = (kept.get(id_of(item)), text)
            && text.encode_utf16().count() >= live.text.encode_utf16().count()
        {
            kept.remove(id_of(item));
        }
    }
    if kept.len() == streaming.len() {
        Cow::Borrowed(streaming)
    } else {
        Cow::Owned(kept)
    }
}

/// What the person said that still waits: a change to what they said moves it on, so these are read again.
pub fn waiting(items: &[ThreadItem]) -> Vec<String> {
    items
        .iter()
        .filter(|item| {
            !is_sending(id_of(item))
                && user_message(item)
                    .and_then(|message| message.input.as_ref())
                    .is_some_and(|input| input.state == UserMessageItemInputState::Queued)
        })
        .map(|item| id_of(item).to_owned())
        .collect()
}

/// Whether what waits after the agent's last reply is being read now, with nothing to wait behind: no turn runs, and
/// the person's own send is on its way (which may start the agent), or the agent holds the thread, idle or starting,
/// with nothing keeping it from reading (`kept`, as a task waiting for a place or for its agent's usage).
pub fn reading_now(
    session: Option<Session<'_>>,
    sending: bool,
    kept: bool,
    accepting: Option<Accepting>,
) -> bool {
    !kept
        && !session.is_some_and(|session| session.turn_running)
        && (sending
            || session.is_some_and(|session| session.held || session.state == "starting")
            || (session.is_none() && accepting == Some(Accepting::Now)))
}

/// A message taken back, as the window holds it until the runtime's word of it arrives.
pub fn taken_back(items: &[ThreadItem], item_id: &str) -> Vec<ThreadItem> {
    items
        .iter()
        .filter_map(|item| match item {
            ThreadItem::UserMessageItem(message)
                if message.id == item_id && message.input.is_some() =>
            {
                let mut message = message.clone();
                if let Some(input) = message.input.as_mut() {
                    input.state = UserMessageItemInputState::Withdrawn;
                }
                Some(ThreadItem::UserMessageItem(message))
            }
            _ => None,
        })
        .collect()
}

/// A queued message back in the composer: in place of nothing, or after what is already written.
pub fn with_queued(draft: &str, text: &str) -> String {
    if draft.trim().is_empty() {
        text.to_owned()
    } else {
        format!("{}\n\n{text}", draft.trim_end())
    }
}

/// A read that began, as `NewestReads` numbers it: its answer goes to [`NewestReads::landed`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    key: String,
    mine: u64,
}

/// What an answer does once it is kept, run on the reads as they are then.
type Commit = Box<dyn FnOnce(&mut NewestReads)>;

/// Reads that can come back out of order, as the runtime answers each on its own: an answer is kept only if no read of
/// the same thing began after it, so an earlier answer never puts back what a later one replaced.
///
/// A head waits for its associated item reads: their answers are held until the head's lands, and published with it, so
/// new work never appears with the previous session's idle state, nor a running session with its input still queued.
/// The renderer's promises are the caller's here: it makes the read, and gives each answer to [`landed`](Self::landed) or
/// [`landed_many`](Self::landed_many) as it arrives; one that failed it says itself.
#[derive(Default)]
pub struct NewestReads {
    head: Option<String>,
    begun: HashMap<String, u64>,
    reads: u64,
    /// The answers held behind a head's read under way.
    held: Option<Vec<Commit>>,
}

impl NewestReads {
    pub fn new(head: Option<&str>) -> Self {
        NewestReads {
            head: head.map(str::to_owned),
            ..Default::default()
        }
    }

    /// A read of this thing begins.
    pub fn begin(&mut self, key: &str) -> Read {
        self.reads += 1;
        let mine = self.reads;
        if self.head.as_deref() == Some(key) {
            self.held.get_or_insert_with(Vec::new);
        }
        self.begun.insert(key.to_owned(), mine);
        Read {
            key: key.to_owned(),
            mine,
        }
    }

    /// One read of several things begins: each is as that read.
    pub fn begin_many(&mut self, keys: &[&str]) -> Vec<Read> {
        self.reads += 1;
        let mine = self.reads;
        keys.iter()
            .map(|key| {
                self.begun.insert((*key).to_owned(), mine);
                Read {
                    key: (*key).to_owned(),
                    mine,
                }
            })
            .collect()
    }

    fn is_newest(&self, read: &Read) -> bool {
        self.begun.get(&read.key) == Some(&read.mine)
    }

    /// The answer to a read: `keep` is given it only if no read of the same thing began after.
    pub fn landed<A: 'static>(
        &mut self,
        read: &Read,
        value: A,
        keep: impl FnOnce(&mut NewestReads, A) + 'static,
    ) {
        let key = read.clone();
        let commit = move |reads: &mut NewestReads| {
            if reads.is_newest(&key) {
                keep(reads, value);
            }
        };
        let is_head = self.head.as_deref() == Some(read.key.as_str());
        if !is_head && self.held.is_some() {
            if let Some(held) = self.held.as_mut() {
                held.push(Box::new(commit));
            }
        } else if is_head && self.is_newest(read) {
            commit(self);
            // A rewritten conversation can start a whole new head read from keep; wait for that one instead.
            if !self.is_newest(read) {
                return;
            }
            for item in self.held.take().unwrap_or_default() {
                item(self);
            }
        } else {
            commit(self);
        }
    }

    /// The answer to one read of several things: `keep` is given, at once, those of them no read began after, so a burst
    /// read together is shown in one write.
    pub fn landed_many<A: 'static>(
        &mut self,
        reads: &[Read],
        values: Vec<(String, A)>,
        keep: impl FnOnce(&mut NewestReads, Vec<(String, A)>) + 'static,
    ) {
        let reads = reads.to_vec();
        let commit = move |now: &mut NewestReads| {
            let kept: Vec<(String, A)> = values
                .into_iter()
                .filter(|(key, _)| {
                    reads
                        .iter()
                        .any(|read| read.key == *key && now.is_newest(read))
                })
                .collect();
            if !kept.is_empty() {
                keep(now, kept);
            }
        };
        match self.held.as_mut() {
            Some(held) => held.push(Box::new(commit)),
            None => commit(self),
        }
    }

    /// Whether this thing has a read that began, and which, as the newest.
    pub fn newest(&self, key: &str) -> Option<u64> {
        self.begun.get(key).copied()
    }
}
