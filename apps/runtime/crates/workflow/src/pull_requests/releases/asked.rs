//! What a release tool would do on the person's word, before the errands decide whether it is done at all (`actionIn`,
//! packages/runtime/src/workflow/pullRequests/coordinatorReleases.ts).

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_record::json::Json;

use crate::errands::taking::{Asked, Fresh, Now, Takes, ToDo};
use crate::outward::lost;

/// What is asked for: on what, how, and what does it.
pub(crate) struct Wanted {
    /// What it acts on, as an errand's step names it.
    pub target: String,
    /// The branch it goes into, where it binds one.
    pub branch: Option<String>,
    /// What it asks for, exactly as a step that keeps it does.
    pub request: Json,
    /// The same may come again and need doing again, as a tag someone deleted is asked for again, or a rerun waits on its
    /// approval anew.
    pub recurs: bool,
    pub by: Box<dyn Takes>,
}

impl Wanted {
    /// It as the errands take it from `tool`, on the word `given` names: the person's message in this turn, or an open errand's
    /// step.
    pub fn on_word(self, tool: &'static str, given: &Json) -> ToDo {
        let named = |name: &str| given.text_of(name).map(str::to_owned);
        let asked = Asked {
            tool,
            message: named("message"),
            errand: named("errand"),
            step: named("step"),
            target: self.target,
            head: None,
            branch: self.branch,
            request: self.request,
            recurs: self.recurs,
            lands_within: None,
        };
        ToDo { asked, by: self.by }
    }
}

/// A fresh read that says no more than how it stands.
pub(super) fn fresh(now: Now) -> Fresh {
    Fresh {
        now,
        head: None,
        branch: None,
        pushed_by: None,
        reason: None,
        answer: None,
    }
}

/// Done already, by whoever.
pub(super) fn done(answer: String) -> Fresh {
    Fresh {
        answer: Some(answer),
        ..fresh(Now::Done)
    }
}

/// Not to be done yet, and why.
pub(super) fn waiting(reason: String) -> Fresh {
    Fresh {
        reason: Some(reason),
        ..fresh(Now::Waiting)
    }
}

/// What the host's refusal of an action means for its receipt: a refusal in its words (taken, forbidden, not there) changed
/// nothing; one with no answer, or one Althar couldn't read, may have, and is read back first.
pub(super) fn told(failed: ConnectorFailed) -> ConnectorFailed {
    let is_no = matches!(
        failed.reason,
        Reason::Rejected | Reason::Forbidden | Reason::NotFound | Reason::Unauthorized
    );
    if lost(&failed) || !is_no {
        return failed;
    }
    ConnectorFailed {
        message: format!("The code host said: {}", failed.message),
        ..failed
    }
}

/// The same of what a host does in several calls: refused half way, some of it may be done, and it is read back.
pub(super) fn half_done(failed: ConnectorFailed) -> ConnectorFailed {
    let reason = match failed.undone {
        true => failed.reason,
        false => Reason::Unreachable,
    };
    ConnectorFailed { reason, ..failed }
}
