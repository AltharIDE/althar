//! The cards an agent leaves in its thread for the person to press, as both threads hold them: an issue it drafted, changes
//! to issues, a task the coordinator asks to move on, and a setting it changed (the renderer's `DraftCard`, `ChangesCard`,
//! `TaskAskOf` and `SettingChangeOf`). What was pressed stays pressed until its card comes back changed; what couldn't be
//! done is said under it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use althar_client::{Failed, Workspace};
use althar_contract::{Call, IssueChangesCard, IssueDraftCard, calls};
use futures_lite::future::{BoxedLocal, FutureExt};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::model::{Scope, State};
use crate::shared::cards::changes_card::{ChangesActions, ChangesCard};
use crate::shared::cards::draft_card::{DraftActions, DraftCard, DraftEdit};
use crate::shared::conversation::Conversation;
use crate::shared::conversation::model::{Head, command};

impl<T: Head> DraftActions for Conversation<T> {
    fn on_file(&self, draft_id: &str, revision: Option<i64>, at_once: bool) {
        self.file_issue_draft(draft_id, revision, at_once);
    }

    fn on_change(&self, draft_id: &str, edit: DraftEdit) -> BoxedLocal<()> {
        let sent = self.change_issue_draft(draft_id, &edit.title, &edit.body, &edit.labels);
        async move {
            sent.await;
        }
        .boxed_local()
    }

    fn on_discard(&self, draft_id: &str) {
        self.discard_issue_draft(draft_id);
    }

    fn on_prefer(&self, at_once: bool) {
        self.prefer_issue_cards(at_once);
    }
}

impl<T: Head> ChangesActions for Conversation<T> {
    fn on_apply(&self, changes_id: &str) {
        self.apply_issue_changes(changes_id);
    }

    fn on_discard(&self, changes_id: &str) {
        self.discard_issue_changes(changes_id);
    }

    fn on_prefer(&self, at_once: bool) {
        self.prefer_issue_cards(at_once);
    }
}

/// A press on a card, as it was then: over once it reads otherwise.
#[derive(Clone, Debug, Default)]
struct Pressed {
    on: Option<Value>,
    error: Option<String>,
}

/// The cards of one thread. Clones are the same.
#[derive(Clone)]
pub struct Cards(Rc<Inner>);

struct Inner {
    workspace: Rc<Workspace>,
    drafting: Rc<dyn DraftActions>,
    changing: Rc<dyn ChangesActions>,
    pressed: State<HashMap<String, Pressed>>,
    drafts: RefCell<HashMap<String, (IssueDraftCard, Rc<DraftCard>)>>,
    scope: Scope,
}

impl Cards {
    pub fn new<T: Head>(
        workspace: Rc<Workspace>,
        conversation: &Conversation<T>,
        scope: &Scope,
    ) -> Cards {
        Cards(Rc::new(Inner {
            workspace,
            drafting: Rc::new(conversation.clone()),
            changing: Rc::new(conversation.clone()),
            pressed: State::new(HashMap::new(), scope),
            drafts: RefCell::default(),
            scope: scope.clone(),
        }))
    }

    /// An issue drafted, saving until the runtime has what the person changed.
    pub fn draft(&self, id: &str, draft: &IssueDraftCard) -> Rc<DraftCard> {
        let mut drafts = self.0.drafts.borrow_mut();
        if let Some((was, card)) = drafts.get(id)
            && was == draft
        {
            return card.clone();
        }
        let card = Rc::new(DraftCard::new(
            draft.clone(),
            self.0.drafting.clone(),
            &self.0.scope,
        ));
        drafts.insert(id.to_owned(), (draft.clone(), card.clone()));
        card
    }

    pub fn changes(&self, changes: &IssueChangesCard) -> ChangesCard {
        ChangesCard::new(changes.clone(), self.0.changing.clone())
    }

    /// Whether a card was pressed and hasn't come back changed since.
    pub fn busy(&self, id: &str, card: &impl Serialize) -> bool {
        let was = self
            .0
            .pressed
            .read(|pressed| pressed.get(id).and_then(|pressed| pressed.on.clone()));
        was.is_some_and(|was| serde_json::to_value(card).is_ok_and(|now| now == was))
    }

    /// Why a press on a card didn't go.
    pub fn error(&self, id: &str) -> Option<String> {
        self.0
            .pressed
            .read(|pressed| pressed.get(id).and_then(|pressed| pressed.error.clone()))
    }

    fn press<C>(&self, id: &str, card: &impl Serialize, payload: Value)
    where
        C: Call + 'static,
        C::Payload: DeserializeOwned,
        C::Success: 'static,
    {
        let on = serde_json::to_value(card).ok();
        self.0.pressed.update(|pressed| {
            pressed.insert(id.to_owned(), Pressed { on, error: None });
        });
        let calls = self.0.workspace.calls().clone();
        let (pressed, id) = (self.0.pressed.clone(), id.to_owned());
        self.0.scope.detach(async move {
            let sent: Result<(), Failed> =
                async { calls.call::<C>(command::<C>(payload)?).await.map(|_| ()) }.await;
            if let Err(failed) = sent {
                pressed.update(|pressed| {
                    pressed.insert(
                        id,
                        Pressed {
                            on: None,
                            error: Some(failed.words()),
                        },
                    );
                });
            }
        });
    }

    /// Answers the coordinator asking to move a task on.
    pub fn answer_ask(&self, id: &str, card: &impl Serialize, yes: bool) {
        self.press::<calls::AnswerTaskAsk>(id, card, json!({ "itemId": id, "yes": yes }));
    }

    /// Answers a change to a setting that waits for the person.
    pub fn answer_setting(&self, id: &str, card: &impl Serialize, yes: bool) {
        self.press::<calls::AnswerSettingChange>(id, card, json!({ "itemId": id, "yes": yes }));
    }

    /// Puts back what a setting was.
    pub fn undo_setting(&self, id: &str, card: &impl Serialize) {
        self.press::<calls::UndoSettingChange>(id, card, json!({ "itemId": id }));
    }
}
