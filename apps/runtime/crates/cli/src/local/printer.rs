//! What happens on the thread, as terminal output, from what the API sends any client (apps/cli/src/terminal/printer.ts):
//! the thread as it reads after each change to it, and what the watch hears before the store has it, an agent's message as
//! it streams and what it left running. The message streams as it arrives; everything else is one line, so the record reads
//! top to bottom as it happened.

use std::collections::{HashMap, HashSet};

use althar_contract::{
    AttentionRequest, AttentionRequestKind, HeardAttentionRequest, HeardEvent,
    HeardEventStreamingKind, NoticeItem, QuestionItemContentState, SessionSummary, ThreadItem,
    ThreadSnapshot, ToolCallItem,
};
use althar_kit::js;
use althar_rules::tools::plain_title;
use althar_words::words;

/// Which turns' ends are said as the thread tells them now, rather than waited on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Settle {
    These(Vec<String>),
    All,
}

impl Settle {
    fn has(&self, turn: &str) -> bool {
        match self {
            Self::All => true,
            Self::These(turns) => turns.iter().any(|one| one == turn),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Call {
    ended: bool,
    allowed: bool,
    declined: bool,
}

/// Whether a permission allowed here has been said, by a read of the thread that came first.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Allowing {
    Unsaid,
    Said,
}

/// The session said to have started.
struct On {
    id: String,
    /// Whether a turn of it ran as the thread was last read.
    running: bool,
    /// Whether it went on its own.
    lost: bool,
}

pub struct Printer {
    thread_id: String,
    /// Which message is streaming, where one is the line's last.
    streaming: Option<String>,
    /// Whether the thinking mark is the line's last.
    thinking: bool,
    /// How much of each message has been written, by its item, in UTF-16 units.
    written: HashMap<String, usize>,
    /// The thoughts said already, and the items a read has had.
    thoughts: HashSet<String>,
    seen: HashSet<String>,
    /// Each tool call said, and how much of it was.
    tools: HashMap<String, Call>,
    /// Each plan as it was last said, and the notices said.
    plans: HashMap<String, String>,
    notices: HashSet<String>,
    session: Option<On>,
    /// The turns whose end has been said, and those whose end waits for the thread to say how they went, by where their
    /// last item is.
    turns_ended: HashSet<String>,
    held: Vec<(String, f64)>,
    /// What the agent said that no turn said to have ended holds yet, in order.
    speaking: Vec<String>,
    /// What the person stopped here: the turn holding what the agent had said last as they asked, or, where it had said
    /// nothing yet of the turn running, the next turn to end.
    stop_asked: Option<Option<String>>,
    /// The calls open as the thread was last read, in the order they came, and the person's answers here not yet read back.
    waiting: Vec<AttentionRequest>,
    answers: HashSet<String>,
    /// A permission allowed here, until it is said: before what a read under way as it was given brings of it, which may be
    /// printed first, and then once.
    allowing: Option<Allowing>,
    /// What it left running that has been said: where it answers, and how it ended.
    said: HashSet<String>,
}

/// An item's place in its thread, and its turn, whatever it is.
struct Placed<'a> {
    id: &'a str,
    sequence: f64,
    turn: Option<&'a str>,
}

macro_rules! placed {
    ($item:expr; $($kind:ident),* $(,)?) => {
        match $item {
            $(ThreadItem::$kind(one) => Some(Placed {
                id: &one.id,
                sequence: one.sequence.0,
                turn: one.turn.as_deref(),
            }),)*
            ThreadItem::Unknown(_) => None,
        }
    };
}

/// None for an item of a newer runtime's, of which nothing is known here.
fn placed(item: &ThreadItem) -> Option<Placed<'_>> {
    placed!(item; SettingItem, SmallChangeItem, ModelMoveItem, MergeLineItem, UserMessageItem, AgentTextItem,
        ToolCallItem, PlanItem, NoticeItem, StepResultItem, TaskItem, ArrivalItem, QuestionItem, RunItem, IssueDraftItem,
        SetupItem, PushRequestItem, ReviewDraftItem, IssueChangesItem, AutomationItem, PicturesItem, TaskAskItem,
        CanvasItem, ArtifactItem)
}

/// What the thread says of its turns as they end, oldest first.
struct Ends {
    turns: Vec<(String, f64)>,
}

/// A call the window answers and this terminal can't, in the word the window names its kind by: an agent's question, a
/// Local task's checkout, or a step that needs the person, out of usage or waiting on them included.
fn word_of(request: &AttentionRequest) -> &'static str {
    let said = &words().errors.work.waiting;
    let why = request.stuck.as_ref().map(|stuck| stuck.why.as_str());
    match (&request.kind, why) {
        (AttentionRequestKind::Question, _) => said.question,
        (AttentionRequestKind::Checkout, _) => said.checkout,
        (_, Some("usage_limit")) => said.limit,
        (_, Some("waiting_on_person")) => said.waiting,
        _ => said.stuck,
    }
}

impl Printer {
    pub fn of(thread_id: &str) -> Self {
        Self {
            thread_id: thread_id.to_owned(),
            streaming: None,
            thinking: false,
            written: HashMap::new(),
            thoughts: HashSet::new(),
            seen: HashSet::new(),
            tools: HashMap::new(),
            plans: HashMap::new(),
            notices: HashSet::new(),
            session: None,
            turns_ended: HashSet::new(),
            held: Vec::new(),
            speaking: Vec::new(),
            stop_asked: None,
            waiting: Vec::new(),
            answers: HashSet::new(),
            allowing: None,
            said: HashSet::new(),
        }
    }

    /// Starts a line of its own, ending a streamed message or the thinking mark first.
    fn line(&mut self, text: &str) -> String {
        let streamed = self.streaming.take().is_some();
        let before = if streamed || self.thinking { "\n" } else { "" };
        self.thinking = false;
        format!("{before}{text}\n")
    }

    /// A call as it waits: a permission, to answer here; anything else in the window's words, to answer there, as `Answer`
    /// takes only a permission.
    fn question(&mut self, request: &AttentionRequest) -> String {
        if request.kind == AttentionRequestKind::Permission {
            let asked = format!(
                "? {}\n  {} Answer with /allow or /reject [reason].",
                request.title, request.reason
            );
            return self.line(&asked);
        }
        // A stuck step has no title of its own: what went wrong, in the agent's or Althar's words, says it.
        let detail = request
            .stuck
            .as_ref()
            .and_then(|stuck| stuck.detail.as_deref());
        let asks = request
            .question
            .as_ref()
            .and_then(|question| question.why.as_deref());
        let or = |text: &str, other: Option<&str>| match text.is_empty() {
            true => other.unwrap_or_default().to_owned(),
            false => text.to_owned(),
        };
        let (what, why) = (or(&request.title, detail), or(&request.reason, asks));
        let what = if what.is_empty() {
            what
        } else {
            format!(": {what}")
        };
        let why = if why.is_empty() {
            why
        } else {
            format!("{why} ")
        };
        let word = word_of(request);
        self.line(&format!(
            "? {word}{what}\n  {why}Answer it in the Althar window: this terminal can’t."
        ))
    }

    fn speaks(&mut self, item: &str) {
        if !self.speaking.iter().any(|one| one == item) {
            self.speaking.push(item.to_owned());
        }
    }

    /// A message's text from `offset`, as far as it hasn't been written.
    fn say(&mut self, item: &str, offset: usize, text: &str) -> String {
        let before = self.written.get(item).copied().unwrap_or_default();
        let end = offset + js::length(text);
        if end <= before {
            return String::new();
        }
        self.written.insert(item.to_owned(), end);
        self.speaks(item);
        let fresh = match before.saturating_sub(offset) {
            0 => text.to_owned(),
            from => js::slice(text, from, usize::MAX),
        };
        // A message that starts while another streams starts a line of its own.
        let goes_on = self.streaming.as_deref() == Some(item);
        let breaks = !goes_on && (self.streaming.is_some() || self.thinking);
        self.streaming = Some(item.to_owned());
        self.thinking = false;
        if breaks { format!("\n{fresh}") } else { fresh }
    }

    /// The thinking mark, once a thought, and once while the agent goes on thinking.
    fn think(&mut self, item: &str) -> String {
        if !self.thoughts.insert(item.to_owned()) {
            return String::new();
        }
        self.speaks(item);
        if self.thinking {
            return String::new();
        }
        self.thinking = true;
        match self.streaming.take() {
            None => "· thinking".to_owned(),
            Some(_) => "\n· thinking".to_owned(),
        }
    }

    fn starts(&mut self, id: &str, agent: &str, model: Option<&str>, running: bool) -> String {
        if self.session.as_ref().is_some_and(|on| on.id == id) {
            return String::new();
        }
        self.session = Some(On {
            id: id.to_owned(),
            running,
            lost: false,
        });
        let model = model.map(|model| format!(" ({model})")).unwrap_or_default();
        self.line(&format!("● {agent}{model} started."))
    }

    fn starts_on(&mut self, now: &SessionSummary) -> String {
        self.starts(
            &now.id,
            &now.agent_id,
            now.model.as_deref(),
            now.turn_running,
        )
    }

    /// The text to write once the session was started here, on the agent and model asked for; none for one said already.
    pub fn started(&mut self, id: &str, agent: &str, model: Option<&str>) -> String {
        match id.is_empty() {
            true => String::new(),
            false => self.starts(id, agent, model, false),
        }
    }

    fn item(&mut self, item: &ThreadItem) -> String {
        match item {
            ThreadItem::AgentTextItem(one) if one.kind.as_str() == "agent_message" => {
                self.say(&one.id, 0, &one.content.text)
            }
            ThreadItem::AgentTextItem(one) => self.think(&one.id),
            ThreadItem::ToolCallItem(one) => self.call(one),
            ThreadItem::PlanItem(one) => {
                let mut plan = "Plan:".to_owned();
                for entry in &one.content.entries {
                    let mark = if entry.status == "completed" {
                        '✓'
                    } else {
                        '·'
                    };
                    plan += &format!("\n  {mark} {}", entry.content);
                }
                if self.plans.get(&one.id) == Some(&plan) {
                    return String::new();
                }
                self.plans.insert(one.id.clone(), plan.clone());
                self.line(&plan)
            }
            ThreadItem::NoticeItem(one) => self.notice(one),
            // What the person said is theirs already, on their own screen; the rest is the window's to show.
            _ => String::new(),
        }
    }

    fn call(&mut self, one: &ToolCallItem) -> String {
        let was = self.tools.get(&one.id).copied();
        let title = plain_title(&one.content.title);
        let status = one.content.status.as_str();
        let now = Call {
            ended: matches!(status, "completed" | "failed"),
            allowed: one.content.allowed_by.is_some(),
            declined: one.content.declined,
        };
        let mut out = String::new();
        if was.is_none() {
            self.speaks(&one.id);
            out += &self.line(&format!("→ {title}"));
        }
        let was = was.unwrap_or_default();
        // Let through by an allow rule, or refused; the option the agent was answered with isn't on its item.
        if now.allowed && !was.allowed {
            out += &self.line("  allowed");
        }
        if now.declined && !was.declined {
            out += &self.line("  rejected");
        }
        if now.ended && !was.ended {
            let mark = if status == "completed" { '✓' } else { '✗' };
            out += &self.line(js::trim_end(&format!("  {mark} {title}")));
        }
        let call = Call {
            ended: now.ended || was.ended,
            allowed: now.allowed || was.allowed,
            declined: now.declined || was.declined,
        };
        self.tools.insert(one.id.clone(), call);
        out
    }

    fn notice(&mut self, one: &NoticeItem) -> String {
        if !self.notices.insert(one.id.clone()) {
            return String::new();
        }
        // The agent that went on its own says so with no turn of its own: its session ended lost.
        if one.content.failure.as_deref() == Some("agent_exited")
            && one.turn.is_none()
            && let Some(on) = &mut self.session
        {
            on.lost = true;
        }
        // What the agent warns of, or what went wrong, with a mark of its own; Althar's own news, as the agent moving to
        // another mode, a model changed, the person's stop or another agent taking over, as the session's lines are.
        let is_news =
            one.content.source.as_str() == "runtime" && one.content.severity.as_str() == "info";
        self.line(&format!(
            "{} {}",
            if is_news { '●' } else { '!' },
            one.content.title
        ))
    }

    /// How a turn ended, as far as the thread says: failed, where a notice of the turn says why; interrupted, where its
    /// notice says the person stopped it; failed, where it is the last and could be tried again on the agent still on the
    /// thread; completed otherwise. Asked here to stop, where the thread says none of that, it only ended: the runtime says
    /// on no item that it stopped it, and it may have ended by itself as the person asked.
    fn outcome_of(&mut self, thread: &ThreadSnapshot, turn: &str, last: bool) -> String {
        let notes = || {
            thread.items.iter().filter_map(|one| match one {
                ThreadItem::NoticeItem(one) if one.turn.as_deref() == Some(turn) => {
                    Some(&one.content)
                }
                _ => None,
            })
        };
        let stopped_here = match &self.stop_asked {
            None => false,
            Some(None) => true,
            Some(Some(item)) => (thread.items.iter().filter_map(placed))
                .any(|one| one.id == item && one.turn == Some(turn)),
        };
        if stopped_here {
            self.stop_asked = None;
        }
        if let Some(failure) = notes().find_map(|note| note.failure.as_deref()) {
            return format!("failed ({failure})");
        }
        if notes().any(is_stop) {
            return "interrupted".to_owned();
        }
        let is_held = thread.session.as_ref().is_some_and(|session| session.held);
        let said = match (
            last && thread.retryable == Some(true) && is_held,
            stopped_here,
        ) {
            (true, _) => "failed",
            (false, true) => "ended",
            (false, false) => "completed",
        };
        said.to_owned()
    }

    /// Each turn that ended since the thread was last read, oldest first, by where its last item is: its end is said after
    /// what it said and before anything after it, once the thread says how it went or, to `settle`, as it tells it now;
    /// until then it is held.
    fn ended(&mut self, thread: &ThreadSnapshot, settle: Option<&Settle>) -> Ends {
        let mut at: HashMap<&str, f64> = HashMap::new();
        for one in thread.items.iter().filter_map(placed) {
            if let Some(turn) = one.turn {
                let last = at.entry(turn).or_default();
                *last = last.max(one.sequence);
            }
        }
        let turns = thread.turns.iter().flatten();
        let mut turns: Vec<(String, f64)> = turns
            .map(|turn| {
                (
                    turn.id.clone(),
                    at.get(turn.id.as_str()).copied().unwrap_or_default(),
                )
            })
            .collect();
        turns.sort_by(|(_, a), (_, b)| a.total_cmp(b));
        self.held = (turns.iter())
            .filter(|(turn, last)| {
                !self.turns_ended.contains(turn)
                    && !settle.is_some_and(|settle| settle.has(turn))
                    && !is_settled(thread, turn, *last)
            })
            .cloned()
            .collect();
        Ends { turns }
    }

    /// The end of each turn that ended before `sequence`, said once.
    fn ends_before(&mut self, ends: &Ends, thread: &ThreadSnapshot, sequence: f64) -> String {
        let mut out = String::new();
        for (at, (turn, last)) in ends.turns.iter().enumerate() {
            let waits =
                self.turns_ended.contains(turn) || self.held.iter().any(|(held, _)| held == turn);
            if waits || *last >= sequence {
                continue;
            }
            self.turns_ended.insert(turn.clone());
            let said: HashSet<&str> = (thread.items.iter().filter_map(placed))
                .filter(|one| one.turn == Some(turn))
                .map(|one| one.id)
                .collect();
            self.speaking.retain(|one| !said.contains(one.as_str()));
            let outcome = self.outcome_of(thread, turn, at + 1 == ends.turns.len());
            out += &self.line(&format!("— {outcome}"));
        }
        out
    }

    fn current(&self) -> Option<&AttentionRequest> {
        self.waiting
            .iter()
            .rfind(|request| request.kind == AttentionRequestKind::Permission)
    }

    /// The newest permission not answered here already: one answered isn't asked of the person again before the thread is read.
    fn unanswered(&self) -> Option<&AttentionRequest> {
        let is_open = |request: &&AttentionRequest| {
            request.kind == AttentionRequestKind::Permission && !self.answers.contains(&request.id)
        };
        self.waiting.iter().rfind(is_open)
    }

    /// Calls that went, said where they were withdrawn rather than answered, and the permission /allow answers now; then
    /// those that came.
    fn asked(&mut self, thread: &ThreadSnapshot) -> String {
        let open: Vec<&AttentionRequest> = (thread.attention.iter())
            .filter_map(|request| match request {
                HeardAttentionRequest::AttentionRequest(request) => Some(request),
                HeardAttentionRequest::Unknown(_) => None,
            })
            .collect();
        let mut out = String::new();
        for request in self.waiting.clone() {
            if open.iter().any(|one| one.id == request.id) {
                continue;
            }
            let was_current = self
                .current()
                .is_some_and(|current| current.id == request.id);
            self.waiting.retain(|one| one.id != request.id);
            if !self.answers.remove(&request.id) && is_withdrawn(thread, &request) {
                out += &self.line("? The question was withdrawn.");
            }
            if was_current && let Some(next) = self.unanswered().cloned() {
                out += &self.question(&next);
            }
        }
        for request in open {
            if !self.waiting.iter().any(|one| one.id == request.id) {
                self.waiting.push(request.clone());
                out += &self.question(request);
            }
        }
        out
    }

    /// The text to write for the thread as it reads now: what is new in it since it was last read. A turn's end waits until
    /// the thread says how it went (`holding`), or, read to `settle` it, is said as the thread tells it now.
    pub fn read(&mut self, thread: &ThreadSnapshot, settle: Option<&Settle>) -> String {
        if thread.thread_id != self.thread_id {
            return String::new();
        }
        let now = thread.session.as_ref();
        let mut out = String::new();
        if self.allowing == Some(Allowing::Unsaid) {
            self.allowing = Some(Allowing::Said);
            out += &self.line("  allowed");
        }
        if let (None, Some(now)) = (&self.session, now) {
            out += &self.starts_on(now);
        }
        // A turn's end goes before what came after it: never inside the next turn's message, read with it. Its session's end
        // says how its turns went as the thread tells it.
        let on = self.session.as_ref().map(|on| on.id.clone());
        let went = on.is_some() && now.map(|now| now.id.as_str()) != on.as_deref();
        let ends = self.ended(thread, if went { Some(&Settle::All) } else { settle });
        for one in &thread.items {
            let Some(place) = placed(one) else {
                continue;
            };
            self.seen.insert(place.id.to_owned());
            out += &self.ends_before(&ends, thread, place.sequence);
            out += &self.item(one);
        }
        out += &self.ends_before(&ends, thread, f64::INFINITY);
        // As its notice, just read, may say it went on its own.
        if went && let Some(was) = self.session.take() {
            // As the thread tells it: it went on its own, another session took the thread over, or it was stopped.
            let how = match (was.lost, now) {
                (true, _) => "lost",
                (false, Some(_)) => "superseded",
                (false, None) => "completed",
            };
            self.speaking.clear();
            self.stop_asked = None;
            out += &self.line(&format!("● The session ended: {how}."));
            if let Some(now) = now {
                out += &self.starts_on(now);
            }
        }
        if let (Some(on), Some(now)) = (&mut self.session, now) {
            on.running = now.turn_running;
        }
        out + &self.asked(thread)
    }

    /// The text to write for what the watch heard; empty when there is nothing to show.
    pub fn heard(&mut self, event: &HeardEvent) -> String {
        match event {
            HeardEvent::Streaming(event) if event.thread_id == self.thread_id => match event.kind {
                HeardEventStreamingKind::AgentMessage => {
                    let offset = event.offset.and_then(|offset| usize::try_from(offset).ok());
                    self.say(&event.item_id, offset.unwrap_or_default(), &event.text)
                }
                HeardEventStreamingKind::AgentThought => self.think(&event.item_id),
                _ => String::new(),
            },
            // What it left running, once each: where it answers, and how it ended by itself.
            HeardEvent::Background(event) if event.thread_id == self.thread_id => {
                let mut out = String::new();
                for left in &event.background {
                    if let Some(url) = &left.url
                        && self.said.insert(format!("url:{}", left.id))
                    {
                        out += &self.line(&format!("● {} answers at {url}", left.command));
                    }
                    if let Some(ended) = &left.ended
                        && self.said.insert(format!("ended:{}", left.id))
                    {
                        let how = ended.code.map_or_else(
                            || "ended".to_owned(),
                            |code| format!("exited {}", code.0),
                        );
                        out += &self.line(&format!("● {} {how}", left.command));
                    }
                }
                out
            }
            // A change is read again whole (`read`); a command's output, how full the context is, what Althar runs of the
            // project itself, its terminals, what the plans have left, and other threads are the window's to show.
            _ => String::new(),
        }
    }

    /// The turns whose end waits for the thread to say how they went: read it again, to settle them, a moment after.
    pub fn holding(&self) -> Vec<String> {
        self.held.iter().map(|(turn, _)| turn.clone()).collect()
    }

    /// Whether what the watch heard should wait for the thread to be read, to settle, before it is written: it comes after a
    /// turn whose end waits, or it is the first of an item no read has had, which may be a later turn's whose turn before
    /// ended unread, as the watch hears what streams before the change that ended it.
    pub fn holds(&self, event: &HeardEvent) -> bool {
        let HeardEvent::Streaming(event) = event else {
            return false;
        };
        let item = &event.item_id;
        let speaks = matches!(
            event.kind,
            HeardEventStreamingKind::AgentMessage | HeardEventStreamingKind::AgentThought
        );
        event.thread_id == self.thread_id
            && speaks
            && (self
                .held
                .iter()
                .any(|(_, last)| event.sequence as f64 > *last)
                || !(self.seen.contains(item)
                    || self.written.contains_key(item)
                    || self.thoughts.contains(item)))
    }

    /// The person answers the permission waiting, here, or the answer failed (false): told before it goes, so a read of the
    /// thread that finds it gone meanwhile doesn't take it to be withdrawn.
    pub fn answering(&mut self, attention: &str, asked: bool) {
        match asked {
            true => drop(self.answers.insert(attention.to_owned())),
            false => drop(self.answers.remove(attention)),
        }
    }

    /// The person allows the permission waiting, here: told before it goes, so it is said before what it brings, however long
    /// a read of the thread has been under way.
    pub fn allows(&mut self) {
        self.allowing = Some(Allowing::Unsaid);
    }

    /// The text to write once the person answered a permission here, where no read has said it already: a refusal shows on its
    /// tool call, as it is declined.
    pub fn answered(&mut self, allowed: bool) -> String {
        let early = self.allowing.take() == Some(Allowing::Said);
        match allowed && !early {
            true => self.line("  allowed"),
            false => String::new(),
        }
    }

    /// The person asked here to stop the turn running, or the ask failed (false): the turn holding what the agent said last,
    /// or where it had said nothing yet, the next to end in this session, is said to have ended, not completed, unless the
    /// thread says it was stopped.
    pub fn stopping(&mut self, asked: bool) {
        // A turn runs where the agent has said something no ended turn holds, or where the thread last said one ran.
        let runs = self.session.as_ref().is_some_and(|on| on.running);
        self.stop_asked = match (asked, self.speaking.last()) {
            (false, _) => None,
            (true, Some(last)) => Some(Some(last.clone())),
            (true, None) => runs.then_some(None),
        };
    }

    /// A line of the CLI's own, after whatever streams.
    pub fn own(&mut self, text: &str) -> String {
        self.line(text)
    }

    /// The permission waiting for the person's answer, here, if there is one.
    pub fn waits(&self) -> Option<String> {
        self.unanswered().map(|request| request.id.clone())
    }
}

fn is_stop(note: &althar_contract::NoticeItemContent) -> bool {
    note.role
        .as_ref()
        .is_some_and(|role| role.as_str() == "interrupted")
}

/// Whether the thread says how a turn went: a notice of it says it failed or that the person stopped it, or a later turn has
/// begun. The runtime keeps a turn's end a moment before it says either, so a read in between would take a turn that failed,
/// or that the person stopped, to have completed.
fn is_settled(thread: &ThreadSnapshot, turn: &str, last: f64) -> bool {
    thread.items.iter().any(|item| {
        let Some(place) = placed(item) else {
            return false;
        };
        match (place.turn, item) {
            (Some(its), ThreadItem::NoticeItem(one)) if its == turn => {
                one.content.failure.is_some() || is_stop(&one.content)
            }
            (Some(its), _) => its != turn && place.sequence > last,
            (None, _) => false,
        }
    })
}

/// Whether a call that went without an answer here was withdrawn: an agent's question says how it went on its item; a
/// permission keeps no record once it goes, so it is taken to be, as only the person answers one here unless the project has
/// the coordinator judge, or its rules change meanwhile. A stuck step or a checkout goes as it is answered in the window or
/// put right, and isn't said to be withdrawn.
fn is_withdrawn(thread: &ThreadSnapshot, request: &AttentionRequest) -> bool {
    if matches!(
        request.kind,
        AttentionRequestKind::Stuck | AttentionRequestKind::Checkout
    ) {
        return false;
    }
    thread.items.iter().all(|item| match item {
        ThreadItem::QuestionItem(one) if one.content.attention_id == request.id => {
            one.content.state == QuestionItemContentState::Withdrawn
        }
        _ => true,
    })
}
