//! What the crate's tests share: the vectors and the store each case has (apps/runtime/crates/store/tests/support), who is
//! in it, and JSON read and compared.
#![allow(dead_code, reason = "each test file uses its own part")]

#[path = "../../../store/tests/support/mod.rs"]
pub mod support;

use std::sync::Arc;

use althar_agents::connection::PermissionRequest;
use althar_git::environment::Environment;
use althar_git::push_guard::Guards;
use althar_git::{Git, Parts};
use althar_kit::background::AfterOpen;
use althar_kit::clock::SystemClock;
use althar_kit::machine::spawner::Lanes;
use althar_record::json::Json;
use althar_record::{Ledger, fields};
use althar_rt_place::policy::permissions::judge::Judges;
use althar_rt_place::policy::permissions::{self as asking, Permissions, RequestContext, Role};
use althar_rt_place::policy::questions::Questions;
use althar_rt_place::policy::revisions::{Reviser, RulesChange, Said};
use althar_rt_store::follow_ups::FollowUps;
use althar_rt_store::{ActError, Cpu, Instance, Live, Reads};
use althar_rules::system::Machine;
use serde::Serialize;
use serde::de::DeserializeOwned;

use support::home::{Home, PERSON, PROJECT, SESSION, THREAD};

pub const SYSTEM: &str = "act_00000000000000000000000000000002";

pub fn instance() -> Instance {
    Instance {
        workspace_id: "ws_00000000000000000000000000000001".to_owned(),
        device_id: "dev_00000000000000000000000000000001".to_owned(),
        person_id: PERSON.to_owned(),
        system_id: SYSTEM.to_owned(),
        coordinator_id: PERSON.to_owned(),
    }
}

pub fn json(value: &impl Serialize) -> Json {
    Json::parse(&serde_json::to_string(value).unwrap()).unwrap()
}

pub fn read_as<T: DeserializeOwned>(value: &Json) -> T {
    serde_json::from_str(&value.text()).unwrap()
}

/// A part of a case, where it says it.
pub fn part<T: DeserializeOwned>(value: &Json, name: &str) -> Option<T> {
    value.get(name).map(read_as)
}

/// The same whatever order each object's fields are in.
#[track_caller]
pub fn same(name: &str, mine: &Json, theirs: &Json) {
    assert_eq!(mine.canonical(), theirs.canonical(), "{name}");
}

/// What can be taken back, as a change says it: left out, null, or said.
fn said<T: DeserializeOwned>(change: &Json, name: &str) -> Said<T> {
    match change.get(name) {
        None => Said::Not,
        Some(Json::Null) => Said::Back,
        Some(value) => Said::As(read_as(value)),
    }
}

/// A change of the rules, as a case says it.
pub fn change_of(change: &Json) -> RulesChange {
    fn of<T: DeserializeOwned>(change: &Json, name: &str) -> Option<T> {
        change.get(name).map(read_as)
    }
    RulesChange {
        permissions: of(change, "permissions"),
        allow_everything: of(change, "allowEverything"),
        always_ask: of(change, "alwaysAsk"),
        never: of(change, "never"),
        always_allow: of(change, "alwaysAllow"),
        commands: of(change, "commands"),
        end: said(change, "end"),
        resolve_conflicts: of(change, "resolveConflicts"),
        push_commits: of(change, "pushCommits"),
        post_screenshots: of(change, "postScreenshots"),
        trusted_bots: of(change, "trustedBots"),
        leads_reach_web: of(change, "leadsReachWeb"),
        branch_pattern: said(change, "branchPattern"),
        title_pattern: said(change, "titlePattern"),
        repository_files: of(change, "repositoryFiles"),
        move_issues: of(change, "moveIssues"),
        link_issues: of(change, "linkIssues"),
        after_merge_review: of(change, "afterMergeReview"),
        works_in: of(change, "worksIn"),
        usage_limit: of(change, "usageLimit"),
        accounts: of(change, "accounts"),
        sandbox: of(change, "sandbox"),
    }
}

/// What an agent asks leave for, as a case says it.
pub fn permission_request(said: &Json) -> PermissionRequest {
    let or_none = |name: &str| said.text_of(name).unwrap_or_default().to_owned();
    PermissionRequest {
        session_id: or_none("sessionId"),
        tool_call_id: or_none("toolCallId"),
        title: or_none("title"),
        kind: part(said, "kind").unwrap(),
        raw_input: part(said, "rawInput"),
        paths: part(said, "paths").unwrap_or_default(),
        options: part(said, "options").unwrap_or_default(),
        mcp: part(said, "mcp"),
        althar: part(said, "althar"),
    }
}

/// Althar's git, reading no config but a repository's own.
pub fn git() -> Git {
    let quiet = [
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
    ];
    let own = std::env::vars().filter(|(name, _)| !name.starts_with("GIT_"));
    let own = own.chain(quiet.map(|(name, value)| (name.to_owned(), value.to_owned())));
    Git::new(Parts {
        spawner: Arc::new(Lanes::new()),
        clock: Arc::new(SystemClock),
        opened: AfterOpen::immediate(),
        environment: Environment::of(own),
    })
}

/// What decides requests and asks questions over a store, with the coordinator's judging and the guard given.
pub fn asking(
    home: &Home,
    live: Live,
    judges: Arc<dyn Judges>,
    guards: Arc<Guards>,
) -> (Permissions, Questions) {
    let coordinated = Instance {
        coordinator_id: "act_00000000000000000000000000000003".to_owned(),
        ..instance()
    };
    let follow_ups = FollowUps::followed(
        home.ledger.clone(),
        home.background.clone(),
        home.scope.child(),
        "rt_00000000000000000000000000000001".to_owned(),
        // Nothing follows from a call here, so what one owed is done at once.
        |_, _| &[],
    );
    let permissions = Permissions::new(asking::Parts {
        ledger: home.ledger.clone(),
        reads: Reads::new(home.ledger.store().clone()),
        instance: coordinated.clone(),
        live: live.clone(),
        follow_ups: follow_ups.clone(),
        judges,
        git: git(),
        guards,
        machine: Machine::local(),
        cpu: Cpu::default(),
        background: home.background.clone(),
        scope: home.scope.child(),
    });
    let (background, scope) = (home.background.clone(), home.scope.child());
    let questions = Questions::new(
        home.ledger.clone(),
        coordinated,
        live,
        follow_ups,
        background,
        scope,
    );
    (permissions, questions)
}

/// A request of a lead's in a worktree, its answers as an agent of the TypeScript's fakes says them.
pub fn lead(rules: Role) -> RequestContext {
    RequestContext {
        project_id: PROJECT.to_owned(),
        thread_id: THREAD.to_owned(),
        task_id: Some("task_00000000000000000000000000000001".to_owned()),
        session_id: SESSION.to_owned(),
        meanings: read_as(&fields! {
            "rejectAndContinue" => Json::List(vec![Json::from("decline")]),
            "rejectAndStop" => Json::List(vec![Json::from("cancel")]),
            "carryOn" => "decline",
            "allowScopes" => fields! { "allow_once" => "once" },
        }),
        rules,
        sandbox: None,
        shell: None,
    }
}

/// The person changes the project's rules.
pub async fn revise(ledger: &Ledger, change: RulesChange) -> Result<(), ActError> {
    let changed = ledger.write(None, move |writing| {
        let instance = instance();
        let by = Reviser {
            instance: &instance,
            actor_id: PERSON,
        };
        by.set(writing, PROJECT, change, None)?;
        Ok(())
    });
    changed.await
}
