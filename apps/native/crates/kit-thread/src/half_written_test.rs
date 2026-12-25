//! What a card has half written is there again as the card is (`tests/thread/halfWritten.test.tsx`): scrolled far from, or
//! behind the task's outputs, it isn't drawn. Its words go once they are sent or put away.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use althar_kit::half_written::half_written;
use althar_kit::observe::Node;
use gpui_kit::{AnyElement, IntoElement, Role, SharedString, TestAppContext, VisualTestContext};
use serde_json::json;

use crate::harness::{app, find, frame, key, open, press, type_words, with_role};
use crate::permission::{PermissionRequest, Permissions};
use crate::question::{Question, QuestionProps};
use crate::review_draft::{ReviewDraft, ReviewDraftProps};
use crate::stuck::Stuck;

/// `draw`'s card while `shown`.
fn card<'a>(
    app: &'a mut TestAppContext,
    draw: impl Fn() -> AnyElement + 'static,
) -> (&'a mut VisualTestContext, Rc<Cell<bool>>) {
    let shown = Rc::new(Cell::new(true));
    let shows = shown.clone();
    let cx = open(app, move |_, _| match shows.get() {
        true => draw(),
        false => gpui_kit::div().into_any_element(),
    });
    (cx, shown)
}

/// The card not drawn for a while, and drawn again.
fn away_and_back(shown: &Rc<Cell<bool>>, cx: &mut VisualTestContext) {
    for show in [false, true] {
        shown.set(show);
        cx.update(|window, _| window.refresh());
        frame(cx);
        frame(cx);
    }
}

fn last_field(cx: &mut VisualTestContext) -> Node {
    let fields = with_role(Role::TextInput, cx).into_iter();
    let areas = with_role(Role::MultilineTextInput, cx);
    fields.chain(areas).next_back().expect("a field")
}

fn typed_in(words: &str, cx: &mut VisualTestContext) {
    let field = last_field(cx);
    crate::harness::press_on(&field, cx);
    type_words(words, cx);
}

fn kept(memory: &str) -> Option<SharedString> {
    half_written(Some(&memory.to_owned().into()))
}

#[test]
fn a_question_has_what_was_picked_and_written() {
    let answered = Rc::new(RefCell::new(None));
    let mut app = app();
    let said = answered.clone();
    let (cx, shown) = card(&mut app, move || {
        let said = said.clone();
        let props = QuestionProps {
            memory: Some("question:1".into()),
            parts: serde_json::from_value(json!([
                { "id": "where", "question": "Where?", "options": [
                    { "id": "here", "label": "Here" }, { "id": "there", "label": "There" },
                ], "words": false },
                { "id": "why", "question": "Why?", "options": [] },
            ]))
            .expect("the parts read"),
            ..QuestionProps::default()
        };
        Question::new("question", props)
            .on_answer(move |answer, _, _| *said.borrow_mut() = Some(answer.clone()))
            .into_any_element()
    });
    press(Role::RadioButton, "There", cx);
    typed_in("nearer", cx);
    away_and_back(&shown, cx);
    assert_eq!(last_field(cx).node.value(), Some("nearer"));
    crate::harness::press_on(&last_field(cx), cx);
    key("enter", cx);
    let answer = answered.borrow().clone().expect("it is answered");
    assert_eq!(answer["where"].option_ids, ["there"]);
    assert_eq!(answer["why"].words.as_deref(), Some("nearer"));
    frame(cx);
    assert!(half_written::<()>(Some(&"question:1".into())).is_none());
}

#[test]
fn a_stuck_steps_note_is_there_until_it_is_sent() {
    let told = Rc::new(RefCell::new(Vec::new()));
    let mut app = app();
    let said = told.clone();
    let (cx, shown) = card(&mut app, move || {
        let said = said.clone();
        Stuck::new("stuck", "Checks", "It stopped.")
            .memory("stuck:1")
            .on_tell(move |note, _, _| said.borrow_mut().push(note.to_string()))
            .into_any_element()
    });
    let tell = with_role(Role::Button, cx)
        .into_iter()
        .next()
        .expect("Tell");
    crate::harness::press_on(&tell, cx);
    typed_in("skip lint", cx);
    away_and_back(&shown, cx);
    assert_eq!(last_field(cx).node.value(), Some("skip lint"));
    assert_eq!(kept("stuck:1").as_deref(), Some("skip lint"));
    crate::harness::press_on(&last_field(cx), cx);
    key("enter", cx);
    assert_eq!(*told.borrow(), ["skip lint"]);
    assert_eq!(kept("stuck:1"), None);
}

#[test]
fn a_permissions_no_has_its_note() {
    let said = &althar_words::words().kit.thread.permission;
    let mut app = app();
    let (cx, shown) = card(&mut app, move || {
        let request = PermissionRequest {
            id: "a".into(),
            what: "Run it".into(),
            cmd: "bun test".into(),
            memory: Some("permission:1".into()),
            ..PermissionRequest::default()
        };
        Permissions::new("permissions", vec![request], "kestrel").into_any_element()
    });
    press(Role::RadioButton, said.option.deny, cx);
    typed_in("unit only", cx);
    away_and_back(&shown, cx);
    assert_eq!(last_field(cx).node.value(), Some("unit only"));
    // Another answer picked, it goes with the note.
    let other = with_role(Role::RadioButton, cx)
        .into_iter()
        .next()
        .expect("one");
    crate::harness::press_on(&other, cx);
    assert_eq!(kept("permission:1"), None);
}

#[test]
fn a_review_being_reworded_is_in_its_form_until_it_is_put_away() {
    let t = &althar_words::words().kit.thread.review_draft;
    let mut app = app();
    let (cx, shown) = card(&mut app, || {
        let props: ReviewDraftProps = serde_json::from_value(json!({
            "mark": "github", "source": "GitHub", "repository": "kestrel/api", "number": "#1212",
            "title": "Honour Retry-After", "author": "ninemate", "suggested": "changes",
            "verdict": "changes", "state": "pending", "summary": "One", "memory": "review:1",
            "comments": [{ "id": "c1", "path": "a.ts", "line": 1, "body": "Two", "kept": true }],
        }))
        .expect("the draft reads");
        ReviewDraft::new("review", props)
            .on_change(|_, _, _| {})
            .into_any_element()
    });
    press(Role::Button, t.edit, cx);
    typed_in("x", cx);
    let was = last_field(cx).node.value().map(str::to_owned);
    assert_ne!(was.as_deref(), Some("Two"));
    away_and_back(&shown, cx);
    assert_eq!(last_field(cx).node.value(), was.as_deref());
    press(Role::Button, t.cancel, cx);
    assert!(find(Role::Form, t.editing, cx).is_none());
    away_and_back(&shown, cx);
    assert!(find(Role::Form, t.editing, cx).is_none());
}
