//! Code references whose contents or editor cannot be read (`shared/code/codeRecovery.test.tsx`): a failed read says so
//! and still opens the path, a binary or large file isn't read as text, an ambiguous name keeps no editor action, and a
//! missing one opens nothing invented. The page's buttons and words are the views' to show once they are ported.

mod code_fixtures;
mod support;

use std::rc::Rc;

use althar_contract::{CodePlace, ErrorCode, ErrorCodeNotFound};
use althar_window::shared::code::code_host::{
    CodeHost, CodeMode, CodeOpen, CodeReading, PanelAction, code_read_of, first_mode, where_of,
};
use althar_window::shared::code::open_in::{text_in, text_more};
use jiff::Timestamp;
use serde_json::json;

use code_fixtures::{Choice, found};
use support::{Opened, opened};

fn file() -> serde_json::Value {
    json!({
        "kind": "file", "name": "retry.ts", "path": "src/retry.ts", "byName": true, "bytes": 20, "lines": 2,
        "content": "text", "changed": null, "since": null,
    })
}

fn code(opened: &Opened, choice: &Rc<Choice>) -> CodeHost {
    CodeHost::new(
        opened.workspace.clone(),
        None,
        choice.clone(),
        "th1",
        false,
        &opened.scope,
    )
}

#[test]
fn says_when_a_file_read_fails_and_still_opens_that_path_in_the_sole_available_editor_without_a_line()
 {
    let opened = opened();
    let choice = Rc::new(Choice::default());
    opened.calls.refuse(
        "ReadCode",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    opened.calls.answer("ListEditors", |_| {
        Ok(json!([{ "id": "zed", "name": "Zed" }]))
    });
    opened.calls.accept("OpenCode");
    let host = code(&opened, &choice);
    let panel = host.panel(
        CodeOpen {
            found: found(file()),
            on_top: false,
        },
        Some("t1"),
        choice.clone(),
        None,
    );
    opened.runtime.run();
    assert_eq!(
        panel.read(),
        CodeReading::Failed,
        "Couldn’t read this file."
    );
    assert_eq!(
        opened.calls.made_of("ReadCode"),
        [json!({ "threadId": "th1", "path": "src/retry.ts" })]
    );
    // Narrow, the editor's name alone.
    assert_eq!(panel.action(300.0), PanelAction::Editor { compact: true });
    panel.open_in_editor();
    opened.runtime.run();
    let opens = opened.calls.made_of("OpenCode");
    assert_eq!(opens.len(), 1);
    assert_eq!(
        (
            &opens[0]["threadId"],
            &opens[0]["path"],
            &opens[0]["editor"],
            opens[0].get("line")
        ),
        (&json!("th1"), &json!("src/retry.ts"), &json!("zed"), None)
    );
}

#[test]
fn says_a_change_couldn_t_be_read_rather_than_that_it_is_being_read() {
    let opened = opened();
    let choice = Rc::new(Choice::default());
    opened.calls.answer("ListEditors", |_| Ok(json!([])));
    opened.calls.refuse(
        "GetFileDiff",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    let host = code(&opened, &choice);
    let panel = host.panel(
        CodeOpen {
            found: found(file()),
            on_top: false,
        },
        Some("t1"),
        choice.clone(),
        None,
    );
    panel.choose_mode(CodeMode::Change);
    assert!(!panel.change_failed());
    opened.runtime.run();
    assert!(panel.change().is_none());
    assert!(panel.change_failed());
}

#[test]
fn opens_in_the_existing_editor_without_changing_preferences_or_chooses_another_from_the_menu() {
    let opened = opened();
    let choice = Rc::new(Choice::default());
    *choice_editor(&choice) = Some("zed".into());
    opened.calls.answer("ListEditors", |_| {
        Ok(json!([{ "id": "cursor", "name": "Cursor" }, { "id": "zed", "name": "Zed" }, { "id": "finder", "name": "Finder" }]))
    });
    opened.calls.accept("OpenCode");
    opened.calls.answer("ReadCode", |payload| {
        Ok(json!({ "path": payload["path"], "text": "a\nb\n", "from": 1, "total": 2, "cut": false }))
    });
    let host = code(&opened, &choice);
    let panel = host.panel(
        CodeOpen {
            found: found(file()),
            on_top: false,
        },
        Some("t1"),
        choice.clone(),
        None,
    );
    opened.runtime.run();
    let main = panel.editors().list().main().unwrap();
    assert_eq!(text_in(&main.name), "Open in Zed");
    // ⌘↵ opens it, and changes nothing the person chose.
    panel.open_in_editor();
    opened.runtime.run();
    assert_eq!(opened.calls.made_of("OpenCode").len(), 1);
    assert!(choice.set.borrow().is_empty());
    // The others are in the menu, the file manager by what it does.
    let others: Vec<String> = panel
        .editors()
        .list()
        .editors()
        .iter()
        .filter(|editor| editor.id != main.id)
        .map(|editor| text_in(&editor.name))
        .collect();
    assert_eq!(others, ["Open in Cursor", "Show in Finder"]);
    assert_eq!(text_more(), "Open in another editor");
    panel.editors().open("finder", &found(file()));
    opened.runtime.run();
    assert_eq!(*choice.set.borrow(), ["finder"]);
    let opens = opened.calls.made_of("OpenCode");
    assert_eq!(opens.last().unwrap()["editor"], json!("finder"));
    assert_eq!(opens.last().unwrap()["path"], json!("src/retry.ts"));
    assert_eq!(
        panel.editors().list().main().map(|editor| editor.id),
        Some("finder".into())
    );
}

fn choice_editor(choice: &Rc<Choice>) -> std::cell::RefMut<'_, Option<String>> {
    choice.editor.borrow_mut()
}

#[test]
fn does_not_try_to_read_a_binary_or_large_file_as_text() {
    for content in ["binary", "large"] {
        let opened = opened();
        let choice = Rc::new(Choice::default());
        opened.calls.answer("ListEditors", |_| Ok(json!([])));
        opened.calls.accept("OpenCode");
        let mut one = file();
        one["content"] = json!(content);
        let host = code(&opened, &choice);
        let panel = host.panel(
            CodeOpen {
                found: found(one.clone()),
                on_top: false,
            },
            Some("t1"),
            choice.clone(),
            None,
        );
        opened.runtime.run();
        assert!(code_read_of("th1", &found(one), CodeMode::Now).is_none());
        assert_eq!(panel.read(), CodeReading::Reading);
        assert!(opened.calls.made_of("ReadCode").is_empty(), "{content}");
        // No editor to offer, so ⌘↵ opens nothing.
        panel.open_in_editor();
        opened.runtime.run();
        assert!(opened.calls.made_of("OpenCode").is_empty());
    }
}

#[test]
fn lets_a_missing_or_ambiguous_reference_choose_a_concrete_file_and_keeps_no_editor_action_on_an_ambiguous_name()
 {
    let opened = opened();
    let choice = Rc::new(Choice::default());
    opened.calls.answer("FindCode", |payload| {
        let messages: Vec<serde_json::Value> = payload["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|message| {
                let mut one = file();
                one["name"] = message["names"][0].clone();
                json!({ "found": [one] })
            })
            .collect();
        Ok(json!({ "place": { "kind": "task", "repositories": [{ "slug": "api", "name": "api", "branch": "main" }] }, "messages": messages }))
    });
    opened.calls.answer("ReadCode", |payload| {
        Ok(json!({ "path": payload["path"], "text": "a\n", "from": 1, "total": 1, "cut": false }))
    });
    let several = found(
        json!({ "kind": "several", "name": "retry.ts", "paths": ["src/retry.ts", "tests/retry.ts"] }),
    );
    let host = code(&opened, &choice);
    let panel = host.panel(
        CodeOpen {
            found: several.clone(),
            on_top: false,
        },
        Some("t1"),
        choice.clone(),
        None,
    );
    opened.runtime.run();
    assert_eq!(
        panel.action(800.0),
        PanelAction::None,
        "no editor action on an ambiguous name"
    );
    assert!(code_read_of("th1", &several, CodeMode::Now).is_none());
    // Choosing one: found by its path, then opened in the same place.
    let opened_one: Rc<std::cell::RefCell<Option<althar_contract::CodeFound>>> = Rc::default();
    let into = opened_one.clone();
    host.open_by_name("src/retry.ts", move |found| {
        *into.borrow_mut() = Some(found)
    });
    opened.runtime.run();
    let chosen = opened_one.borrow().clone().expect("a concrete file");
    let panel = host.panel(
        CodeOpen {
            found: chosen,
            on_top: false,
        },
        Some("t1"),
        choice,
        None,
    );
    opened.runtime.run();
    assert_eq!(
        opened.calls.made_of("FindCode").last().unwrap()["messages"],
        json!([{ "names": ["src/retry.ts"] }])
    );
    assert!(
        opened
            .calls
            .made_of("ReadCode")
            .contains(&json!({ "threadId": "th1", "path": "src/retry.ts" }))
    );
    assert!(matches!(panel.read(), CodeReading::Text(_)));
}

#[test]
fn keeps_an_unresolved_near_name_on_screen_without_opening_an_invented_result() {
    let opened = opened();
    let choice = Rc::new(Choice::default());
    // The runtime finds nothing by that name.
    opened.calls.answer("FindCode", |payload| {
        let messages: Vec<serde_json::Value> = payload["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|_| json!({ "found": [] }))
            .collect();
        Ok(json!({ "place": { "kind": "task", "repositories": [] }, "messages": messages }))
    });
    let host = code(&opened, &choice);
    let opened_one: Rc<std::cell::RefCell<Option<althar_contract::CodeFound>>> = Rc::default();
    let into = opened_one.clone();
    host.open_by_name("src/retry.ts", move |found| {
        *into.borrow_mut() = Some(found)
    });
    opened.runtime.run();
    assert!(!opened.calls.made_of("FindCode").is_empty());
    assert!(opened_one.borrow().is_none(), "nothing invented was opened");
}

#[test]
fn shows_a_peek_in_a_coordinator_with_no_task_and_no_editor_and_offers_no_beside_action() {
    let opened = opened();
    let choice = Rc::new(Choice::default());
    opened.calls.answer("ListEditors", |_| Ok(json!([])));
    opened.calls.answer("ReadCode", |payload| {
        Ok(json!({ "path": payload["path"], "text": "a\n", "from": 1, "total": 1, "cut": false }))
    });
    let host = code(&opened, &choice);
    // The peek reads the lines as the file first shows.
    let one = found(file());
    let read = code_read_of("th1", &one, first_mode(&one)).expect("its lines");
    let watch = opened.workspace.reads().watch(&read, true, || {});
    opened.runtime.run();
    assert!(watch.data().is_some());
    assert!(!opened.calls.made_of("ReadCode").is_empty());
    // No editor found: nothing offered.
    assert!(host.editors().list().main().is_none());
}

#[test]
fn uses_no_branch_for_an_ambiguous_reference_across_repositories_and_none_before_its_place_is_read()
{
    let now = Timestamp::now();
    assert_eq!(where_of(None, &found(file()), now), None);
    let place: CodePlace = serde_json::from_value(json!({
        "kind": "task",
        "repositories": [
            { "slug": "api", "name": "api", "branch": "main" },
            { "slug": "web", "name": "web", "branch": "next" },
        ],
    }))
    .unwrap();
    let several = found(json!({ "kind": "several", "name": "retry.ts", "paths": [] }));
    let there = where_of(Some(&place), &several, now).unwrap();
    assert_eq!(there.kind, althar_contract::CodePlaceKind::Task);
    assert_eq!(there.branch, "");
    assert_eq!(there.said, None);
}
