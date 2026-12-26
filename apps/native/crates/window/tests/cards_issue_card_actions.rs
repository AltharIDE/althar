//! Tracker changes from their cards (`shared/cards/issueCardActions.test.tsx`): what a press on a draft's or a change's
//! card sends, and what each shows of itself. The kit's words on the buttons are the card views'.

mod cards_fixtures;
mod support;

use std::cell::RefCell;
use std::rc::Rc;

use althar_contract::IssueChangeLine;
use althar_window::shared::cards::changes_card::{ChangesActions, ChangesCard};
use althar_window::shared::cards::draft_card::{DraftActions, DraftCard, DraftEdit, detail_of};
use futures_lite::future::{BoxedLocal, FutureExt};
use serde_json::json;

use cards_fixtures::{Pressed, changes, draft};
use support::opened;

#[derive(Default)]
struct Drafts {
    pressed: Pressed,
    /// The runtime takes no change.
    refuses: std::cell::Cell<bool>,
    /// A change left unanswered until the test says.
    answer: RefCell<Option<Rc<std::cell::Cell<bool>>>>,
}

impl DraftActions for Drafts {
    fn on_file(&self, draft_id: &str, revision: Option<i64>, at_once: bool) {
        self.pressed
            .note(format!("file {draft_id} {revision:?} {at_once}"));
    }

    fn on_change(&self, draft_id: &str, edit: DraftEdit) -> BoxedLocal<bool> {
        self.pressed.note(format!(
            "change {draft_id} {} {:?}",
            edit.title, edit.labels
        ));
        let answered = Rc::new(std::cell::Cell::new(false));
        let refuses = self.refuses.get();
        *self.answer.borrow_mut() = Some(answered.clone());
        async move {
            futures_lite::future::poll_fn(|cx| {
                if answered.get() {
                    std::task::Poll::Ready(!refuses)
                } else {
                    cx.waker().wake_by_ref();
                    std::task::Poll::Pending
                }
            })
            .await
        }
        .boxed_local()
    }

    fn on_discard(&self, draft_id: &str) {
        self.pressed.note(format!("discard {draft_id}"));
    }

    fn on_prefer(&self, at_once: bool) {
        self.pressed.note(format!("prefer {at_once}"));
    }
}

#[derive(Default)]
struct Changes(Pressed);

impl ChangesActions for Changes {
    fn on_apply(&self, changes_id: &str) {
        self.0.note(format!("apply {changes_id}"));
    }

    fn on_discard(&self, changes_id: &str) {
        self.0.note(format!("discard {changes_id}"));
    }

    fn on_prefer(&self, at_once: bool) {
        self.0.note(format!("prefer {at_once}"));
    }
}

#[test]
fn files_the_current_draft_when_choosing_to_file_later_drafts_at_once_and_keeps_discard_separate() {
    let opened = opened();
    let actions = Rc::new(Drafts::default());
    let card = DraftCard::new(
        draft(
            json!({ "priority": "high", "fields": [{ "field": "project", "to": "Launch" }], "leftOff": ["Assignee"] }),
        ),
        actions.clone(),
        &opened.scope,
    );
    assert_eq!(card.priority(), Some("High"));
    assert_eq!(card.details(), ["Project: Launch"]);
    assert_eq!(card.left_off(), ["Assignee"]);
    // One press: the model files it, as its card shows it, and only once it went has the rest filed at once.
    card.always_at_once();
    assert_eq!(actions.pressed.lines(), ["file idr_1 None true"]);
    card.discard();
    assert_eq!(actions.pressed.lines()[1..], ["discard idr_1"]);
    assert!(
        !actions
            .pressed
            .lines()
            .iter()
            .any(|line| line.starts_with("prefer")),
        "preferring is for the model's own press, once it went"
    );
}

#[test]
fn leaves_priority_none_off_a_draft_and_carries_its_edited_words_and_labels_back_to_the_runtime() {
    let opened = opened();
    let actions = Rc::new(Drafts::default());
    let card = DraftCard::new(
        draft(json!({ "priority": "none", "fields": [] })),
        actions.clone(),
        &opened.scope,
    );
    assert_eq!(card.priority(), None);
    assert!(card.details().is_empty());
    card.change(DraftEdit {
        title: "Keep the retry".into(),
        body: "Charges go through it; **refunds** don’t.".into(),
        labels: vec!["payments".into()],
    });
    assert_eq!(
        actions.pressed.lines(),
        ["change idr_1 Keep the retry [\"payments\"]"]
    );
    // A change saved shows as saving until the runtime has it.
    assert!(card.saving());
    actions.answer.borrow().as_ref().unwrap().set(true);
    opened.runtime.run();
    assert!(!card.saving());
    assert!(!card.refused());
    // One it doesn't take says so, for the form to stay on what the person wrote.
    actions.refuses.set(true);
    card.change(DraftEdit {
        title: "Retry".into(),
        body: String::new(),
        labels: Vec::new(),
    });
    actions.answer.borrow().as_ref().unwrap().set(true);
    opened.runtime.run();
    assert!(!card.saving() && card.refused());
    // Filed as its card shows it: the draft's revision.
    let revised = DraftCard::new(
        draft(json!({ "revision": 3 })),
        actions.clone(),
        &opened.scope,
    );
    revised.file();
    assert_eq!(
        actions.pressed.lines().last().unwrap(),
        "file idr_1 Some(3) false"
    );
    revised.always_ask();
    assert_eq!(actions.pressed.lines().last().unwrap(), "prefer false");
}

#[test]
fn applies_the_current_changes_when_choosing_to_change_later_issues_at_once() {
    let actions = Rc::new(Changes::default());
    let card = ChangesCard::new(
        changes(json!({ "note": "For the release", "task": "Retry the checkout" })),
        actions.clone(),
    );
    assert_eq!(card.note(), Some("For the release"));
    assert_eq!(card.task(), Some("Retry the checkout"));
    card.always_at_once();
    assert_eq!(actions.0.lines(), ["apply ich_1", "prefer true"]);
    card.discard();
    assert_eq!(actions.0.lines()[2..], ["discard ich_1"]);
}

#[test]
fn offers_to_ask_first_after_automatic_field_changes_but_not_after_a_comment_or_a_pull_requests_status_change()
 {
    let actions = Rc::new(Changes::default());
    let item = changes(json!({ "state": "applied", "direct": true }));
    let card = ChangesCard::new(item.clone(), actions.clone());
    assert!(card.offers_always_ask());
    card.always_ask();
    assert_eq!(actions.0.lines(), ["prefer false"]);

    let mut comment = item.clone();
    for issue in &mut comment.issues {
        issue.changes =
            vec![serde_json::from_value(json!({ "field": "comment", "to": "Ready." })).unwrap()];
    }
    let card = ChangesCard::new(comment, actions.clone());
    assert!(!card.offers_always_ask());
    card.always_ask();
    assert_eq!(actions.0.lines().len(), 1, "nothing to ask first about");

    let mut moved = item;
    moved.note_url = Some("https://github.com/kestrel/api/pull/12".into());
    assert!(!ChangesCard::new(moved, actions).offers_always_ask());
}

#[test]
fn shows_the_runtimes_status_transition_and_per_issue_refusal_with_an_empty_task_name_left_off() {
    let mut item = changes(json!({
        "state": "failed", "task": "", "note": "After merge", "noteUrl": "https://github.com/kestrel/api/pull/12",
    }));
    for issue in &mut item.issues {
        issue.from = Some("Open".into());
        issue.became = Some("Done".into());
        issue.applied = Some(false);
        issue.error = Some("You cannot change this issue.".into());
    }
    let card = ChangesCard::new(item, Rc::new(Changes::default()));
    assert_eq!(card.task(), None);
    assert_eq!(
        card.note_href(),
        Some("https://github.com/kestrel/api/pull/12")
    );
    let rows = card.issues();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(
        |row| row.error.as_deref() == Some("You cannot change this issue.")
            && row.from.as_deref() == Some("Open")
            && row.became.as_deref() == Some("Done")
    ));
    assert_eq!(rows[0].href, "https://linear.app/m/issue/DEV-67");
}

#[test]
fn names_a_drafts_extra_field() {
    let cases = [
        (
            json!({ "field": "labels", "add": ["payments"], "remove": [] }),
            "Labels: payments",
        ),
        (
            json!({ "field": "assignees", "add": ["Sam"], "remove": [] }),
            "Assignees: Sam",
        ),
        (json!({ "field": "project", "to": null }), "Project: none"),
        (
            json!({ "field": "priority", "to": "High" }),
            "priority: High",
        ),
    ];
    for (line, words) in cases {
        let line: IssueChangeLine = serde_json::from_value(line).unwrap();
        assert_eq!(detail_of(&line), words);
    }
}
