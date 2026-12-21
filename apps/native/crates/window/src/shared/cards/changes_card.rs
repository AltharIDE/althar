//! Changes to issues on the person's trackers, in the thread of whoever proposed them: the coordinator, a task's lead, or
//! Althar as a task's pull request opened or merged (the renderer's `shared/cards/ChangesCard.tsx`). Nothing changes until
//! the person applies them here, or discards them, or applies them and every later change at once, which the coordinator
//! keeps as a note; a comment or a link, and changes made at once, show as a line, those made at once with a way to be
//! asked first again.

use std::rc::Rc;

use althar_contract::{
    IssueChangeLine, IssueChangeLineStatusField, IssueChangeState, IssueChangesCard,
};

use crate::shared::words::{Brand, product_brand};

/// What the person's presses on a card go to.
pub trait ChangesActions {
    fn on_apply(&self, changes_id: &str);
    fn on_discard(&self, changes_id: &str);
    /// Issues filed and changed at once from now on, or each on a card first: said to the coordinator.
    fn on_prefer(&self, at_once: bool);
}

/// One issue on the card.
// kit: coordinator/IssueChanges once ported
#[derive(Clone, Debug, PartialEq)]
pub struct IssueRow {
    pub mark: Brand,
    pub source: String,
    pub key: String,
    pub href: String,
    pub title: String,
    pub from: Option<String>,
    pub became: Option<String>,
    pub changes: Vec<IssueChangeLine>,
    pub applied: Option<bool>,
    pub error: Option<String>,
}

/// Whether a card was changed at once by an agent, as the person prefers: not a comment or link, which always are, nor a
/// task's issue moved with its pull request.
pub fn made_at_once(changes: &IssueChangesCard) -> bool {
    changes.direct
        && changes.note_url.is_none()
        && changes.issues.iter().any(|issue| {
            issue.changes.iter().any(|line| match line {
                IssueChangeLine::Status(status) => !matches!(
                    status.field,
                    IssueChangeLineStatusField::Comment | IssueChangeLineStatusField::Link
                ),
                _ => true,
            })
        })
}

/// A card of changes to issues, and what its buttons do.
pub struct ChangesCard {
    changes: IssueChangesCard,
    actions: Rc<dyn ChangesActions>,
}

impl ChangesCard {
    pub fn new(changes: IssueChangesCard, actions: Rc<dyn ChangesActions>) -> ChangesCard {
        ChangesCard { changes, actions }
    }

    pub fn issues(&self) -> Vec<IssueRow> {
        self.changes
            .issues
            .iter()
            .map(|issue| IssueRow {
                mark: product_brand(issue.product),
                source: issue.tracker.clone(),
                key: issue.key.clone(),
                href: issue.url.clone(),
                title: issue.title.clone(),
                from: issue.from.clone(),
                became: issue.became.clone(),
                changes: issue.changes.clone(),
                applied: issue.applied,
                error: issue.error.clone(),
            })
            .collect()
    }

    pub fn note(&self) -> Option<&str> {
        self.changes.note.as_deref()
    }

    pub fn note_href(&self) -> Option<&str> {
        self.changes.note_url.as_deref()
    }

    /// The task it is for, where it names one.
    pub fn task(&self) -> Option<&str> {
        self.changes.task.as_deref().filter(|task| !task.is_empty())
    }

    pub fn state(&self) -> IssueChangeState {
        self.changes.state
    }

    pub fn apply(&self) {
        self.actions.on_apply(&self.changes.changes_id);
    }

    pub fn discard(&self) {
        self.actions.on_discard(&self.changes.changes_id);
    }

    /// Changed at once from now on: these too.
    pub fn always_at_once(&self) {
        self.actions.on_apply(&self.changes.changes_id);
        self.actions.on_prefer(true);
    }

    /// Whether it offers to ask first again, as it was changed at once by an agent.
    pub fn offers_always_ask(&self) -> bool {
        made_at_once(&self.changes)
    }

    pub fn always_ask(&self) {
        if self.offers_always_ask() {
            self.actions.on_prefer(false);
        }
    }
}
