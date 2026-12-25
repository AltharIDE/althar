//! The person's presets, in Settings (`presets.test.tsx`, the parts of it that are the model's).

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use althar_contract::{ErrorCode, ErrorCodeNotFound, Preset};
use althar_window::features::settings::presets::{Open, PresetsModel, choice_of, named_of};
use althar_window::shared::models::Choice;
use serde_json::{Value, json};

use support::{Opened, opened};

fn parts(lead: Option<&str>) -> Value {
    json!({
        "folder": "worktree", "checked": "none", "shelf": "board", "brief": "Try it.", "lead": lead, "reviewer": null,
    })
}

fn prototype(tuned: bool) -> Value {
    let mut one = json!({
        "id": "builtin:prototype", "name": "Prototype", "about": "", "builtin": true, "projectId": null,
        "parts": parts(tuned.then_some("codex/gpt")),
    });
    if tuned {
        one["tuned"] = json!(true);
        one["leadName"] = json!("GPT");
        one["asBuilt"] = json!({ "about": "", "parts": parts(None) });
    }
    one
}

fn own() -> Value {
    json!({
        "id": "own1", "name": "Docs", "about": "", "builtin": false, "projectId": "p1", "from": "kestrel",
        "parts": parts(Some("codex/default")),
    })
}

/// The presets as the workspace has them now, which a test may move.
struct Shown {
    opened: Opened,
    kept: Rc<RefCell<Vec<Value>>>,
    model: Rc<PresetsModel>,
}

fn shown(all: Vec<Value>) -> Shown {
    let (opened, kept) = (opened(), Rc::new(RefCell::new(all)));
    let answers = kept.clone();
    opened
        .calls
        .answer("ListPresets", move |_| Ok(json!(*answers.borrow())));
    let model = PresetsModel::new(opened.workspace.clone(), &opened.scope);
    model.set_shown(true);
    opened.runtime.run();
    Shown {
        opened,
        kept,
        model,
    }
}

impl Shown {
    fn one(&self, id: &str) -> Option<Preset> {
        let all = self.model.shown().expect("read");
        all.into_iter().find(|one| one.id == id)
    }

    /// What `tag` was asked, without its command's id.
    fn asked(&self, tag: &str) -> Value {
        let mut made = self.opened.calls.made_of(tag).pop().expect("asked");
        made.as_object_mut().expect("a payload").remove("commandId");
        made
    }

    fn refuses(&self, tag: &str) {
        let gone = ErrorCode::NotFound(ErrorCodeNotFound::default());
        self.opened.calls.refuse(tag, gone);
    }
}

#[test]
fn a_model_is_named_by_its_agent_and_the_agents_own_as_default() {
    let own = Choice {
        agent_id: "codex".to_owned(),
        model: None,
        effort: None,
    };
    assert_eq!(choice_of(Some("codex/default"), None), Some(own.clone()));
    assert_eq!(choice_of(Some("codex"), None), Some(own.clone()));
    assert_eq!(named_of(&own), "codex/default");
    let named = choice_of(Some("opencode/a/b"), Some("high")).expect("a choice");
    assert_eq!(named.model.as_deref(), Some("a/b"));
    assert_eq!(named_of(&named), "opencode/a/b");
    assert_eq!(choice_of(None, Some("high")), None);
}

#[test]
fn a_built_in_one_is_tuned_as_the_persons_own_and_its_row_closes_once_kept() {
    let shown = shown(vec![prototype(false)]);
    shown.opened.calls.accept("TunePreset");
    let one = shown.one("builtin:prototype").expect("the preset");
    shown.model.toggle(&one);
    shown.model.tune(|tuning| {
        assert_eq!(tuning.lead, None, "it names no model");
        tuning.lead = choice_of(Some("codex/gpt"), Some("high"));
        tuning.brief = "Three directions.".to_owned();
    });
    shown.model.save();
    assert!(shown.model.opened().is_some(), "open until kept");
    *shown.kept.borrow_mut() = vec![prototype(true)];
    shown.opened.runtime.run();
    assert_eq!(
        shown.asked("TunePreset"),
        json!({
            "id": "builtin:prototype",
            "tuning": {
                "lead": "codex/gpt", "effort": "high", "reviewer": null, "reviewerEffort": null,
                "brief": "Three directions.",
            },
        })
    );
    assert_eq!(shown.model.opened(), None);
    let one = shown.one("builtin:prototype").expect("the preset");
    assert_eq!(one.tuned, Some(true));
}

#[test]
fn reset_it_is_the_built_in_from_the_press_whatever_an_older_read_says() {
    let shown = shown(vec![prototype(true)]);
    shown.opened.calls.hold("ResetPreset");
    shown.model.resets("builtin:prototype");
    let one = shown.one("builtin:prototype").expect("the preset");
    assert_eq!(
        (one.tuned, one.parts.lead, one.lead_name),
        (None, None, None)
    );
    // Read with it untuned, it is the read's to show, tuned again too.
    *shown.kept.borrow_mut() = vec![prototype(false)];
    shown.opened.runtime.run();
    shown.opened.calls.let_go("ResetPreset");
    shown.opened.runtime.run();
    assert_eq!(shown.one("builtin:prototype").expect("it").tuned, None);
}

#[test]
fn one_that_couldnt_be_reset_or_removed_comes_back_saying_why() {
    let shown = shown(vec![prototype(true), own()]);
    shown.refuses("ResetPreset");
    shown.refuses("RemovePreset");
    shown.model.resets("builtin:prototype");
    shown.opened.runtime.run();
    assert_eq!(
        shown.one("builtin:prototype").expect("it").tuned,
        Some(true)
    );
    assert!(shown.model.failed().is_some());
    shown.model.removes("own1");
    assert_eq!(shown.model.failed(), None, "each says its own");
    assert_eq!(shown.one("own1"), None, "gone at once");
    shown.opened.runtime.run();
    assert!(shown.one("own1").is_some());
    assert!(shown.model.failed().is_some());
}

#[test]
fn the_persons_own_is_edited_with_whether_it_is_kept_to_its_project_and_says_a_refusal_in_it() {
    let shown = shown(vec![own()]);
    shown.refuses("EditPreset");
    let one = shown.one("own1").expect("the preset");
    shown.model.toggle(&one);
    shown.model.edit(|editing| {
        editing.name = "Writing".to_owned();
        editing.only = true;
    });
    shown.model.save();
    shown.opened.runtime.run();
    let asked = shown.asked("EditPreset");
    assert_eq!(
        (&asked["name"], &asked["projectOnly"]),
        (&json!("Writing"), &json!(true))
    );
    let open = shown.model.opened().expect("still open");
    assert!(open.failed.is_some());
    assert!(matches!(open.open, Open::Edit(editing) if editing.name == "Writing"));
    // Its Edit, pressed again, closes it.
    shown.model.toggle(&one);
    assert_eq!(shown.model.opened(), None);
}

#[test]
fn what_is_written_after_save_is_pressed_stays_to_be_saved_too() {
    let shown = shown(vec![own()]);
    shown.opened.calls.accept("EditPreset");
    shown.opened.calls.hold("EditPreset");
    shown.model.toggle(&shown.one("own1").expect("the preset"));
    shown.model.edit(|one| one.name = "Guides".to_owned());
    shown.model.save();
    shown.opened.runtime.run();
    shown
        .model
        .edit(|one| one.parts.brief = "Try it, twice.".to_owned());
    assert!(shown.opened.calls.let_go("EditPreset"));
    shown.opened.runtime.run();
    let open = shown.model.opened().expect("still open").open;
    assert!(matches!(open, Open::Edit(one) if one.parts.brief == "Try it, twice."));
    // Saved again, with nothing written since, it closes.
    shown.model.save();
    shown.opened.runtime.run();
    assert!(shown.opened.calls.let_go("EditPreset"));
    shown.opened.runtime.run();
    assert_eq!(shown.model.opened(), None);
}
