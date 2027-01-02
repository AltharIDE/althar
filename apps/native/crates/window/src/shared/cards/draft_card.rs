//! An issue the coordinator or a task's lead drafted, in their thread (the renderer's `shared/cards/DraftCard.tsx`): the
//! tracker and where it goes there, what it says and what else it is filed with, and where it stands. Nothing is filed
//! until the person files it here; they can change it first, or discard it; or file it and every later one at once, which
//! the coordinator keeps as a note. Once filed, its key and its link, and what its tracker left off; filed at once, a way
//! to be asked first again. Filed and waiting for its tracker, its turn or the time the tracker said. Not filed, why, and
//! filing it again; perhaps filed, its answer lost, a word to look on the tracker before filing again.

use std::rc::Rc;

use althar_contract::{IssueChangeLine, IssueDraftCard, IssueDraftState, IssuePriority};
use althar_words::words;
use futures_lite::future::BoxedLocal;
use jiff::Timestamp;

use crate::model::{Scope, State};
use crate::shared::words::clock;
use crate::shared::words::{Brand, product_brand};

/// What the person edited on a draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftEdit {
    pub title: String,
    pub body: String,
    pub labels: Vec<String>,
}

/// What the person's presses on a card go to.
pub trait DraftActions {
    /// Files it as its card shows it: the draft's revision, which the runtime refuses where it changed since; `at_once`,
    /// and once it went, the rest at once from now on.
    fn on_file(&self, draft_id: &str, revision: Option<i64>, at_once: bool);
    /// Changes what it says: whether it went through.
    fn on_change(&self, draft_id: &str, edit: DraftEdit) -> BoxedLocal<bool>;
    fn on_discard(&self, draft_id: &str);
    /// Issues filed and changed at once from now on, or each on a card first: said to the coordinator.
    fn on_prefer(&self, at_once: bool);
}

/// What else an issue is filed with, as its card says it: Project: Q4 launch, Assignees: Sam, Ana.
pub fn detail_of(line: &IssueChangeLine) -> String {
    let said = &words().app.conversation.draft_card;
    match line {
        IssueChangeLine::Labels(add) => {
            let name = if add.field.as_str() == "labels" {
                said.names.labels
            } else {
                said.names.assignees
            };
            let values: Vec<&str> = add.add.iter().map(String::as_str).collect();
            said.detail(name, &said.values(&values))
        }
        IssueChangeLine::Status(status) => {
            let names = &said.names;
            let field = status.field.as_str();
            let named = match field {
                "status" => names.status,
                "assignee" => names.assignee,
                "project" => names.project,
                "milestone" => names.milestone,
                "cycle" => names.cycle,
                "parent" => names.parent,
                "estimate" => names.estimate,
                "type" => names.r#type,
                "components" => names.components,
                "due" => names.due,
                other => other,
            };
            said.detail(named, status.to.as_deref().unwrap_or(said.none))
        }
    }
}

/// A priority as trackers show it; none shows nothing.
pub fn priority_of(priority: IssuePriority) -> Option<&'static str> {
    let said = &words().app.conversation.draft_card.priorities;
    match priority {
        IssuePriority::Urgent => Some(said.urgent),
        IssuePriority::High => Some(said.high),
        IssuePriority::Medium => Some(said.medium),
        IssuePriority::Low => Some(said.low),
        IssuePriority::None => None,
    }
}

/// An issue drafted, and what its buttons do.
pub struct DraftCard {
    draft: IssueDraftCard,
    actions: Rc<dyn DraftActions>,
    /// A change saved shows as saving until the runtime has it; its card then reads it back.
    saving: State<bool>,
    /// The runtime didn't take the last change saved: the form stays on what the person wrote.
    refused: State<bool>,
    scope: Scope,
}

impl DraftCard {
    pub fn new(draft: IssueDraftCard, actions: Rc<dyn DraftActions>, scope: &Scope) -> DraftCard {
        DraftCard {
            draft,
            actions,
            saving: State::new(false, scope),
            refused: State::new(false, scope),
            scope: scope.clone(),
        }
    }

    pub fn mark(&self) -> Brand {
        product_brand(self.draft.product)
    }

    /// What it is filed with, each as a line: its priority is its own.
    pub fn details(&self) -> Vec<String> {
        self.draft.fields.iter().flatten().map(detail_of).collect()
    }

    /// Its priority as trackers show it; none where it has none.
    pub fn priority(&self) -> Option<&'static str> {
        self.draft.priority.and_then(priority_of)
    }

    pub fn left_off(&self) -> &[String] {
        self.draft.left_off.as_deref().unwrap_or_default()
    }

    pub fn direct(&self) -> bool {
        self.draft.direct == Some(true)
    }

    pub fn state(&self) -> IssueDraftState {
        self.draft.state
    }

    /// When it waits until, as a clock says it.
    pub fn waiting_until(&self, now: Timestamp) -> Option<String> {
        self.draft
            .waiting_until
            .as_deref()
            .map(|until| clock(until, now))
    }

    pub fn saving(&self) -> bool {
        *self.saving.get()
    }

    pub fn refused(&self) -> bool {
        *self.refused.get()
    }

    pub fn file(&self) {
        self.actions
            .on_file(&self.draft.draft_id, self.draft.revision, false);
    }

    /// Saves what the person changed: saving until the runtime has it.
    pub fn change(&self, edit: DraftEdit) {
        self.saving.set(true);
        let (done, saving, refused) = (
            self.actions.on_change(&self.draft.draft_id, edit),
            self.saving.clone(),
            self.refused.clone(),
        );
        self.scope.detach(async move {
            refused.set(!done.await);
            saving.set(false);
        });
    }

    pub fn discard(&self) {
        self.actions.on_discard(&self.draft.draft_id);
    }

    /// Filed at once from now on: this one too, and the rest only once it went.
    pub fn always_at_once(&self) {
        self.actions
            .on_file(&self.draft.draft_id, self.draft.revision, true);
    }

    pub fn always_ask(&self) {
        self.actions.on_prefer(false);
    }
}
