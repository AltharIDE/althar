//! What the coordinator is asked when the person wants a draft with no plan planned, from its card in the thread or its
//! card on the board: it plans it, or says why it can't (the renderer's `shared/composer/planIt.ts`).

use std::collections::BTreeMap;

use althar_contract::ThreadItem;
use althar_words::words;

/// The words the coordinator is asked in.
pub fn plan_it(title: &str, slug: &str) -> String {
    words().app.conversation.plan_it.message(title, slug)
}

/// Where a message the person sent stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputState {
    Queued,
    Delivered,
    Superseded,
    Withdrawn,
}

/// The coordinator's session, as far as an ask is concerned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskSession {
    pub turn_running: bool,
    pub turn_ended_at: Option<String>,
}

/// Whether a draft's plan, asked for at `asked_at` (ms), is still on its way: its message, `said` as the thread has it,
/// not there yet or waiting its turn, or taken by a turn not over. The session keeps when its last turn ended, not when
/// it began, so the ask is over once it was taken, no turn runs and one ended since it was asked. A message taken back
/// is no ask. Then its card offers Plan it again, where no plan came.
pub fn plan_still_asked(
    asked_at: f64,
    said: Option<Option<InputState>>,
    session: Option<&AskSession>,
) -> bool {
    match said {
        // Not in the thread yet, or waiting its turn.
        None | Some(Some(InputState::Queued)) => return true,
        Some(Some(InputState::Withdrawn | InputState::Superseded)) => return false,
        Some(_) => {}
    }
    let Some(session) = session else { return true };
    if session.turn_running {
        return true;
    }
    let ended = session
        .turn_ended_at
        .as_deref()
        .and_then(|at| at.parse::<jiff::Timestamp>().ok())
        .map_or(f64::NAN, |at| at.as_millisecond() as f64);
    // `ended >= asked_at` is false for NaN: no end known, the ask is still on its way.
    !matches!(
        ended.partial_cmp(&asked_at),
        Some(std::cmp::Ordering::Greater | std::cmp::Ordering::Equal)
    )
}

/// A draft's plan as the person asked for it: when, of which task, the message so worded already in the thread then (an
/// earlier ask's, not this one), and whether this one's message was in the thread since. Kept from the press until the
/// ask is over, then let go, so neither a later turn nor the thread cleared from view says anything of it.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanAsk {
    pub at: f64,
    pub title: String,
    pub slug: String,
    pub before: Option<String>,
    pub seen: bool,
}

/// The person's message asking for a draft's plan, the newest so worded, as the thread has it; not the one there
/// `before`. Gives its id and where it stands.
pub fn plan_ask_in(
    items: &[ThreadItem],
    title: &str,
    slug: &str,
    before: Option<&str>,
) -> Option<(String, Option<InputState>)> {
    let asked = plan_it(title, slug);
    for item in items.iter().rev() {
        let ThreadItem::UserMessageItem(message) = item else {
            continue;
        };
        if message.content.text != asked {
            continue;
        }
        if before == Some(message.id.as_str()) {
            return None;
        }
        let state = message
            .input
            .as_ref()
            .and_then(|input| match input.state.as_str() {
                "queued" => Some(InputState::Queued),
                "delivered" => Some(InputState::Delivered),
                "superseded" => Some(InputState::Superseded),
                "withdrawn" => Some(InputState::Withdrawn),
                _ => None,
            });
        return Some((message.id.clone(), state));
    }
    None
}

/// Where an ask stands now: still on its way or over, and whether its message was ever in the thread. Seen, then gone
/// from the thread as it shows (cleared from view), the coordinator's turns alone say whether it is over.
pub fn plan_ask_now(
    ask: &PlanAsk,
    items: &[ThreadItem],
    session: Option<&AskSession>,
) -> (bool, bool) {
    let said = plan_ask_in(items, &ask.title, &ask.slug, ask.before.as_deref());
    let seen = ask.seen || said.is_some();
    let standing = match (&said, seen) {
        // Seen, then gone from the thread: the turns alone say.
        (None, true) => plan_still_asked(ask.at, Some(None), session),
        (None, false) => plan_still_asked(ask.at, None, session),
        (Some((_, state)), _) => plan_still_asked(ask.at, Some(*state), session),
    };
    (standing, seen)
}

/// The drafts whose plan the person asked for, by task, each from the press until its ask is over: Plan it comes back
/// where the ask wasn't sent, or once the coordinator's turn that took it is over and no plan came. Let go then, so a
/// later turn hides nothing again; and its message once seen, a thread cleared from view leaves it to the turns.
#[derive(Default)]
pub struct PlansAsked {
    asks: BTreeMap<String, PlanAsk>,
}

impl PlansAsked {
    pub fn new() -> PlansAsked {
        PlansAsked::default()
    }

    /// Reads the asks again as the thread or the session moves: those over are let go, those whose message was seen so
    /// noted (the renderer's effect).
    pub fn see(&mut self, items: &[ThreadItem], session: Option<&AskSession>) {
        let mut changed: Vec<(String, Option<PlanAsk>)> = Vec::new();
        for (task_id, ask) in &self.asks {
            let (still, seen) = plan_ask_now(ask, items, session);
            if still && seen == ask.seen {
                continue;
            }
            changed.push((
                task_id.clone(),
                still.then(|| PlanAsk {
                    seen: true,
                    ..ask.clone()
                }),
            ));
        }
        for (task_id, ask) in changed {
            match ask {
                Some(ask) => self.asks.insert(task_id, ask),
                None => self.asks.remove(&task_id),
            };
        }
    }

    /// The person asked for a task's plan, at `now` (ms).
    pub fn ask(&mut self, items: &[ThreadItem], task_id: &str, title: &str, slug: &str, now: f64) {
        let before = plan_ask_in(items, title, slug, None).map(|(id, _)| id);
        self.asks.insert(
            task_id.to_owned(),
            PlanAsk {
                at: now,
                title: title.to_owned(),
                slug: slug.to_owned(),
                before,
                seen: false,
            },
        );
    }

    /// The ask wasn't sent: it is no ask.
    pub fn unask(&mut self, task_id: &str) {
        self.asks.remove(task_id);
    }

    /// Whether a task's plan is asked for and still on its way.
    pub fn asked(&self, items: &[ThreadItem], session: Option<&AskSession>, task_id: &str) -> bool {
        self.asks
            .get(task_id)
            .is_some_and(|ask| plan_ask_now(ask, items, session).0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(running: bool, ended: Option<&str>) -> AskSession {
        AskSession {
            turn_running: running,
            turn_ended_at: ended.map(str::to_owned),
        }
    }

    #[test]
    fn an_ask_is_on_its_way_until_it_was_taken_and_a_turn_ended_after_it() {
        let at = 1_700_000_000_000.0;
        // Not in the thread yet, or waiting its turn.
        assert!(plan_still_asked(at, None, None));
        assert!(plan_still_asked(at, Some(Some(InputState::Queued)), None));
        // Taken back, or superseded: no ask.
        assert!(!plan_still_asked(
            at,
            Some(Some(InputState::Withdrawn)),
            None
        ));
        assert!(!plan_still_asked(
            at,
            Some(Some(InputState::Superseded)),
            None
        ));
        // Taken: on its way while a turn runs, or none has ended since.
        let delivered = Some(Some(InputState::Delivered));
        assert!(plan_still_asked(at, delivered, Some(&session(true, None))));
        assert!(plan_still_asked(at, delivered, Some(&session(false, None))));
        assert!(plan_still_asked(
            at,
            delivered,
            Some(&session(false, Some("2023-01-01T00:00:00Z")))
        ));
        assert!(!plan_still_asked(
            at,
            delivered,
            Some(&session(false, Some("2030-01-01T00:00:00Z")))
        ));
    }
}
