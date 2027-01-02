//! Where a task stands, in its card's one word for it, and the step it shows, worked out from all that says so.

use serde_json::Value;

use super::checks::Fixing;
use super::conflict::Conflict;
use super::task::Task;
use super::unshipped::Unshipped;
use crate::json::text;
use crate::merge_needs::Change;

/// What the card says of where a task stands, worked out before its phase, which is worked out from it.
pub struct Stands {
    /// One of its agents is on its way.
    pub busy: bool,
    /// An agent is on it, though between turns, or starting.
    pub on_it: bool,
    pub queued: bool,
    pub asked: bool,
    /// Its round over, Althar opens its next pull request by itself (ADR-034).
    pub opening: bool,
    pub drafting: bool,
    /// The coordinator's turn that made it is still open.
    pub made_in_open_turn: bool,
    pub setting_up: bool,
    pub unstarted: bool,
    pub between: bool,
    pub draft_waits: bool,
    pub held_waits: bool,
    pub unshipped: Option<Unshipped>,
    pub replied: Option<String>,
    /// Its checks are Althar's to see through; its own running, or those on a fix of its lead's.
    pub seeing: bool,
    pub checks_run: bool,
    pub fixing: Option<Fixing>,
    pub conflict: Option<Conflict>,
    /// What its pull request goes on to by itself, and whether Althar carries the merge the person asked for.
    pub goes: Option<&'static str>,
    pub carried: bool,
}

impl Stands {
    pub fn resolving(&self) -> Option<bool> {
        match self.conflict {
            Some(Conflict::Resolving { checks }) => Some(checks),
            _ => None,
        }
    }

    pub fn is(&self, conflict: &Conflict) -> bool {
        self.conflict.as_ref() == Some(conflict)
    }

    pub fn handed_back(&self) -> Option<&str> {
        match &self.conflict {
            Some(Conflict::HandedBack(why)) => Some(why),
            _ => None,
        }
    }

    pub fn phase(&self, task: &Task, reviewing: &Value, found: bool) -> &'static str {
        if task.is("abandoned") {
            return "settled";
        }
        if task.proposed() {
            return if task.starts_at.is_none() {
                "held"
            } else {
                "planned"
            };
        }
        // A call waiting on the person, and work under way, come before anything else (ADR-034).
        if task.waiting > 0 {
            return "waiting";
        }
        if self.busy || self.queued || self.resolving().is_some() || self.opening || self.asked {
            return "running";
        }
        // Drafted, its plan not yet proposed: nowhere on the board yet.
        if self.drafting {
            return "drafting";
        }
        // A review has no run: drafted, it is the person's to post; posted, and written to again, theirs to settle (ADR-051).
        let posted = !reviewing["posted"].is_null();
        if task.is("open") && (self.draft_waits || posted) {
            return "ready";
        }
        // Its lead finished with nothing drafted to post: nothing will post, so it is the person's, not stopped.
        if task.is("open") && reviewing["drafted"] == false && task.turns > 0 {
            return "ready";
        }
        // A review after one of its merges found something: the person's, whatever else of it stands.
        if found {
            return "ready";
        }
        // Held for Ship, it waits on the person's word, whatever its pushed head's checks say. Not while a run is under way.
        if self.held_waits && !task.run_is("running") {
            return "ready";
        }
        // Merged, it is settled, unless commits after its pull requests are in none yet, or its lead answered the person since.
        if task.is("done") {
            let settled = self.unshipped.is_none() && self.replied.is_none();
            return if settled { "settled" } else { "ready" };
        }
        // Failing checks its lead is told or at are its lead's, while they are (ADR-070): not once a conflict round whose
        // merge they fail on handed them back.
        let with_lead = self.fixing.as_ref().is_some_and(|fixing| fixing.with_lead)
            && self.handed_back().is_none();
        match task.run_state.as_deref() {
            Some("succeeded") => {
                let goes_on = self.checks_run
                    || with_lead
                    || self.is(&Conflict::Checking)
                    || self.is(&Conflict::Due)
                    || self.goes.is_some()
                    || self.carried;
                if goes_on { "running" } else { "ready" }
            }
            // Held for a reset, it carries on on its own: under way, not stopped.
            None | Some("running")
                if self.on_it
                    || task.held.is_some()
                    || self.setting_up
                    || self.unstarted
                    || self.between =>
            {
                "running"
            }
            _ => "stopped",
        }
    }

    /// The step a card shows, its run's own first: resolving a conflict, or fixing the checks on the merge, is one of its own
    /// while it lasts.
    pub fn step(&self, task: &Task, phase: &str, shown: Option<&Change>) -> Option<String> {
        if task.step.is_some() || phase != "running" {
            return task.step.clone();
        }
        let untold = self.fixing.as_ref().is_some_and(|fixing| fixing.untold);
        let on_it = self.fixing.as_ref().is_some_and(|fixing| fixing.on_it);
        let step = if let Some(checks) = self.resolving() {
            if checks { "checks" } else { "conflict" }
        } else if self.is(&Conflict::Due) {
            "conflict"
        } else if self.is(&Conflict::Checking) && !self.busy {
            "checks_running"
        } else if (self.seeing && !untold) || on_it {
            // Only while its lead is on them: failing checks it was never told are nobody's yet.
            if self.busy || !self.checks_run {
                "checks"
            } else {
                "checks_running"
            }
        } else if self.asked {
            "implement"
        } else if let Some(goes) = self.goes {
            goes
        } else if self.carried {
            carried_step(shown)
        } else {
            return None;
        };
        Some(step.to_owned())
    }
}

/// The step a task shows while Althar carries the merge the person asked for: in its merge queue, its checks running, else
/// merging.
fn carried_step(shown: Option<&Change>) -> &'static str {
    let said = |key: &str| shown.and_then(|shown| shown.get(key));
    if said("queued") == Some(&Value::Bool(true)) {
        "merge_queue"
    } else if said("checks").is_some_and(|checks| text(checks, "outcome") == "running") {
        "checks_running"
    } else {
        "merging"
    }
}
