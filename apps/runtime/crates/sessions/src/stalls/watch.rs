//! Whether a turn that hasn't ended is still working, and what to do when it isn't (packages/runtime/src/sessions/stalls/
//! stallWatch.ts; [`super::watch_stalls`] runs it). A turn shows life by what its agent says, and by the CPU its processes
//! use, so a long build or test run is never taken for a stall. A turn that waits on the person isn't stalled, and neither
//! is one across the machine sleeping. When a turn shows no life for long enough, it is stopped and told to carry on; then
//! its agent is started afresh; then the person is asked. An agent that repeats the same call to the same end is told to
//! try another way, then the person is asked. And however it goes, work on a thread is held to a budget of time and turns
//! since the person last said anything there.
//!
//! This is the reckoning alone, with no clock or process of its own: it is told what happens and when, in milliseconds, and
//! says what to do.

use std::collections::{HashMap, HashSet};

use althar_agents::connection::SessionEvent;
use althar_rt_store::live::{LiveEvent, Streaming};

use super::calls::{Call, CallNews, Finished, repeated};

/// What a turn, and work on a thread, are held to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StallLimits {
    /// How long, in milliseconds, a turn may show no life before it counts as stalled.
    pub quiet: i64,
    /// The same while one of its tools runs, such as a command.
    pub quiet_in_tool: i64,
    /// How long a turn asked to stop has to end, before its agent is started afresh.
    pub cancel_grace: i64,
    /// A look this long after the last one means the machine slept, and the silence doesn't count.
    pub asleep_after: i64,
    /// How long agents may work on a thread since the person last said anything there.
    pub work: i64,
    /// How many turns they may take in that time.
    pub turns: u32,
    /// The share of one CPU a turn's processes must use between looks to count as working.
    pub busy_share: f64,
}

/// A tool the agent has running, as a stall is put in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningTool {
    pub title: String,
    pub command: Option<String>,
}

/// What Althar has done about a turn before the person is asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tried {
    CarriedOn,
    Restarted,
    Redirected,
    /// For a step that ended without its report, handed it to another model.
    HandedOn,
}

impl Tried {
    /// Its name, as a call for the person keeps it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CarriedOn => "carried_on",
            Self::Restarted => "restarted",
            Self::Redirected => "redirected",
            Self::HandedOn => "handed_on",
        }
    }
}

/// Why the person is asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GaveUp {
    Stalled,
    Looping,
    OverBudget,
}

impl GaveUp {
    /// Its name, as a call for the person keeps it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stalled => "stalled",
            Self::Looping => "looping",
            Self::OverBudget => "over_budget",
        }
    }
}

/// What the person is asked about a thread's work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GiveUp {
    pub thread_id: String,
    pub why: GaveUp,
    /// What it repeated, or the budget it went past.
    pub detail: Option<String>,
    pub tried: Vec<Tried>,
}

/// What to do about a turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StallAction {
    /// Stop the turn, and tell the agent to carry on.
    CarryOn {
        thread_id: String,
        /// How long it showed no life, in milliseconds.
        quiet_for: i64,
        tool: Option<RunningTool>,
    },
    /// Stop the turn, and tell the agent to stop repeating itself.
    Redirect {
        thread_id: String,
        repeated: String,
        times: usize,
    },
    /// Start the agent afresh on the thread: it stalled again, or didn't stop when asked.
    Restart {
        thread_id: String,
        ignored_stop: bool,
    },
    /// Ask the person.
    GiveUp(GiveUp),
}

impl StallAction {
    /// The thread it is about.
    pub fn thread_id(&self) -> &str {
        match self {
            Self::CarryOn { thread_id, .. }
            | Self::Redirect { thread_id, .. }
            | Self::Restart { thread_id, .. } => thread_id,
            Self::GiveUp(give_up) => &give_up.thread_id,
        }
    }
}

/// How far Althar has gone with a stall.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd)]
enum Rung {
    #[default]
    Nowhere,
    ToldToCarryOn,
    StartedAfresh,
    AskedThePerson,
}

#[derive(Debug, Default)]
struct Watch {
    thread_id: String,
    /// The turn running, by its id.
    turn: Option<String>,
    /// When the thread was last heard from, as one quiet for long enough is let go.
    heard_at: i64,
    /// When the turn last showed life.
    life_at: i64,
    /// The CPU its processes had used at the last look.
    cpu: Option<u64>,
    /// Its tool calls by id, and which still run, in the order they began.
    calls: HashMap<String, Call>,
    running: Vec<String>,
    /// Questions to the person it waits on.
    asking: HashSet<String>,
    /// The calls that finished lately, oldest first.
    finished: Vec<Finished>,
    rung: Rung,
    /// When it asked the turn to stop, while it waits for it to.
    stop_asked_at: Option<i64>,
    /// Told to stop repeating itself, since the person last spoke.
    redirected: bool,
    /// Work and turns since the person last said anything, and whether they've been asked about it.
    worked: i64,
    turns: u32,
    spent: bool,
}

/// How many finished calls are kept to tell a loop by.
const KEPT: usize = 12;

/// A duration in words: 6 hours, 90 minutes.
pub fn span_of(ms: i64) -> String {
    let minutes = (ms.saturating_add(30_000).div_euclid(60_000)).max(1);
    if minutes >= 120 && minutes % 60 == 0 {
        return format!("{} hours", minutes / 60);
    }
    if minutes == 1 {
        "a minute".to_owned()
    } else {
        format!("{minutes} minutes")
    }
}

impl Watch {
    /// The person said something, or a step began: the budget is whole again, and so is the patience.
    fn fresh(&mut self) {
        self.worked = 0;
        self.turns = 0;
        self.spent = false;
        self.redirected = false;
        self.finished.clear();
        self.rung = Rung::Nowhere;
    }

    fn give_up(&self, why: GaveUp, detail: Option<String>, tried: &[Tried]) -> StallAction {
        StallAction::GiveUp(GiveUp {
            thread_id: self.thread_id.clone(),
            why,
            detail,
            tried: tried.to_vec(),
        })
    }

    /// A tool call's news: what it is, whether it runs, and, once it's done, whether the agent is going round in circles.
    fn tool_news(&mut self, news: &CallNews<'_>) -> Option<StallAction> {
        let call = news.over(self.calls.get(news.id));
        self.calls.insert(news.id.to_owned(), call.clone());
        let Some(finished) = news.finished(&call) else {
            if news.says_it_runs() && !self.running.iter().any(|id| id == news.id) {
                self.running.push(news.id.to_owned());
            }
            return None;
        };
        self.running.retain(|id| id != news.id);
        self.finished.push(finished);
        let over = self.finished.len().saturating_sub(KEPT);
        self.finished.drain(..over);
        let found = repeated(&self.finished)?;
        self.finished.clear();
        if self.redirected {
            return Some(self.give_up(GaveUp::Looping, Some(found.shown), &[Tried::Redirected]));
        }
        self.redirected = true;
        Some(StallAction::Redirect {
            thread_id: self.thread_id.clone(),
            repeated: found.shown,
            times: found.times,
        })
    }

    fn turn_started(
        &mut self,
        turn_id: &str,
        by_person: bool,
        most: u32,
        now: i64,
    ) -> Option<StallAction> {
        if by_person {
            self.fresh();
        }
        self.turn = Some(turn_id.to_owned());
        self.life_at = now;
        self.cpu = None;
        self.calls.clear();
        self.running.clear();
        self.stop_asked_at = None;
        self.turns = self.turns.saturating_add(1);
        if self.spent || self.turns <= most {
            return None;
        }
        self.spent = true;
        let words = if most == 1 {
            "a turn".to_owned()
        } else {
            format!("{most} turns")
        };
        Some(self.give_up(GaveUp::OverBudget, Some(words), &[]))
    }

    fn turn_ended(&mut self, state: &str) {
        self.turn = None;
        self.running.clear();
        self.stop_asked_at = None;
        // A turn that ended as turns do got somewhere: a stall after it starts from the beginning again.
        if state == "completed" && self.rung < Rung::AskedThePerson {
            self.rung = Rung::Nowhere;
        }
    }

    fn session_ended(&mut self) {
        self.turn = None;
        self.calls.clear();
        self.running.clear();
        self.stop_asked_at = None;
        // What it asked waits on the person no longer through it: a question outlives its session (ADR-021), but the next
        // one's turns aren't waiting.
        self.asking.clear();
    }

    /// What a stall comes to, by how far Althar has gone with it already.
    fn stalled(&mut self, now: i64) -> Option<StallAction> {
        let quiet_for = now - self.life_at;
        self.life_at = now;
        match self.rung {
            Rung::Nowhere => {
                self.rung = Rung::ToldToCarryOn;
                self.stop_asked_at = Some(now);
                let tool = self.running.iter().find_map(|id| self.calls.get(id));
                Some(StallAction::CarryOn {
                    thread_id: self.thread_id.clone(),
                    quiet_for,
                    tool: tool.map(|tool| RunningTool {
                        title: tool.title.clone(),
                        command: tool.command.clone(),
                    }),
                })
            }
            Rung::ToldToCarryOn => Some(self.restart(false)),
            Rung::StartedAfresh => Some(self.ask_the_person()),
            Rung::AskedThePerson => None,
        }
    }

    fn restart(&mut self, ignored_stop: bool) -> StallAction {
        self.rung = Rung::StartedAfresh;
        self.turn = None;
        StallAction::Restart {
            thread_id: self.thread_id.clone(),
            ignored_stop,
        }
    }

    fn ask_the_person(&mut self) -> StallAction {
        self.rung = Rung::AskedThePerson;
        self.turn = None;
        self.give_up(GaveUp::Stalled, None, &[Tried::CarriedOn, Tried::Restarted])
    }

    /// A look at its turn running, `since` the last one.
    fn look(
        &mut self,
        limits: &StallLimits,
        now: i64,
        since: i64,
        slept: bool,
        cpu: Option<u64>,
    ) -> Option<StallAction> {
        let busy = match (cpu, self.cpu) {
            (Some(now), Some(before)) => {
                now as f64 - before as f64 >= limits.busy_share * since as f64
            }
            _ => false,
        };
        self.cpu = cpu;
        if slept {
            self.life_at = now;
            if self.stop_asked_at.is_some() {
                self.stop_asked_at = Some(now);
            }
            return None;
        }
        // CPU tells only while a tool runs: otherwise the agent waits on its model, which says so as it goes, and what it
        // left running in the background, such as a dev server, isn't the turn at work.
        if busy && !self.running.is_empty() {
            self.life_at = now;
        }
        // Waiting on the person is neither work nor a stall.
        if !self.asking.is_empty() {
            self.life_at = now;
            return None;
        }
        self.worked = self.worked.saturating_add(since);
        if !self.spent && self.worked >= limits.work {
            self.spent = true;
            return Some(self.give_up(GaveUp::OverBudget, Some(span_of(limits.work)), &[]));
        }
        if let Some(asked) = self.stop_asked_at {
            if now - asked < limits.cancel_grace {
                return None;
            }
            // Asked to stop, it went on as it was: it starts afresh, or, started afresh already, the person is asked.
            self.stop_asked_at = None;
            return Some(if self.rung >= Rung::StartedAfresh {
                self.ask_the_person()
            } else {
                self.restart(true)
            });
        }
        let limit = if self.running.is_empty() {
            limits.quiet
        } else {
            limits.quiet_in_tool
        };
        (now - self.life_at >= limit)
            .then(|| self.stalled(now))
            .flatten()
    }
}

/// The threads watched.
#[derive(Debug)]
pub struct StallWatch {
    limits: StallLimits,
    /// In the order each was first heard of.
    watches: Vec<Watch>,
    last_look: Option<i64>,
}

impl StallWatch {
    pub fn new(limits: StallLimits) -> Self {
        Self {
            limits,
            watches: Vec::new(),
            last_look: None,
        }
    }

    fn watch(&mut self, thread_id: &str, now: i64) -> &mut Watch {
        let at = match (self.watches.iter()).position(|watch| watch.thread_id == thread_id) {
            Some(at) => at,
            None => {
                self.watches.push(Watch {
                    thread_id: thread_id.to_owned(),
                    life_at: now,
                    ..Watch::default()
                });
                self.watches.len() - 1
            }
        };
        let watch = &mut self.watches[at];
        watch.heard_at = now;
        watch
    }

    /// What happened, at `now`: what to do about it.
    pub fn observe(&mut self, event: &LiveEvent, now: i64) -> Option<StallAction> {
        let most = self.limits.turns;
        match event {
            LiveEvent::TurnStarted(turn) => {
                let by_person = turn.by_person == Some(true);
                let watch = self.watch(&turn.thread_id, now);
                return watch.turn_started(&turn.turn_id, by_person, most, now);
            }
            LiveEvent::TurnEnded(turn) => self.watch(&turn.thread_id, now).turn_ended(&turn.state),
            LiveEvent::SessionStarted { thread_id, .. } => self.watch(thread_id, now).cpu = None,
            LiveEvent::SessionEnded(session) => {
                self.watch(&session.thread_id, now).session_ended();
            }
            // What the person said is heard; the turn it reaches is what the watch follows.
            LiveEvent::PersonSaid(said) => {
                self.watch(&said.thread_id, now);
            }
            // What it left running isn't the agent's own life, nor who looks on.
            LiveEvent::Background { .. } | LiveEvent::Presence(_) => {}
            LiveEvent::AsideMade(made) => {
                self.watch(&made.thread_id, now);
            }
            LiveEvent::AttentionNeeded(call) => {
                let watch = self.watch(&call.thread_id, now);
                watch.asking.insert(call.attention_id.clone());
                watch.life_at = now;
            }
            LiveEvent::AttentionClosed(call) => {
                let watch = self.watch(&call.thread_id, now);
                watch.asking.remove(&call.attention_id);
                watch.life_at = now;
            }
            LiveEvent::Streaming(Streaming { thread_id, .. })
            | LiveEvent::Output { thread_id, .. } => {
                let watch = self.watch(thread_id, now);
                if watch.turn.is_some() {
                    watch.life_at = now;
                }
            }
            LiveEvent::Agent { thread_id, event } => {
                let watch = self.watch(thread_id, now);
                watch.turn.as_ref()?;
                watch.life_at = now;
                return match &**event {
                    SessionEvent::ToolCall(call) => watch.tool_news(&CallNews::began(call)),
                    SessionEvent::ToolCallUpdate(more) => watch.tool_news(&CallNews::more(more)),
                    _ => None,
                };
            }
        }
        None
    }

    /// A look at every turn running, at `now`, with the CPU each one's processes have used so far where that can be told:
    /// what to do about them.
    pub fn look(
        &mut self,
        now: i64,
        mut cpu_of: impl FnMut(&str) -> Option<u64>,
    ) -> Vec<StallAction> {
        let since = self.last_look.map_or(0, |last| now - last);
        // Woken from sleep: nothing worked while the machine slept, and nothing stalled either.
        let slept = self.last_look.is_some() && since > self.limits.asleep_after;
        self.last_look = Some(now);
        let limits = self.limits;
        // A thread with no turn, waiting on no one, and quiet for as long as a whole budget of work is let go: one kept for
        // every thread ever watched would grow for as long as Althar runs.
        self.watches.retain(|watch| {
            watch.turn.is_some() || !watch.asking.is_empty() || now - watch.heard_at < limits.work
        });
        (self.watches.iter_mut())
            .filter(|watch| watch.turn.is_some())
            .filter_map(|watch| {
                let cpu = cpu_of(&watch.thread_id);
                watch.look(&limits, now, since, slept, cpu)
            })
            .collect()
    }

    /// Work on the thread starts afresh, as a step does: its budget is whole again.
    pub fn fresh(&mut self, thread_id: &str, now: i64) {
        self.watch(thread_id, now).fresh();
    }

    /// The threads with a turn running, as far as it has been told.
    pub fn turning(&self) -> Vec<String> {
        (self.watches.iter())
            .filter(|watch| watch.turn.is_some())
            .map(|watch| watch.thread_id.clone())
            .collect()
    }

    /// How many threads it keeps.
    pub fn size(&self) -> usize {
        self.watches.len()
    }
}
