//! Taking a task's thread back to before a message (the renderer's `useTurnUndo.tsx`): asked first, with what was said in it
//! back in the composer, or why it couldn't be, in the question.

mod support;
mod thread_fixtures;

use std::cell::RefCell;
use std::rc::Rc;

use althar_contract::{ErrorCode, ErrorCodeUndoRefused, ErrorCodeUndoRefusedWhy, ThreadItem};
use althar_window::features::task::turn_undo::{RefusedFor, TurnUndo};
use althar_window::shared::composer::attachments::Attachments;
use althar_window::shared::composer::drafts::Drafts;
use althar_window::shared::items::images::Previews;
use althar_window::state::Saved;
use serde_json::{Value, json};
use support::{Opened, opened};
use thread_fixtures::picture;

const DRAFT: &str = "thread:t1";

struct Undoing {
    opened: Opened,
    drafts: Drafts,
    undo: TurnUndo,
}

fn undoing() -> Undoing {
    let opened = opened();
    let drafts = Drafts::of(&Saved::in_memory(), &opened.scope);
    let previews = Rc::new(RefCell::new(Previews::default()));
    let images = Attachments::new(DRAFT, &drafts, previews, &opened.scope);
    let undo = TurnUndo::new(
        opened.workspace.clone(),
        "t1",
        images,
        &drafts,
        DRAFT,
        &opened.scope,
    );
    Undoing {
        opened,
        drafts,
        undo,
    }
}

fn said(id: &str, sequence: u32, text: &str, pictures: usize) -> ThreadItem {
    let pictures: Vec<Value> = (0..pictures).map(|_| picture(json!({}))).collect();
    serde_json::from_value(json!({
        "id": id, "kind": "user_message", "sequence": sequence, "agentId": null,
        "createdAt": "2026-10-01T10:00:00.000Z",
        "content": { "text": text, "links": [], "pictures": pictures, "files": [] },
    }))
    .unwrap_or_else(|failed| panic!("a message: {failed}"))
}

fn thread() -> Vec<ThreadItem> {
    vec![
        said("m1", 1, "Add a retry", 0),
        said("m2", 5, "Make it three", 1),
    ]
}

#[test]
fn goes_back_once_asked_with_what_was_said_in_the_composer_under_what_it_holds() {
    let u = undoing();
    u.drafts.set_text(DRAFT, |_| "Half written".into());
    u.undo.ask(&thread(), "m2");
    let asked = u.undo.asked().expect("asked first");
    assert_eq!(
        (asked.prompt.as_str(), asked.busy),
        ("Make it three", false)
    );
    u.opened.calls.answer("UndoTurn", |_| {
        Ok(json!({
            "prompt": "Make it three", "restored": 2,
            "messages": [{ "text": "Make it three", "files": [], "links": [], "pictures": [picture(json!({}))] }],
        }))
    });
    u.undo.undo(&thread());
    assert!(u.undo.asked().is_some_and(|asked| asked.busy));
    // A second press while it goes is none.
    u.undo.undo(&thread());
    u.opened.runtime.run();
    assert_eq!(u.opened.calls.made_of("UndoTurn").len(), 1);
    assert_eq!(u.opened.calls.made_of("UndoTurn")[0]["itemId"], "m2");
    assert_eq!(u.undo.asked(), None);
    assert!(u.undo.restored());
    let draft = u.drafts.draft_of(DRAFT);
    assert_eq!(draft.text, "Half written\n\nMake it three");
    assert_eq!(draft.images.len(), 1);
    u.undo.dismiss();
    assert!(!u.undo.restored());
}

#[test]
fn says_in_the_question_why_it_couldnt_and_which_files_are_in_the_way() {
    let u = undoing();
    u.opened.calls.refuse(
        "UndoTurn",
        ErrorCode::UndoRefused(ErrorCodeUndoRefused {
            files: vec!["src/retry.ts".into()],
            why: ErrorCodeUndoRefusedWhy::Edited,
            tag: Default::default(),
            extra: Default::default(),
        }),
    );
    u.undo.ask(&thread(), "m1");
    u.undo.undo(&thread());
    u.opened.runtime.run();
    let refused = u
        .undo
        .asked()
        .and_then(|asked| asked.refused)
        .expect("said");
    assert_eq!(refused.files, ["src/retry.ts"]);
    assert_eq!(refused.why, Some(RefusedFor::Edited));
    assert!(!refused.message.is_empty());
    assert_eq!(u.drafts.text(DRAFT), "", "nothing comes back");
    // Closed, it is asked no more.
    u.undo.close();
    assert_eq!(u.undo.asked(), None);
}

#[test]
fn asks_nothing_of_a_message_whose_pictures_have_no_room_or_that_isnt_there() {
    let u = undoing();
    u.undo.ask(&thread(), "gone");
    assert_eq!(u.undo.asked(), None);
    u.undo.ask(&[said("m1", 1, "So many", 11)], "m1");
    assert_eq!(u.undo.asked(), None);
}
