//! The accounts read again as a card about a usage limit shows (the renderer's `useFreshOptions`): one may have run out
//! since the window read them, the one the card is about included; and once more as the soonest of those out is back, so
//! it can be picked.

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::Workspace;
use althar_client::reads::{Again, keys};
use althar_contract::{AgentStatus, Lane, ThreadSnapshot};
use jiff::Timestamp;

use crate::model::{Scope, Task};

/// A timer waits no longer than this, in ms: one that would is set again as the screen draws then.
const LONGEST: i64 = 24 * 60 * 60 * 1000;

pub struct FreshLimits {
    workspace: Rc<Workspace>,
    scope: Scope,
    /// The card showing, by what it is about.
    shown: RefCell<Option<String>>,
    /// When the soonest is back, and the read made then.
    back: RefCell<Option<(Timestamp, Task)>>,
}

impl FreshLimits {
    pub fn new(workspace: Rc<Workspace>, scope: &Scope) -> FreshLimits {
        FreshLimits {
            workspace,
            scope: scope.clone(),
            shown: RefCell::default(),
            back: RefCell::default(),
        }
    }

    /// Reads what the card showing needs, as the task stands now: called as its screen draws.
    pub fn look(&self, head: &ThreadSnapshot, agents: &[AgentStatus], now: Timestamp) {
        let shows = shown_of(head);
        let moved = *self.shown.borrow() != shows;
        if moved {
            self.shown.replace(shows.clone());
            if shows.is_some() {
                read(&self.workspace);
            }
        }
        let back = shows.and_then(|_| soonest_back(agents, now));
        if self.back.borrow().as_ref().map(|(at, _)| *at) == back {
            return;
        }
        let waiting = back.map(|at| {
            let ms = (at.as_millisecond() - now.as_millisecond()).clamp(0, LONGEST) + 1000;
            let (scope, workspace) = (self.scope.clone(), self.workspace.clone());
            let slept = self.scope.spawn(async move {
                scope.sleep(ms as u64).await;
                read(&workspace);
                scope.changed();
            });
            (at, slept)
        });
        self.back.replace(waiting);
    }
}

fn read(workspace: &Workspace) {
    let key = keys::status().key;
    (workspace.reads()).invalidate(&key, Again::Shown, Lane::Background);
}

/// What the card about a limit is about: the call, or the limit the step waits out; none where none shows.
fn shown_of(head: &ThreadSnapshot) -> Option<String> {
    let asked = head
        .attention
        .iter()
        .find(|call| {
            (call.stuck.as_ref()).is_some_and(|stuck| stuck.limit.is_some())
        })
        .map(|call| call.id.clone());
    asked.or_else(|| {
        let waits = head.task.waits.as_ref()?;
        (head.attention.is_empty()).then(|| format!("{}:{}", waits.agent_id, waits.until))
    })
}

/// When the first of the accounts out of usage has it again.
fn soonest_back(agents: &[AgentStatus], now: Timestamp) -> Option<Timestamp> {
    agents
        .iter()
        .flat_map(|agent| &agent.accounts)
        .filter_map(|account| account.out_until.as_deref()?.parse::<Timestamp>().ok())
        .filter(|at| *at > now)
        .min()
}

#[cfg(test)]
mod tests {
    use super::*;
    use althar_contract::AccountStatus;

    #[test]
    fn the_soonest_account_back_is_the_first_still_out() {
        let out = |until: &str| AccountStatus {
            out_until: Some(until.to_owned()),
            ..AccountStatus::default()
        };
        let agent = AgentStatus {
            accounts: vec![
                out("2026-01-01T09:00:00Z"),
                out("2026-01-01T12:00:00Z"),
                out("2026-01-01T11:00:00Z"),
                AccountStatus::default(),
            ],
            ..AgentStatus::default()
        };
        let now = "2026-01-01T10:00:00Z".parse().unwrap();
        assert_eq!(
            soonest_back(&[agent], now),
            Some("2026-01-01T11:00:00Z".parse().unwrap())
        );
        assert_eq!(soonest_back(&[], now), None);
    }
}
