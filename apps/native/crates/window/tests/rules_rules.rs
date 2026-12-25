//! A project's rules (the renderer's `rules.test.tsx` and `rulesChoices.test.tsx`), by what the section shows and what
//! it saves. What the Tasks' sentences say of them is tested with the Tasks.

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::Failed;
use althar_client::reads::{Again, keys};
use althar_contract::{
    ApiError, CommandRuleDecision, ErrorCode, ErrorCodeRulesChanged, Lane, ProjectRulesView,
    RuleKind,
};
use althar_window::features::rules::lists::{
    Added, AskKind, Place, command_id, lists_with, lists_with_ask, never_asks, place_of,
    sandbox_edited, with_command, with_decision,
};
use althar_window::features::rules::model::{RulesModel, one, with_change};
use serde_json::{Value, json};

use support::{Opened, opened};

fn project_rules(with: Value) -> Value {
    let mut rules = json!({
        "projectId": "p1", "revision": 1, "permissions": "rules", "allowEverything": false,
        "alwaysAsk": ["default-branch", "force-push", "many-branches", "delete-branch", "deploy", "outside"],
        "never": [], "alwaysAllow": [], "commands": [], "end": null, "worksIn": "worktree",
        "resolveConflicts": false, "pushCommits": true, "postScreenshots": false, "trustedBots": [],
        "suggestedBots": [], "leadsReachWeb": true, "usageLimit": "move", "rotateAccounts": true,
        "accountStrategy": "most_room", "onlyAccounts": null, "branchPattern": null, "titlePattern": null,
        "moveIssues": true, "linkIssues": true, "afterMergeReview": "major",
        "repositoryFiles": { "writeSkills": false, "writeOpenSpec": false, "pushProtected": false },
        "conventions": [{ "repository": "api", "branch": null, "title": null, "template": null }],
        "sandbox": {
            "commands": ["bunx playwright", "node scripts/e2e.ts", "ps", "env -i"],
            "hosts": ["github.com", "registry.npmjs.org"],
            "edits": { "commands": { "added": [], "removed": [] }, "hosts": { "added": [], "removed": [] } },
        },
        "tally": [
            { "kind": "outside", "asked": 13, "allowed": 13, "refused": 0, "workedAround": 0 },
            { "kind": "unclear", "asked": 0, "allowed": 0, "refused": 5, "workedAround": 4 },
        ],
    });
    let all = rules.as_object_mut().expect("rules");
    all.extend(with.as_object().expect("rules").clone());
    rules
}

/// The rules on a runtime that keeps them as Althar does: each change a revision, and one of a list only against the
/// revision it names.
struct Set {
    opened: Opened,
    model: RulesModel,
    kept: Rc<RefCell<ProjectRulesView>>,
}

fn rules_of(with: Value) -> Set {
    let opened = opened();
    let kept: ProjectRulesView =
        serde_json::from_value(project_rules(with)).expect("rules the contract reads");
    let kept = Rc::new(RefCell::new(kept));
    let read = kept.clone();
    opened
        .calls
        .answer("GetProjectRules", move |_| Ok(json!(*read.borrow())));
    let saved = kept.clone();
    opened.calls.answer("SetProjectRules", move |payload| {
        let mut change = payload.clone();
        let all = change.as_object_mut().expect("a change");
        let mut kept = saved.borrow_mut();
        if let Some(expected) = all.remove("expectedRevision") {
            assert_eq!(
                expected,
                json!(kept.revision),
                "against the rules as they are"
            );
        }
        all.remove("commandId");
        *kept = with_change(&kept, Some(change));
        kept.revision.0 += 1.;
        Ok(json!(*kept))
    });
    let model = RulesModel::new(opened.workspace.clone(), "p1", &opened.scope);
    opened.runtime.run();
    Set {
        opened,
        model,
        kept,
    }
}

impl Set {
    fn now(&self) -> Rc<ProjectRulesView> {
        self.model.rules().expect("the rules, read")
    }

    /// Each change asked for, without its command's id.
    fn asked(&self) -> Vec<Value> {
        self.opened.runtime.run();
        let mut made = self.opened.calls.made_of("SetProjectRules");
        for one in &mut made {
            one.as_object_mut().expect("a payload").remove("commandId");
        }
        made
    }

    fn last(&self) -> Value {
        self.asked().last().cloned().unwrap_or_default()
    }

    fn place(&self, kind: RuleKind) -> Place {
        place_of(&self.now(), kind)
    }

    fn put(&self, kind: RuleKind, to: Place) {
        self.model
            .change(move |now| Some(lists_with(now, kind, to).into()));
    }

    /// The commands with a rule of their own, as kept.
    fn commands(&self) -> Vec<String> {
        let commands = &self.now().commands;
        commands.iter().map(|rule| rule.pattern.clone()).collect()
    }

    /// Adds a command, worked out from the rules as they are when it is saved.
    fn add(&self, typed: &'static str, decision: CommandRuleDecision, exact: bool) {
        self.model
            .change(move |now| match with_command(now, decision, typed, exact) {
                Added::Commands(commands) => Some(one("commands", commands)),
                Added::Problem(_) | Added::There => None,
            });
    }
}

const ASK: CommandRuleDecision = CommandRuleDecision::Ask;
const ALLOW: CommandRuleDecision = CommandRuleDecision::Allow;
const NEVER: CommandRuleDecision = CommandRuleDecision::Never;

#[test]
fn reads_each_kind_where_it_sits() {
    let set = rules_of(json!({
        // On two lists, as an older screen could leave it: Never comes first, so it reads there alone.
        "never": ["force-push"], "alwaysAsk": ["force-push", "deploy"], "alwaysAllow": ["outside"],
    }));
    assert_eq!(set.place(RuleKind::ForcePush), Place::Never);
    assert_eq!(set.place(RuleKind::Deploy), Place::Ask);
    assert_eq!(set.place(RuleKind::Outside), Place::Allow);
    // On no list, it goes as anything else does.
    assert_eq!(set.place(RuleKind::Speak), Place::Rest);
}

#[test]
fn moves_a_kind_where_it_is_picked_on_one_list_and_off_the_others_against_the_revision_it_read() {
    let set = rules_of(json!({ "never": ["deploy"], "alwaysAllow": ["deploy"] }));
    set.put(RuleKind::ForcePush, Place::Never);
    // Shown before anything is answered.
    assert_eq!(set.place(RuleKind::ForcePush), Place::Never);
    assert_eq!(
        set.last(),
        json!({
            "projectId": "p1", "never": ["force-push", "deploy"],
            "alwaysAsk": ["default-branch", "many-branches", "delete-branch", "outside"], "alwaysAllow": [],
            "expectedRevision": 1,
        })
    );
    set.put(RuleKind::Outside, Place::Allow);
    let last = set.last();
    assert_eq!(
        last["alwaysAsk"],
        json!(["default-branch", "many-branches", "delete-branch"])
    );
    assert_eq!(last["alwaysAllow"], json!(["outside"]));
}

#[test]
fn puts_a_kind_back_with_anything_else_where_anything_else_does_not_go_ahead() {
    let set = rules_of(json!({ "permissions": "ask" }));
    assert_eq!(set.place(RuleKind::Speak), Place::Rest);
    set.put(RuleKind::Deploy, Place::Rest);
    assert_eq!(
        set.last(),
        json!({
            "projectId": "p1", "never": [],
            "alwaysAsk": ["default-branch", "force-push", "many-branches", "delete-branch", "outside"],
            "alwaysAllow": [], "expectedRevision": 1,
        })
    );
}

#[test]
fn changes_what_happens_to_anything_else_naming_no_revision() {
    let set = rules_of(json!({ "permissions": "ask" }));
    set.model.set(one("permissions", "rules"));
    assert_eq!(
        set.last(),
        json!({ "projectId": "p1", "permissions": "rules" })
    );
    set.model.set(one("leadsReachWeb", false));
    assert_eq!(
        set.last(),
        json!({ "projectId": "p1", "leadsReachWeb": false })
    );
}

#[test]
fn says_what_still_asks_with_everything_allowed() {
    let set = rules_of(json!({
        "allowEverything": true,
        "alwaysAsk": ["default-branch", "force-push", "many-branches", "delete-branch", "deploy", "outside", "speak"],
    }));
    assert!(
        AskKind::ALL
            .iter()
            .all(|kind| !never_asks(&set.now(), *kind))
    );
    set.model
        .change(|now| Some(lists_with_ask(now, AskKind::Publish, true).into()));
    let last = set.last();
    assert_eq!(last["never"], json!(["deploy"]));
    assert_eq!(
        last["alwaysAsk"],
        json!([
            "default-branch",
            "force-push",
            "many-branches",
            "delete-branch",
            "outside",
            "speak"
        ])
    );
    assert!(never_asks(&set.now(), AskKind::Publish));
}

#[test]
fn adds_a_command_by_how_it_starts_or_its_whole_line_exactly() {
    let set = rules_of(json!({}));
    set.add("gh  pr merge", NEVER, false);
    assert_eq!(
        set.last(),
        json!({
            "projectId": "p1", "commands": [{ "pattern": "gh pr merge", "decision": "never" }], "expectedRevision": 1,
        })
    );
    set.add("git  status --short", ALLOW, true);
    assert_eq!(
        set.last()["commands"][1],
        json!({ "pattern": "git  status --short", "decision": "allow", "match": "exact" })
    );
}

#[test]
fn never_lets_a_command_go_ahead_that_comes_first_elsewhere_and_moves_the_same_words() {
    let set = rules_of(json!({ "commands": [
        { "pattern": "bun test", "decision": "never" },
        { "pattern": "npm test", "decision": "ask" },
        { "pattern": "cargo build", "decision": "allow" },
    ] }));
    let now = set.now();
    let why = "“bun test” is already under Never. Take it out there first.";
    assert_eq!(
        with_command(&now, ALLOW, "bun test", false),
        Added::Problem(why.to_owned())
    );
    let Added::Problem(why) = with_command(&now, ALLOW, "npm  test", false) else {
        panic!("it can't go ahead");
    };
    assert!(why.contains("is already under Ask me"), "{why}");
    // Already there: nothing to change, and nothing asked.
    assert_eq!(
        with_command(&now, ALLOW, "cargo build", false),
        Added::There
    );
    set.add("cargo build", ALLOW, false);
    assert!(set.asked().is_empty());
    // Never takes the place of what went ahead.
    set.add("cargo build", NEVER, false);
    assert_eq!(
        set.last()["commands"],
        json!([
            { "pattern": "bun test", "decision": "never" },
            { "pattern": "npm test", "decision": "ask" },
            { "pattern": "cargo build", "decision": "never" },
        ])
    );
}

#[test]
fn changes_a_command_s_rule_where_it_stands() {
    let set = rules_of(json!({ "commands": [
        { "pattern": "npm publish", "decision": "never" }, { "pattern": "psql", "decision": "ask" },
    ] }));
    let id = command_id(&set.now().commands[0]);
    set.model
        .change(move |now| Some(one("commands", with_decision(now, &id, ASK))));
    assert_eq!(
        set.last(),
        json!({
            "projectId": "p1",
            "commands": [
                { "pattern": "npm publish", "decision": "ask" }, { "pattern": "psql", "decision": "ask" },
            ],
            "expectedRevision": 1,
        })
    );
}

#[test]
fn keeps_the_sandbox_s_lists_as_the_person_s_edits() {
    let set = rules_of(json!({ "revision": 4 }));
    let edit = |value: &'static str, add: bool| {
        set.model.change(move |now| {
            let edits = sandbox_edited(&now.sandbox.edits.commands, value, add);
            Some(json!({ "sandbox": { "commands": edits } }))
        });
    };
    edit("env -i", false);
    assert!(!set.now().sandbox.commands.contains(&"env -i".to_owned()));
    edit("bunx vitest run", true);
    assert!(
        set.now()
            .sandbox
            .commands
            .contains(&"bunx vitest run".to_owned())
    );
    assert_eq!(
        set.last(),
        json!({
            "projectId": "p1",
            "sandbox": { "commands": { "added": ["bunx vitest run"], "removed": ["env -i"] } },
            "expectedRevision": 5,
        })
    );
}

#[test]
fn keeps_every_command_added_quickly_each_saved_against_the_rules_the_last_one_left() {
    let set = rules_of(json!({}));
    let all = ["bun test", "bun install", "git fetch"];
    set.opened.calls.hold("SetProjectRules");
    for command in all {
        set.add(command, ALLOW, false);
    }
    assert_eq!(set.commands(), all);
    for sent in 1..=3 {
        assert_eq!(set.asked().len(), sent);
        assert!(set.opened.calls.let_go("SetProjectRules"));
        set.opened.runtime.run();
        assert_eq!(set.commands(), all);
    }
    assert_eq!(set.kept.borrow().commands.len(), 3);
}

#[test]
fn reads_the_rules_again_when_a_save_is_answered_while_a_newer_read_is_on_its_way() {
    let set = rules_of(json!({}));
    set.opened.calls.hold("SetProjectRules");
    set.put(RuleKind::ForcePush, Place::Never);
    set.opened.runtime.run();
    // A read begun before it was kept is on its way as it is answered, and lands after, without it.
    set.opened.calls.hold("GetProjectRules");
    let key = keys::rules("p1").key;
    let reads = set.opened.workspace.reads().clone();
    reads.invalidate(&key, Again::Shown, Lane::Immediate);
    set.opened.runtime.run();
    assert!(set.opened.calls.let_go("SetProjectRules"));
    set.opened.runtime.run();
    assert_eq!(set.opened.calls.held("GetProjectRules"), 2);
    // Kept meanwhile: a permission answered with always allow.
    {
        let mut kept = set.kept.borrow_mut();
        kept.revision.0 += 1.;
        kept.commands = serde_json::from_value(json!([
            { "pattern": "git status", "decision": "allow" },
        ]))
        .expect("commands");
    }
    // The older read, answered now, lands nowhere: the one after it does.
    while set.opened.calls.let_go("GetProjectRules") {
        set.opened.runtime.run();
        assert_eq!(set.place(RuleKind::ForcePush), Place::Never);
    }
    assert_eq!(set.commands(), ["git status"]);
}

#[test]
fn names_the_revision_it_read_and_reads_the_rules_again_when_they_had_moved_on() {
    let set = rules_of(json!({ "revision": 3 }));
    set.opened.calls.answer("SetProjectRules", |_| {
        let code = ErrorCode::RulesChanged(ErrorCodeRulesChanged::default());
        Err(Failed::of(ApiError::coded(code, "Refused.")))
    });
    let reads = set.opened.calls.made_of("GetProjectRules").len();
    set.put(RuleKind::ForcePush, Place::Never);
    set.put(RuleKind::Deploy, Place::Never);
    assert_eq!(set.last()["expectedRevision"], json!(3));
    // The second was worked out from the same rules, so it goes too.
    assert_eq!(set.asked().len(), 1);
    assert!(set.model.error().is_some());
    assert!(set.opened.calls.made_of("GetProjectRules").len() > reads);
    assert_eq!(set.place(RuleKind::ForcePush), Place::Ask);
}

#[test]
fn a_change_that_wasnt_kept_is_told_and_so_is_one_let_go_with_it() {
    let set = rules_of(json!({ "revision": 3 }));
    set.opened.calls.answer("SetProjectRules", |_| {
        let code = ErrorCode::RulesChanged(ErrorCodeRulesChanged::default());
        Err(Failed::of(ApiError::coded(code, "Refused.")))
    });
    let told = Rc::new(RefCell::new(Vec::new()));
    for name in ["first", "second"] {
        let told = told.clone();
        set.model.change_or(
            |_| Some(one("commands", json!([]))),
            move || told.borrow_mut().push(name),
        );
    }
    set.opened.runtime.run();
    assert_eq!(*told.borrow(), ["first", "second"]);
}

#[test]
fn says_what_went_wrong_saving_and_takes_it_back() {
    let set = rules_of(json!({}));
    set.opened.calls.answer("SetProjectRules", |_| {
        let mut error = ApiError::request_failed("The disk is full.");
        error.code = None;
        error.message = "The disk is full.".to_owned();
        Err(Failed::of(error))
    });
    set.put(RuleKind::ForcePush, Place::Never);
    assert_eq!(set.place(RuleKind::ForcePush), Place::Never);
    set.opened.runtime.run();
    assert!(
        set.model
            .error()
            .unwrap_or_default()
            .contains("disk is full")
    );
    assert_eq!(set.place(RuleKind::ForcePush), Place::Ask);
}

#[test]
fn keeps_no_change_made_before_they_are_read() {
    let opened = opened();
    opened.calls.hold("GetProjectRules");
    let model = RulesModel::new(opened.workspace.clone(), "p1", &opened.scope);
    opened.runtime.run();
    model.set(one("leadsReachWeb", false));
    opened.runtime.run();
    assert!(model.rules().is_none());
    assert!(opened.calls.made_of("SetProjectRules").is_empty());
}
