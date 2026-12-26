//! What a project's settings change, as their view models keep it: its rules (`tests/renderer/features/rules`), the
//! tracker it is bound to, what it runs and how its repositories' folders are set up.

mod support;

use althar_contract::{ConnectionList, ErrorCode, ErrorCodeNotFound, ProjectRulesView, RuleKind};
use althar_window::features::project_settings::model::ProjectSettingsModel;
use althar_window::features::project_settings::setups::{Lines, SetupsModel};
use althar_window::features::project_settings::tracker::ProjectTrackerModel;
use althar_window::features::rules::lists::{
    Added, AskKind, Place, lists_with, lists_with_ask, never_asks, place_of, sandbox_edited,
    with_command,
};
use althar_window::features::rules::model::{Change, RulesModel, one, with_change};
use althar_window::features::runs::model::{Keeping, RunsModel};
use althar_window::shared::words::names::NameKind;
use serde_json::{Value, json};

use support::{Opened, opened};

fn rules_json(over: &Value) -> Value {
    let mut rules = json!({
        "projectId": "p1",
        "revision": 1,
        "permissions": "rules",
        "allowEverything": false,
        "alwaysAsk": ["force-push"],
        "never": [],
        "alwaysAllow": [],
        "commands": [],
        "end": null,
        "worksIn": "worktree",
        "resolveConflicts": false,
        "pushCommits": true,
        "postScreenshots": false,
        "trustedBots": [],
        "suggestedBots": [],
        "leadsReachWeb": true,
        "usageLimit": "move",
        "rotateAccounts": true,
        "accountStrategy": "most_room",
        "onlyAccounts": null,
        "branchPattern": null,
        "titlePattern": null,
        "moveIssues": true,
        "linkIssues": true,
        "afterMergeReview": "major",
        "repositoryFiles": { "writeSkills": false, "writeOpenSpec": false, "pushProtected": false },
        "conventions": [],
        "sandbox": {
            "commands": ["vitest", "ps"],
            "hosts": [],
            "edits": { "commands": { "added": [], "removed": [] }, "hosts": { "added": [], "removed": [] } },
        },
        "tally": [],
    });
    if let (Some(rules), Some(over)) = (rules.as_object_mut(), over.as_object()) {
        rules.extend(over.clone());
    }
    rules
}

fn rules(over: Value) -> ProjectRulesView {
    serde_json::from_value(rules_json(&over)).expect("rules")
}

fn rules_model(opened: &Opened) -> RulesModel {
    opened
        .calls
        .answer("GetProjectRules", |_| Ok(rules_json(&json!({}))));
    opened.calls.answer("ListProjects", |_| {
        Ok(json!({ "projects": [], "cursor": 0 }))
    });
    let model = RulesModel::new(opened.workspace.clone(), "p1", &opened.scope);
    opened.runtime.run();
    model
}

#[test]
fn a_kind_sits_on_one_list() {
    let before = rules(json!({ "never": ["deploy"], "alwaysAsk": ["deploy", "force-push"] }));
    assert_eq!(place_of(&before, RuleKind::Deploy), Place::Never);
    assert_eq!(place_of(&before, RuleKind::Speak), Place::Rest);
    let lists = lists_with(&before, RuleKind::ForcePush, Place::Allow);
    assert_eq!(lists.never, [RuleKind::Deploy]);
    assert!(lists.always_ask.is_empty());
    assert_eq!(lists.always_allow, [RuleKind::ForcePush]);
}

#[test]
fn what_cant_be_undone_moves_whole_to_never_and_back() {
    let before = rules(json!({}));
    let never = with_change(
        &before,
        Some(Change::from(lists_with_ask(
            &before,
            AskKind::History,
            true,
        ))),
    );
    assert!(never_asks(&never, AskKind::History));
    assert_eq!(never.never.len(), 4);
    let back = lists_with_ask(&never, AskKind::History, false);
    assert!(back.never.is_empty());
    assert_eq!(back.always_ask.len(), 4);
}

#[test]
fn going_ahead_never_takes_the_place_of_what_asks() {
    use althar_contract::CommandRuleDecision::{Allow, Ask, Never};
    let before = rules(json!({ "commands": [{ "pattern": "git push", "decision": "ask" }] }));
    assert_eq!(
        with_command(&before, Ask, " git   push ", false),
        Added::There
    );
    assert!(matches!(
        with_command(&before, Allow, "git push", false),
        Added::Problem(_)
    ));
    // Never comes first, so it takes the place; the whole line is another rule.
    let Added::Commands(never) = with_command(&before, Never, "git push", false) else {
        panic!("it is added");
    };
    assert_eq!(never.len(), 1);
    let Added::Commands(exact) = with_command(&before, Allow, "git push", true) else {
        panic!("it is added");
    };
    assert_eq!(exact.len(), 2);
}

#[test]
fn the_sandbox_shows_its_edits() {
    let before = rules(json!({}));
    let edits = sandbox_edited(&before.sandbox.edits.commands, "ps", false);
    let after = with_change(&before, Some(json!({ "sandbox": { "commands": edits } })));
    assert_eq!(after.sandbox.commands, ["vitest"]);
    let edits = sandbox_edited(&after.sandbox.edits.commands, "ps", true);
    assert!(edits.removed.is_empty());
    let again = with_change(&after, Some(json!({ "sandbox": { "commands": edits } })));
    assert_eq!(again.sandbox.commands, ["vitest", "ps"]);
}

#[test]
fn rules_change_at_once_one_after_another() {
    let opened = opened();
    let model = rules_model(&opened);
    opened.calls.hold("SetProjectRules");
    let revision = std::cell::Cell::new(1);
    opened.calls.answer("SetProjectRules", move |asked| {
        revision.set(revision.get() + 1);
        let mut kept = json!({ "revision": revision.get(), "leadsReachWeb": false });
        if asked.get("allowEverything").is_some() {
            kept["allowEverything"] = json!(true);
        }
        Ok(rules_json(&kept))
    });
    model.set(one("leadsReachWeb", false));
    model.set(one("allowEverything", true));
    let shown = model.rules().expect("read");
    assert!(!shown.leads_reach_web && shown.allow_everything, "at once");
    opened.runtime.run();
    assert_eq!(
        opened.calls.made_of("SetProjectRules").len(),
        1,
        "the second waits for the first"
    );
    opened.calls.let_go("SetProjectRules");
    opened.runtime.run();
    assert!(
        model.rules().expect("read").allow_everything,
        "what is still on its way shows over the first's answer"
    );
    opened.calls.let_go("SetProjectRules");
    opened.runtime.run();
    let kept = model.rules().expect("read");
    assert!(kept.allow_everything && !kept.leads_reach_web);
    assert_eq!(model.error(), None);
}

#[test]
fn a_list_names_the_revision_it_was_worked_out_from() {
    let opened = opened();
    let model = rules_model(&opened);
    opened.calls.answer("SetProjectRules", |_| {
        Ok(rules_json(&json!({ "revision": 2 })))
    });
    model.change(|now| {
        Some(Change::from(lists_with(
            now,
            RuleKind::Deploy,
            Place::Never,
        )))
    });
    model.set(one("leadsReachWeb", true));
    opened.runtime.run();
    let made = opened.calls.made_of("SetProjectRules");
    assert_eq!(made[0]["expectedRevision"], 1);
    assert_eq!(made[1].get("expectedRevision"), None);
}

#[test]
fn a_rule_that_didnt_hold_goes_back_and_says_why() {
    let opened = opened();
    let model = rules_model(&opened);
    opened.calls.refuse(
        "SetProjectRules",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    model.set(one("leadsReachWeb", false));
    assert!(!model.rules().expect("read").leads_reach_web);
    opened.runtime.run();
    assert!(model.rules().expect("read").leads_reach_web);
    assert!(model.error().is_some());
}

#[test]
fn a_pattern_that_cant_be_followed_isnt_saved() {
    let opened = opened();
    let model = rules_model(&opened);
    model.set_pattern(NameKind::Branch, Some("me/{key}"));
    opened.runtime.run();
    assert!(model.pattern_error(NameKind::Branch).is_some());
    assert!(opened.calls.made_of("SetProjectRules").is_empty());
}

#[test]
fn what_was_said_of_a_note_that_didnt_hold_is_there_again() {
    let opened = opened();
    for name in ["ListProjects", "GetProjectRules", "GetProjectPulse"] {
        opened
            .calls
            .refuse(name, ErrorCode::NotFound(ErrorCodeNotFound::default()));
    }
    opened.calls.answer("GetProjectNotes", |_| {
        Ok(json!([{
            "id": "note_1", "body": "Drafts need a card.", "createdAt": "2026-10-01T09:00:00.000Z", "keptBy": "coordinator",
        }]))
    });
    opened.calls.refuse(
        "EditProjectNote",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    let model = ProjectSettingsModel::new(opened.workspace.clone(), "p1", &opened.scope);
    opened.runtime.run();
    let body = || model.notes().expect("read")[0].body.clone();
    model.edit_note("note_1", "On Linear only.");
    assert_eq!(body(), "On Linear only.", "at once");
    opened.runtime.run();
    assert_eq!(body(), "Drafts need a card.");
    assert!(model.note_failed().is_some());
    let unsent = [("note_1".to_owned(), "On Linear only.".to_owned())];
    assert_eq!(model.notes_unsent(), unsent);
    // Said again before the first is answered, only the last comes back.
    model.edit_note("note_1", "On Jira only.");
    model.edit_note("note_1", "On both.");
    assert!(model.notes_unsent().is_empty());
    opened.runtime.run();
    assert_eq!(
        model.notes_unsent(),
        [("note_1".to_owned(), "On both.".to_owned())]
    );
    model.put_note_back("note_1");
    assert!(model.notes_unsent().is_empty());
}

#[test]
fn a_tracker_chosen_shows_at_once_and_goes_back_where_it_didnt_hold() {
    let list: ConnectionList = serde_json::from_value(json!({
        "cursor": 1,
        "places": [],
        "products": [{
            "product": "linear", "service": "linear", "name": "Linear", "host": false, "tracker": true,
            "hostedUrl": "https://linear.app", "selfHosted": false, "workspaces": true, "browserSignIn": false,
            "tokenNeeds": null, "tokenPrefixes": [], "tokenHelpForKey": null, "keyChecks": [],
        }],
        "connections": [],
    }))
    .expect("a list");
    let opened = opened();
    opened.calls.answer("GetProjectTracker", |_| {
        Ok(json!({
            "connectionId": "gone_1", "container": null,
            "gone": { "product": "linear", "webUrl": "https://linear.app", "workspace": "FNT" },
        }))
    });
    let model = ProjectTrackerModel::new(opened.workspace.clone(), "p1", &opened.scope);
    opened.runtime.run();
    let shown = model.shown(Some(&list));
    assert!(shown.gone, "the one it was bound to is a choice still");
    assert_eq!(shown.value.as_deref(), Some("gone_1"));
    assert!(shown.trackers[0].label.contains("Linear · FNT"));
    opened.calls.refuse(
        "SetProjectTracker",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    model.choose(None);
    assert_eq!(model.shown(Some(&list)).value, None, "at once");
    opened.runtime.run();
    assert_eq!(model.shown(Some(&list)).value.as_deref(), Some("gone_1"));
    assert!(model.failed().is_some());
}

#[test]
fn a_setup_shows_until_its_last_change_is_read_back() {
    let opened = opened();
    opened.calls.hold("SetRepository");
    opened.calls.accept("SetRepository");
    opened.calls.answer("GetRepositories", |_| Ok(json!([])));
    let model = SetupsModel::new(opened.workspace.clone(), "p1", &opened.scope);
    let lines = |command: &str| {
        Some(Lines {
            commands: vec![command.to_owned()],
            ..Lines::default()
        })
    };
    model.change("r1", lines("bun install"));
    model.change("r1", lines("bun ci"));
    let commands = || model.shown("r1", None).map(|setup| setup.commands);
    assert_eq!(commands(), Some(vec!["bun ci".to_owned()]));
    opened.runtime.run();
    assert_eq!(opened.calls.made_of("SetRepository").len(), 1, "in turn");
    opened.calls.let_go("SetRepository");
    opened.runtime.run();
    assert_eq!(
        commands(),
        Some(vec!["bun ci".to_owned()]),
        "the newest still"
    );
    opened.calls.let_go("SetRepository");
    opened.runtime.run();
    assert_eq!(commands(), None, "what is kept shows again");
}

#[test]
fn what_runs_is_put_in_order_and_dropped_at_once() {
    let opened = opened();
    opened.calls.hold("OrderRunnables");
    opened.calls.refuse(
        "OrderRunnables",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    opened.calls.refuse(
        "DropRunnable",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    let run = |id: &str| json!({ "id": id, "name": null, "command": id, "own": false, "from": "person", "repository": "kiln" });
    let snapshot: althar_contract::CoordinatorSnapshot = serde_json::from_value(json!({
        "project": { "id": "p1", "name": "Kiln", "ink": "teal" },
        "thread": null, "session": null, "items": [], "cursor": 0,
        "runnables": [run("dev"), run("docs")],
    }))
    .unwrap_or_default();
    let mut snapshot = snapshot;
    if snapshot.runnables.is_empty() {
        snapshot.runnables =
            serde_json::from_value(json!([run("dev"), run("docs")])).expect("runs");
    }
    opened.workspace.reads().set(
        &althar_client::reads::keys::coordinator("p1").key,
        move |_| Some(snapshot),
    );
    let model = RunsModel::new(opened.workspace.clone(), "p1", &opened.scope);
    let ids = || -> Vec<String> {
        model
            .shown()
            .unwrap_or_default()
            .into_iter()
            .map(|one| one.id)
            .collect()
    };
    assert_eq!(ids(), ["dev", "docs"]);
    model.order(vec!["docs".to_owned(), "dev".to_owned()]);
    assert_eq!(ids(), ["docs", "dev"], "at once");
    opened.runtime.run();
    opened.calls.let_go("OrderRunnables");
    opened.runtime.run();
    assert_eq!(ids(), ["dev", "docs"], "refused, what is kept shows again");
    assert!(model.error().is_some());
    model.drop_one("dev");
    assert_eq!(ids(), ["docs"], "gone at once");
    opened.runtime.run();
    assert_eq!(ids(), ["dev", "docs"], "and back");
}

#[test]
fn what_runs_is_read_again_once_scripts_are_kept() {
    let opened = opened();
    let scripts: Vec<althar_contract::RepositoryScript> = serde_json::from_value(json!([
        { "name": "dev", "body": "vite", "command": "npm run dev", "package": "kiln", "repository": "kiln" },
    ]))
    .expect("scripts");
    opened
        .calls
        .answer("KeepRunnable", |_| Ok(json!({ "id": "dev" })));
    let model = RunsModel::new(opened.workspace.clone(), "p1", &opened.scope);
    opened.runtime.run();
    let before = opened.calls.made_of("GetCoordinator").len();
    let kept = std::rc::Rc::new(std::cell::Cell::new(false));
    let told = kept.clone();
    model.keep_scripts(&scripts, move || told.set(true));
    assert!(model.busy(), "at once");
    opened.runtime.run();
    assert!(kept.get());
    assert!(!model.busy());
    assert!(
        opened.calls.made_of("GetCoordinator").len() > before,
        "a project's settings show no conversation to read it for them"
    );
}

#[test]
fn a_name_that_didnt_hold_is_there_again_to_send() {
    let opened = opened();
    opened.calls.refuse(
        "RenameProject",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    let model = ProjectSettingsModel::new(opened.workspace.clone(), "p1", &opened.scope);
    model.rename("Merlin");
    assert_eq!(model.name_unsent(), None, "on its way");
    opened.runtime.run();
    assert!(model.failed().is_some());
    assert_eq!(model.name_unsent().as_deref(), Some("Merlin"));
    opened.calls.accept("RenameProject");
    model.rename("Kite");
    opened.runtime.run();
    assert_eq!(model.name_unsent(), None);
}

#[test]
fn a_dialog_opened_since_is_neither_closed_nor_spoken_in_by_what_the_last_was_keeping() {
    let opened = opened();
    let model = RunsModel::new(opened.workspace.clone(), "p1", &opened.scope);
    let closed = std::rc::Rc::new(std::cell::Cell::new(0));
    let keep = || {
        let told = closed.clone();
        model.keep(Keeping::default(), move || told.set(told.get() + 1));
        opened.runtime.run();
    };
    opened.calls.hold("KeepRunnable");
    opened.calls.accept("KeepRunnable");
    keep();
    model.leave();
    assert!(!model.busy(), "another has its own to keep");
    assert!(opened.calls.let_go("KeepRunnable"));
    opened.runtime.run();
    assert_eq!(closed.get(), 0);
    opened.calls.refuse(
        "KeepRunnable",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    keep();
    model.leave();
    assert!(opened.calls.let_go("KeepRunnable"));
    opened.runtime.run();
    assert_eq!(model.error(), None);
}
