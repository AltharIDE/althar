//! The limits on agents messaging and waking each other across people. Between one person's own agents (their
//! coordinator and their leads) none of this applies. Across people a message can wake the other agent, which then runs
//! on its own person's plan, so these keep that from becoming a way to spend someone else's plan or to loop.
//!
//! A message is never lost to a limit: past one, it waits for the other agent's next run instead of waking it. Only a
//! duplicate, an over-long message or one past the hop limit is refused.

use std::collections::HashSet;

use serde::{Serialize, Serializer};

use crate::js;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WakeLimits {
    /// Wakes from one agent to the same person's agents in an hour.
    pub per_pair_per_hour: f64,
    /// Wakes from teammates' agents a person's agents take in a day.
    pub per_person_per_day: f64,
    /// How many agents a chain of wakes may pass through before it stops.
    pub max_hops: f64,
    pub max_length: f64,
    /// The same text from the same agent to the same person within this is one message.
    pub duplicate_window_ms: f64,
}

pub const DEFAULT_WAKE_LIMITS: WakeLimits = WakeLimits {
    per_pair_per_hour: 6.0,
    per_person_per_day: 30.0,
    max_hops: 3.0,
    max_length: 2_000.0,
    duplicate_window_ms: 10.0 * 60_000.0,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentRef {
    pub person: String,
    /// The coordinator's or a lead's session, as the home names it.
    pub agent: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub from: AgentRef,
    pub to: AgentRef,
    pub text: String,
    /// How many agents woke one another before this one: zero for a message an agent starts on its own.
    pub hops: f64,
    pub at: f64,
}

/// A wake already delivered, as the home keeps it.
#[derive(Clone, Debug, PartialEq)]
pub struct Delivered {
    pub from_agent: String,
    pub to_person: String,
    pub text: String,
    pub at: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Receiver {
    /// People whose agents this person has muted.
    pub muted: HashSet<String>,
    /// The person has a cap on how much of their plan teammates' agents may use, and it is reached.
    pub cap_reached: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Wait {
    PairLimit,
    DailyLimit,
    Muted,
    CapReached,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Refuse {
    Duplicate,
    TooLong,
    TooManyHops,
    Empty,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WakeDecision {
    Wake,
    Wait(Wait),
    Refuse(Refuse),
}

impl Serialize for WakeDecision {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        #[serde(tag = "deliver", content = "reason", rename_all = "snake_case")]
        enum Wire {
            Wait(Wait),
            Refuse(Refuse),
        }
        #[derive(Serialize)]
        struct Woken {
            deliver: &'static str,
        }
        match *self {
            WakeDecision::Wake => Woken { deliver: "wake" }.serialize(serializer),
            WakeDecision::Wait(reason) => Wire::Wait(reason).serialize(serializer),
            WakeDecision::Refuse(reason) => Wire::Refuse(reason).serialize(serializer),
        }
    }
}

const HOUR: f64 = 60.0 * 60_000.0;
const DAY: f64 = 24.0 * HOUR;

/// Text as two messages are compared: trimmed, its runs of space one space, in lower case.
fn same(text: &str) -> String {
    js::trim(text)
        .split(js::is_space)
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

pub fn decide_wake(
    message: &Message,
    history: &[Delivered],
    receiver: &Receiver,
    limits: &WakeLimits,
) -> WakeDecision {
    if js::trim(&message.text).is_empty() {
        return WakeDecision::Refuse(Refuse::Empty);
    }
    if message.from.person == message.to.person {
        return WakeDecision::Wake;
    }
    if js::len(&message.text) as f64 > limits.max_length {
        return WakeDecision::Refuse(Refuse::TooLong);
    }
    if message.hops >= limits.max_hops {
        return WakeDecision::Refuse(Refuse::TooManyHops);
    }
    let to_person: Vec<&Delivered> = history
        .iter()
        .filter(|entry| entry.to_person == message.to.person)
        .collect();
    let from_this: Vec<&&Delivered> = to_person
        .iter()
        .filter(|entry| entry.from_agent == message.from.agent)
        .collect();
    let text = same(&message.text);
    if from_this.iter().any(|entry| {
        message.at - entry.at < limits.duplicate_window_ms && same(&entry.text) == text
    }) {
        return WakeDecision::Refuse(Refuse::Duplicate);
    }
    if receiver.muted.contains(&message.from.person) {
        return WakeDecision::Wait(Wait::Muted);
    }
    if receiver.cap_reached {
        return WakeDecision::Wait(Wait::CapReached);
    }
    if from_this
        .iter()
        .filter(|entry| message.at - entry.at < HOUR)
        .count() as f64
        >= limits.per_pair_per_hour
    {
        return WakeDecision::Wait(Wait::PairLimit);
    }
    if to_person
        .iter()
        .filter(|entry| message.at - entry.at < DAY)
        .count() as f64
        >= limits.per_person_per_day
    {
        return WakeDecision::Wait(Wait::DailyLimit);
    }
    WakeDecision::Wake
}

/// What an agent woken by a teammate's agent may do on that request alone, without its own person's word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnRequest {
    Answer,
    Share,
    AgreeOrder,
    ChangeWork,
}

/// Answering and sharing are free. Agreeing on order (holding its own next start, waiting for the other task) is
/// allowed unless the person turned it off, because it is easy to undo. Changing the person's work never is.
pub fn may_on_request(action: OnRequest, agents_agree_order: bool) -> bool {
    match action {
        OnRequest::Answer | OnRequest::Share => true,
        OnRequest::AgreeOrder => agents_agree_order,
        OnRequest::ChangeWork => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: f64 = 1_764_158_400_000.0;

    fn message(text: &str) -> Message {
        Message {
            from: AgentRef {
                person: "ana".into(),
                agent: "ana-coordinator".into(),
            },
            to: AgentRef {
                person: "ben".into(),
                agent: "ben-coordinator".into(),
            },
            text: text.into(),
            hops: 0.0,
            at: AT,
        }
    }

    fn sent(n: usize, minutes_ago: f64) -> Vec<Delivered> {
        (0..n)
            .map(|i| Delivered {
                from_agent: "ana-coordinator".into(),
                to_person: "ben".into(),
                text: format!("message {i}"),
                at: AT - minutes_ago * 60_000.0,
            })
            .collect()
    }

    #[test]
    fn waits_past_the_limits_and_refuses_repeats() {
        let open = Receiver::default();
        let ask = |history: &[Delivered]| {
            decide_wake(
                &message("When does Saved carts land?"),
                history,
                &open,
                &DEFAULT_WAKE_LIMITS,
            )
        };
        assert_eq!(ask(&[]), WakeDecision::Wake);
        assert_eq!(ask(&sent(6, 30.0)), WakeDecision::Wait(Wait::PairLimit));
        assert_eq!(ask(&sent(6, 61.0)), WakeDecision::Wake);
        let repeat = [Delivered {
            from_agent: "ana-coordinator".into(),
            to_person: "ben".into(),
            text: "  when does saved\u{A0}carts   land? ".into(),
            at: AT - 60_000.0,
        }];
        assert_eq!(ask(&repeat), WakeDecision::Refuse(Refuse::Duplicate));
        assert_eq!(
            decide_wake(&message("\u{FEFF} "), &[], &open, &DEFAULT_WAKE_LIMITS),
            WakeDecision::Refuse(Refuse::Empty)
        );
        assert_eq!(
            decide_wake(
                &message(&"😀".repeat(1_001)),
                &[],
                &open,
                &DEFAULT_WAKE_LIMITS
            ),
            WakeDecision::Refuse(Refuse::TooLong)
        );
    }

    #[test]
    fn says_its_decisions_as_the_wire_has_them() {
        assert_eq!(
            serde_json::to_string(&WakeDecision::Wake).unwrap(),
            r#"{"deliver":"wake"}"#
        );
        assert_eq!(
            serde_json::to_string(&WakeDecision::Wait(Wait::PairLimit)).unwrap(),
            r#"{"deliver":"wait","reason":"pair_limit"}"#
        );
        assert!(!may_on_request(OnRequest::ChangeWork, true));
        assert!(!may_on_request(OnRequest::AgreeOrder, false));
    }
}
