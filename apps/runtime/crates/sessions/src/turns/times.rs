//! Where a turn's time went (packages/runtime/src/sessions/turns/times.ts): waiting for a place among the agents at work
//! here, starting its session or handing it over, and the agent's own work, of which the tools it ran are a part. Kept on
//! its delivery as it ends (`turn_deliveries.timings`), in milliseconds, so "why is it slow" has an answer for every turn.

use std::collections::HashSet;

use althar_agents::connection::{SessionEvent, ToolCallStatus};
use althar_record::fields;
use althar_record::json::Json;

use crate::state::thread::Starting;

/// Where one turn's time went, in whole milliseconds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TurnTimings {
    /// Waiting for a place among the agents at work here.
    pub place: i64,
    /// Starting its session, or handing it over, and its folder's setup where it waited for it; only a session's first turn
    /// counts it.
    pub session: i64,
    pub starting: Option<Starting>,
    /// The agent's own work, from the prompt going out to the turn's end: the tools it ran are a part of it.
    pub work: i64,
    /// The tools it ran, counted once where several ran at once.
    pub tools: i64,
    /// Getting the turn ready, from its input being taken to its prompt going out: the coordinator's copies brought up to
    /// date, its news read, the turn recorded. None for a turn from before Althar kept it.
    pub ready: Option<i64>,
    /// Of `ready`, bringing the coordinator's copies of the repositories up to date; none for a lead's turn.
    pub copies: Option<i64>,
    /// From the prompt going out to the agent's first word, thought or call: the model's own wait. None where it said
    /// nothing.
    pub first: Option<i64>,
    /// In a task of several changes, how many commits the turn made in each that it committed to, by name.
    pub changes: Option<Vec<(String, i64)>>,
}

impl TurnTimings {
    /// As the delivery keeps them.
    pub fn json(&self) -> Json {
        let changes = self.changes.as_ref().map(|changes| {
            let each = changes.iter().map(|(name, commits)| {
                fields! { "name" => name.clone(), "commits" => *commits }
            });
            Json::List(each.collect())
        });
        fields! {
            "place" => self.place,
            "session" => self.session,
            "starting" => self.starting.map(Starting::as_str),
            "work" => self.work,
            "tools" => self.tools,
            "changes" if changes,
            "ready" if self.ready,
            "copies" if self.copies,
            "first" if self.first,
        }
    }
}

/// The time a turn's tools ran, counted once where several ran at once: a call is open from the first word of it to the
/// update that says it completed or failed, and the clock runs while any is open.
#[derive(Clone, Debug, Default)]
pub struct ToolClock {
    open: HashSet<String>,
    since: Option<i64>,
    total: i64,
}

impl ToolClock {
    /// What the agent said, at `now`.
    pub fn heard(&mut self, event: &SessionEvent, now: i64) {
        let (id, status) = match event {
            SessionEvent::ToolCall(call) => (&call.tool_call_id, Some(call.status)),
            SessionEvent::ToolCallUpdate(update) => (&update.tool_call_id, update.status),
            _ => return,
        };
        if matches!(
            status,
            Some(ToolCallStatus::Completed | ToolCallStatus::Failed)
        ) {
            // One that arrives already ended took no time we saw.
            if self.open.remove(id)
                && self.open.is_empty()
                && let Some(since) = self.since.take()
            {
                self.total += (now - since).max(0);
            }
            return;
        }
        if status.is_none() && !self.open.contains(id) {
            return;
        }
        if self.open.is_empty() {
            self.since = Some(now);
        }
        self.open.insert(id.clone());
    }

    /// What they ran for, up to `now` for those still open as the turn ends.
    pub fn total(&self, now: i64) -> i64 {
        self.total + self.since.map_or(0, |since| (now - since).max(0))
    }
}

/// A count kept: none of what is no number, or below none, rounded as JavaScript rounds.
fn whole(value: Option<&Json>) -> i64 {
    match value {
        Some(Json::Number(number)) if number.is_finite() && *number > 0.0 => {
            (number + 0.5).floor() as i64
        }
        _ => 0,
    }
}

/// Where a turn's commits went, as kept: each change by name, with a count above none.
fn changes_from(list: &[Json]) -> Vec<(String, i64)> {
    let change = |one: &Json| {
        let commits = whole(one.get("commits"));
        let name = one.text_of("name")?;
        (commits > 0).then(|| (name.to_owned(), commits))
    };
    list.iter().filter_map(change).collect()
}

/// A delivery's timings as the store keeps them; none for a turn before they were kept, or that hasn't ended.
pub fn timings_from(json: Option<&str>) -> Option<TurnTimings> {
    let kept = Json::parse(json?).ok()?;
    if !matches!(kept, Json::Fields(_) | Json::List(_)) {
        return None;
    }
    let part = |name: &str| whole(kept.get(name));
    let counted = |name: &str| match kept.get(name) {
        Some(Json::Number(_)) => Some(part(name)),
        _ => None,
    };
    let work = part("work");
    Some(TurnTimings {
        place: part("place"),
        session: part("session"),
        starting: match kept.text_of("starting") {
            Some("start") => Some(Starting::Start),
            Some("handover") => Some(Starting::Handover),
            _ => None,
        },
        work,
        tools: work.min(part("tools")),
        ready: counted("ready"),
        copies: counted("copies"),
        first: counted("first").map(|first| work.min(first)),
        changes: match kept.get("changes") {
            Some(Json::List(list)) => Some(changes_from(list)),
            _ => None,
        },
    })
}
