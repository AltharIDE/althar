//! The person's instructions (`shared/instructions`): what is kept shows, what is written is held until it is saved, a
//! save shows at once, and one the runtime refuses comes back into the field with why, what is kept read again.

mod support;

use althar_contract::{ErrorCode, ErrorCodeNotFound, calls};
use althar_window::shared::instructions::{InstructionsModel, said};
use serde_json::json;

use support::opened;

fn sets(everywhere: &str, project: Option<&str>) -> serde_json::Value {
    let mut sets = vec![json!({ "scope": "everywhere", "body": everywhere, "changedAt": null })];
    if let Some(project) = project {
        sets.push(json!({ "scope": "project", "body": project, "changedAt": null }));
    }
    json!(sets)
}

#[test]
fn shows_what_is_kept_once_read_and_nothing_before() {
    let opened = opened();
    opened.calls.answer("GetInstructions", |_| {
        Ok(sets("Be brief.", Some("Use tabs.")))
    });
    let model = InstructionsModel::new(
        opened.workspace.clone(),
        Some("proj_1".into()),
        &opened.scope,
        true,
    );
    assert_eq!(model.kept(), None, "not read yet: nothing, never empty");
    opened.runtime.run();
    assert_eq!(model.kept().as_deref(), Some("Use tabs."));
    assert_eq!(model.everywhere().as_deref(), Some("Be brief."));
    assert_eq!(model.value(), "Use tabs.");
    assert!(!model.changed());
    assert_eq!(
        opened.calls.made_of("GetInstructions"),
        [json!({ "projectId": "proj_1" })]
    );
}

#[test]
fn what_is_written_is_held_and_changed_only_where_it_differs_as_kept() {
    let opened = opened();
    opened
        .calls
        .answer("GetInstructions", |_| Ok(sets("Be brief.", None)));
    let model = InstructionsModel::new(opened.workspace.clone(), None, &opened.scope, true);
    opened.runtime.run();
    model.write("Be brief.\r\n");
    assert!(!model.changed(), "the same words as the runtime keeps them");
    model.write("Be kind.");
    assert!(model.changed());
    assert_eq!(model.value(), "Be kind.");
    model.cancel();
    assert_eq!(model.value(), "Be brief.");
}

#[test]
fn a_save_shows_at_once_before_it_is_sent() {
    let opened = opened();
    opened
        .calls
        .answer("GetInstructions", |_| Ok(sets("Be brief.", None)));
    opened.calls.accept("SetInstructions");
    let model = InstructionsModel::new(opened.workspace.clone(), None, &opened.scope, true);
    opened.runtime.run();
    model.write("  Be kind.  ");
    let told = opened.told.get();
    model.save();
    assert_eq!(
        model.kept().as_deref(),
        Some("Be kind."),
        "shown in the frame it is pressed"
    );
    assert_eq!(model.value(), "Be kind.");
    assert!(
        opened.calls.made_of("SetInstructions").is_empty(),
        "sent behind it"
    );
    assert!(opened.told.get() > told);
    opened.runtime.run();
    let sent = opened.calls.made_of("SetInstructions");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["body"], "Be kind.");
    assert!(sent[0]["commandId"].as_str().unwrap().starts_with("cmd_"));
    assert_eq!(model.failed(), None);
}

#[test]
fn a_refused_save_comes_back_into_the_field_with_why_and_what_is_kept_is_read_again() {
    let opened = opened();
    opened
        .calls
        .answer("GetInstructions", |_| Ok(sets("Be brief.", None)));
    opened.calls.refuse(
        <calls::SetInstructions as althar_contract::Call>::RULES.tag,
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    let model = InstructionsModel::new(opened.workspace.clone(), None, &opened.scope, true);
    opened.runtime.run();
    model.write("Be kind.");
    model.save();
    opened.runtime.run();
    assert_eq!(
        model.value(),
        "Be kind.",
        "what they wrote, where they wrote it"
    );
    assert!(model.failed().is_some_and(|why| !why.is_empty()));
    assert_eq!(
        model.kept().as_deref(),
        Some("Be brief."),
        "what the runtime kept, read again"
    );
    assert_eq!(opened.calls.made_of("GetInstructions").len(), 2);
    model.write("Be kinder.");
    assert_eq!(
        model.failed(),
        None,
        "writing again says nothing of the last"
    );
}

#[test]
fn a_refused_save_leaves_what_was_written_since() {
    let opened = opened();
    opened
        .calls
        .answer("GetInstructions", |_| Ok(sets("Be brief.", None)));
    opened.calls.refuse(
        <calls::SetInstructions as althar_contract::Call>::RULES.tag,
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    let model = InstructionsModel::new(opened.workspace.clone(), None, &opened.scope, true);
    opened.runtime.run();
    model.write("Be kind.");
    model.save();
    model.write("Be kind. Use tabs.");
    opened.runtime.run();
    assert_eq!(model.value(), "Be kind. Use tabs.");
    assert!(model.failed().is_some_and(|why| !why.is_empty()));
}

#[test]
fn said_is_as_the_runtime_keeps_words() {
    assert_eq!(said(" a\r\nb\rc \n"), "a\nb\nc");
}
