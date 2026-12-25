//! The cards an agent leaves in its thread for the person to press, as both threads hold them: an issue it drafted, changes
//! to issues, a task the coordinator asks to move on, and a setting it changed (the renderer's `DraftCard`, `ChangesCard`,
//! `TaskAskOf` and `SettingChangeOf`). What was pressed stays pressed until its card comes back changed; what couldn't be
//! done is said under it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use althar_client::{Failed, Workspace};
use althar_contract::{
    Call, IssueChangesCard, IssueDraftCard, NoticeItemContentOfferBringIn, ReviewVerdict, calls,
};
use futures_lite::future::BoxedLocal;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::features::elsewhere::not_brought_in::NotBroughtInOf;
use crate::features::team::offer::ReviewOffers;
use crate::model::{Scope, State};
use crate::shared::cards::changes_card::{ChangesActions, ChangesCard};
use crate::shared::cards::draft_card::{DraftActions, DraftCard, DraftEdit};
use crate::shared::cards::run_of::{RunOutput, RunOutputModel};
use crate::shared::conversation::Conversation;
use crate::shared::conversation::model::{Head, command};

impl<T: Head> DraftActions for Conversation<T> {
    fn on_file(&self, draft_id: &str, revision: Option<i64>, at_once: bool) {
        self.file_issue_draft(draft_id, revision, at_once);
    }

    fn on_change(&self, draft_id: &str, edit: DraftEdit) -> BoxedLocal<bool> {
        self.change_issue_draft(draft_id, &edit.title, &edit.body, &edit.labels)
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

/// What the person does to a review its lead drafted.
trait ReviewActions {
    fn change(&self, draft_id: &str, edit: Value) -> BoxedLocal<bool>;
    fn post(&self, draft_id: &str, revision: Option<i64>, automation: Option<&str>);
    fn discard(&self, draft_id: &str);
}

impl<T: Head> ReviewActions for Conversation<T> {
    fn change(&self, draft_id: &str, edit: Value) -> BoxedLocal<bool> {
        self.change_review_draft(draft_id, edit)
    }

    fn post(&self, draft_id: &str, revision: Option<i64>, automation: Option<&str>) {
        self.post_review(draft_id, revision, automation);
    }

    fn discard(&self, draft_id: &str) {
        self.discard_review(draft_id);
    }
}

/// What the person chose of a review drafted, shown until the change is read back.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reviewing {
    pub verdict: Option<ReviewVerdict>,
    /// The comments kept, or dropped, by their ids.
    pub kept: HashMap<String, bool>,
    /// Its words are being saved.
    pub saving: bool,
    /// The last of them saved didn't go through: the form stays on what the person wrote.
    pub refused: bool,
}

/// Auto's move of a lead to a lighter model, as the person last pressed it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moving {
    /// Turned back for this task, or put again: until the thread says so.
    pub kept: Option<bool>,
    pub busy: bool,
    pub error: Option<String>,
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
    reviewing: Rc<dyn ReviewActions>,
    reviews: State<HashMap<String, Reviewing>>,
    /// The last press on each thing a review has to choose, by the review and the thing.
    chosen: RefCell<HashMap<(String, String), u64>>,
    moves: State<HashMap<String, Moving>>,
    pressed: State<HashMap<String, Pressed>>,
    drafts: RefCell<HashMap<String, (IssueDraftCard, Rc<DraftCard>)>>,
    offers: ReviewOffers,
    /// What didn't come in from other tools, by the line that says so.
    missed: RefCell<HashMap<String, Rc<NotBroughtInOf>>>,
    /// Each run's console, read while it is open.
    consoles: RefCell<HashMap<String, Rc<Console>>>,
    scope: Scope,
}

/// What a run printed, and whether its console is open.
pub struct Console {
    open: State<bool>,
    output: RunOutputModel,
}

impl Console {
    pub fn is_open(&self) -> bool {
        *self.open.get()
    }

    pub fn set_open(&self, open: bool, running: bool) {
        self.open.set(open);
        self.output.show(open, running);
    }

    /// What it shows, its reads following whether the run still runs.
    pub fn output(&self, running: bool) -> RunOutput {
        self.output.show(self.is_open(), running);
        self.output.output()
    }
}

impl Cards {
    pub fn new<T: Head>(
        workspace: Rc<Workspace>,
        conversation: &Conversation<T>,
        scope: &Scope,
    ) -> Cards {
        Cards(Rc::new(Inner {
            offers: ReviewOffers::new(workspace.clone(), scope),
            workspace,
            drafting: Rc::new(conversation.clone()),
            changing: Rc::new(conversation.clone()),
            reviewing: Rc::new(conversation.clone()),
            reviews: State::new(HashMap::new(), scope),
            chosen: RefCell::default(),
            moves: State::new(HashMap::new(), scope),
            pressed: State::new(HashMap::new(), scope),
            drafts: RefCell::default(),
            missed: RefCell::default(),
            consoles: RefCell::default(),
            scope: scope.clone(),
        }))
    }

    /// The reviews its lines offer.
    pub fn offers(&self) -> &ReviewOffers {
        &self.0.offers
    }

    /// What a line says didn't come in from other tools, and trying it again.
    pub fn missed(&self, id: &str, offer: &NoticeItemContentOfferBringIn) -> Rc<NotBroughtInOf> {
        let mut missed = self.0.missed.borrow_mut();
        let made = || {
            Rc::new(NotBroughtInOf::new(
                self.0.workspace.clone(),
                offer.into(),
                &self.0.scope,
            ))
        };
        missed.entry(id.to_owned()).or_insert_with(made).clone()
    }

    /// The console of a run Althar started.
    pub fn console(&self, launch_id: &str) -> Rc<Console> {
        let mut consoles = self.0.consoles.borrow_mut();
        let made = || {
            Rc::new(Console {
                open: State::new(false, &self.0.scope),
                output: RunOutputModel::new(self.0.workspace.clone(), &self.0.scope, launch_id),
            })
        };
        (consoles.entry(launch_id.to_owned()))
            .or_insert_with(made)
            .clone()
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

    /// A review drafted, as the person last chose of it.
    pub fn reviewing(&self, draft_id: &str) -> Reviewing {
        self.0
            .reviews
            .read(|reviews| reviews.get(draft_id).cloned().unwrap_or_default())
    }

    /// Changes `what` of a review: `show` from the press, let go of by `back` once it is read back, unless the person has
    /// chosen again since.
    fn change_review(
        &self,
        draft_id: &str,
        what: &str,
        edit: Value,
        show: impl FnOnce(&mut Reviewing),
        back: impl FnOnce(&mut Reviewing, bool) + 'static,
    ) {
        self.0
            .reviews
            .update(|reviews| show(reviews.entry(draft_id.to_owned()).or_default()));
        let key = (draft_id.to_owned(), what.to_owned());
        let press = {
            let mut chosen = self.0.chosen.borrow_mut();
            let last = chosen.entry(key.clone()).or_default();
            *last += 1;
            *last
        };
        let sent = self.0.reviewing.change(draft_id, edit);
        let (cards, id) = (self.clone(), draft_id.to_owned());
        self.0.scope.detach(async move {
            let through = sent.await;
            if cards.0.chosen.borrow().get(&key) != Some(&press) {
                return;
            }
            cards.0.reviews.update(|reviews| {
                if let Some(one) = reviews.get_mut(&id) {
                    back(one, through);
                    if *one == Reviewing::default() {
                        reviews.remove(&id);
                    }
                }
            });
        });
    }

    pub fn choose_verdict(&self, draft_id: &str, verdict: ReviewVerdict) {
        self.change_review(
            draft_id,
            "verdict",
            json!({ "verdict": verdict }),
            |one| one.verdict = Some(verdict),
            |one, _| one.verdict = None,
        );
    }

    /// Keeps one of a review's comments, or drops it.
    pub fn keep_comment(&self, draft_id: &str, comment: &str, kept: bool) {
        let id = comment.to_owned();
        self.change_review(
            draft_id,
            &format!("comment:{comment}"),
            json!({ "comments": [{ "id": comment, "kept": kept }] }),
            |one| {
                one.kept.insert(comment.to_owned(), kept);
            },
            move |one, _| {
                one.kept.remove(&id);
            },
        );
    }

    /// Rewords a review: its summary, and each comment changed, by its id.
    pub fn reword_review(&self, draft_id: &str, summary: &str, comments: &[(String, String)]) {
        let comments: Vec<Value> = comments
            .iter()
            .map(|(id, body)| json!({ "id": id, "body": body }))
            .collect();
        self.change_review(
            draft_id,
            "words",
            json!({ "summary": summary, "comments": comments }),
            |one| one.saving = true,
            |one, through| (one.saving, one.refused) = (false, !through),
        );
    }

    /// Posts a review as its card shows it; `from_now`, by its automation's id, its next ones post themselves.
    pub fn post_review(&self, draft_id: &str, revision: Option<i64>, from_now: Option<&str>) {
        self.0.reviewing.post(draft_id, revision, from_now);
    }

    pub fn discard_review(&self, draft_id: &str) {
        self.0.reviewing.discard(draft_id);
    }

    /// Auto's move of a lead, as the person last pressed it; `kept` is what the thread says.
    pub fn moving(&self, id: &str, kept: bool) -> Moving {
        let mut one = self
            .0
            .moves
            .read(|moves| moves.get(id).cloned().unwrap_or_default());
        one.kept = Some(one.kept.unwrap_or(kept));
        one
    }

    /// Turns back Auto's move of the lead to a lighter model for this task (`keep`), or puts it again.
    pub fn keep_model(&self, id: &str, keep: bool) {
        self.0.moves.update(|moves| {
            moves.insert(
                id.to_owned(),
                Moving {
                    kept: Some(keep),
                    busy: true,
                    error: None,
                },
            );
        });
        let calls = self.0.workspace.calls().clone();
        let (moves, item) = (self.0.moves.clone(), id.to_owned());
        self.0.scope.detach(async move {
            let asked = json!({ "itemId": item });
            let sent: Result<(), Failed> = async {
                if keep {
                    let payload = command::<calls::KeepTheModel>(asked)?;
                    calls.call::<calls::KeepTheModel>(payload).await.map(|_| ())
                } else {
                    let payload = command::<calls::UndoTheModelMove>(asked)?;
                    calls
                        .call::<calls::UndoTheModelMove>(payload)
                        .await
                        .map(|_| ())
                }
            }
            .await;
            moves.update(|moves| {
                let Some(one) = moves.get_mut(&item) else {
                    return;
                };
                one.busy = false;
                if let Err(failed) = sent {
                    one.kept = None;
                    one.error = Some(failed.words());
                }
            });
        });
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
