//! A preset as the app says it: a built-in one by its id in the language in use, the person's own by the name they gave
//! it; what it holds from its parts, as the workspace says it where the workspace names no model the parts name.
//!
//! Not ported: the pseudo-locale lines of "names a built-in one by its id in the language in use" (`setLocale('pseudo')`):
//! the words have English only so far.

use althar_contract::Preset;
use althar_window::shared::words::{preset_about, preset_name, preset_name_of};
use serde_json::{Value, json};

fn preset(over: Value) -> Preset {
    let mut base = json!({
        "id": "builtin:small-change",
        "name": "Small change",
        "builtin": true,
        "projectId": null,
        "about": "as the workspace said it",
        "parts": { "folder": "worktree", "checked": "before", "shelf": "board", "lead": null, "reviewer": null, "brief": "" },
    });
    for (key, value) in over.as_object().unwrap() {
        base[key] = value.clone();
    }
    serde_json::from_value(base).unwrap()
}

fn name(preset: &Preset) -> String {
    preset_name(&preset.id, &preset.name, preset.builtin)
}

#[test]
fn names_a_built_in_one_by_its_id_in_the_language_in_use_and_keeps_the_persons_own_name() {
    assert_eq!(name(&preset(json!({}))), "Small change");
    assert_eq!(
        name(&preset(
            json!({ "id": "preset_1", "name": "Small change", "builtin": false })
        )),
        "Small change"
    );
    assert_eq!(
        name(&preset(
            json!({ "id": "preset_1", "name": "Mine", "builtin": false })
        )),
        "Mine"
    );
    assert_eq!(preset_name_of("Review a PR"), "Review a PR");
    assert_eq!(preset_name_of("review a pr "), "Review a PR");
    assert_eq!(preset_name_of("Mine"), "Mine");
}

#[test]
fn says_what_it_holds_as_the_runtime_says_it_in_english_its_models_as_the_workspace_names_them() {
    let parts = json!({
        "folder": "copy", "checked": "after", "end": "ready", "shelf": "board",
        "lead": "claude/opus-5.5", "effort": "high",
        "reviewer": "codex/gpt-6.1", "reviewerEffort": "medium", "brief": "",
    });
    assert_eq!(
        preset_about(&preset(
            json!({ "parts": parts, "leadName": "Claude Opus 5.5", "reviewerName": "GPT-6.1" })
        )),
        "a copy, reviewed after it merges, a pull request ready for review, led by Claude Opus 5.5 at high effort, reviewed by GPT-6.1 at medium effort"
    );
    assert_eq!(
        preset_about(&preset(json!({}))),
        "a worktree, reviewed before it ships, ends as the project says, the coordinator picks its lead"
    );
}

#[test]
fn names_no_model_its_parts_dont_name_whatever_names_came_with_them() {
    assert_eq!(
        preset_about(&preset(
            json!({ "leadName": "GPT-5", "reviewerName": "Claude Opus 5.5" })
        )),
        "a worktree, reviewed before it ships, ends as the project says, the coordinator picks its lead"
    );
}

#[test]
fn says_it_as_the_workspace_did_where_the_workspace_names_no_model_its_parts_name() {
    let mut parts = preset(json!({})).parts;
    parts.lead = Some("claude/opus-5.5".into());
    let said = preset(json!({ "parts": serde_json::to_value(&parts).unwrap() }));
    assert_eq!(preset_about(&said), "as the workspace said it");
}
