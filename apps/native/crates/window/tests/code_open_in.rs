//! Opening a task's files elsewhere (`shared/code/openIn.test.tsx`): the editors here, the one files open in, and another
//! chosen from the menu becoming it. The buttons are the view's; what they say and send is here.

mod code_fixtures;
mod support;

use std::rc::Rc;

use althar_window::shared::code::open_in::{At, Editors, text_in, text_more};
use serde_json::json;

use code_fixtures::Choice;
use support::opened;

#[test]
fn is_one_button_where_finder_is_all_there_is_and_nothing_where_there_is_nothing() {
    let opened = opened();
    let choice = Rc::new(Choice::default());
    opened.calls.answer("ListEditors", |_| {
        Ok(json!([{ "id": "finder", "name": "Finder" }]))
    });
    opened.calls.accept("OpenInEditor");
    let editors = Editors::new(
        opened.workspace.clone(),
        None,
        choice.clone(),
        "t1",
        &opened.scope,
    );
    opened.runtime.run();
    let main = editors.list().main().expect("Finder is the one");
    assert_eq!(text_in(&main.name), "Show in Finder");
    // Nothing else to offer: no menu.
    assert!(
        editors
            .list()
            .editors()
            .iter()
            .all(|editor| editor.id == main.id)
    );
    editors.open(
        &main.id,
        &At {
            path: Some("README.md".into()),
            line: None,
        },
    );
    opened.runtime.run();
    let made = opened.calls.made_of("OpenInEditor");
    assert_eq!(made.len(), 1);
    assert_eq!(
        (
            &made[0]["taskId"],
            &made[0]["editor"],
            &made[0]["path"],
            made[0].get("line")
        ),
        (&json!("t1"), &json!("finder"), &json!("README.md"), None)
    );

    // And nothing where there is nothing.
    let none = support::opened();
    none.calls.answer("ListEditors", |_| Ok(json!([])));
    let editors = Editors::new(
        none.workspace.clone(),
        None,
        Rc::new(Choice::default()),
        "t1",
        &none.scope,
    );
    none.runtime.run();
    assert!(!none.calls.made_of("ListEditors").is_empty());
    assert!(editors.list().main().is_none());
}

#[test]
fn opens_in_the_editor_files_open_in_and_another_chosen_from_its_menu_becomes_that_editor() {
    let opened = opened();
    let choice = Rc::new(Choice::default());
    *choice.editor.borrow_mut() = Some("zed".into());
    opened.calls.answer("ListEditors", |_| {
        Ok(json!([
            { "id": "cursor", "name": "Cursor" },
            { "id": "zed", "name": "Zed" },
            { "id": "finder", "name": "Finder" },
        ]))
    });
    opened.calls.accept("OpenInEditor");
    let editors = Editors::new(
        opened.workspace.clone(),
        None,
        choice.clone(),
        "t1",
        &opened.scope,
    );
    opened.runtime.run();
    let at = At {
        path: Some("src/app.ts".into()),
        line: Some(12),
    };
    let main = editors.list().main().unwrap();
    assert_eq!(text_in(&main.name), "Open in Zed");
    editors.open(&main.id, &at);
    opened.runtime.run();
    let made = opened.calls.made_of("OpenInEditor");
    assert_eq!(
        (
            &made[0]["taskId"],
            &made[0]["editor"],
            &made[0]["path"],
            &made[0]["line"]
        ),
        (
            &json!("t1"),
            &json!("zed"),
            &json!("src/app.ts"),
            &json!(12)
        )
    );
    assert!(choice.set.borrow().is_empty());
    // The others, in the menu.
    assert_eq!(text_more(), "Open in another editor");
    editors.open("cursor", &at);
    opened.runtime.run();
    let made = opened.calls.made_of("OpenInEditor");
    assert_eq!(
        (&made[1]["editor"], &made[1]["path"], &made[1]["line"]),
        (&json!("cursor"), &json!("src/app.ts"), &json!(12))
    );
    assert_eq!(*choice.set.borrow(), ["cursor"]);
    assert_eq!(
        editors.list().main().map(|editor| text_in(&editor.name)),
        Some("Open in Cursor".to_owned())
    );
}
