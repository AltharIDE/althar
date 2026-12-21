#![cfg(feature = "wip-project")]
//! What a project's header says, from what the window read: what it is made of, the hosts its repositories are on, the
//! tracker its tasks name, and its rules in a line.

use std::cell::RefCell;
use std::rc::Rc;

use althar_contract::{
    BoardTask, ConnectionList, Product, ProjectRulesView, ProjectTracker, ProjectTrackerContainer,
    ProjectTrackerGone, RepositoryHost,
};
use althar_window::features::project::front::{
    Host, MarkGlance, PartsInput, RepositoryPart, Tracker, connected_as, host_marks_of, parts_of,
    rules_line_of, tracker_id_of, tracker_url_of, trackers_of, trackers_with_binding,
};
use althar_window::shared::words::Brand;
use serde_json::{Value, json};

/// A value with `over` laid over it, as `{ ...base, ...over }`.
fn spread(mut base: Value, over: Value) -> Value {
    for (key, value) in over.as_object().cloned().unwrap_or_default() {
        base[key] = value;
    }
    base
}

fn task(over: Value) -> BoardTask {
    let base = json!({
        "taskId": "t1", "threadId": "th1", "title": "Add a retry", "slug": "add-a-retry", "kind": "change",
        "state": "done", "phase": "settled", "createdAt": "2026-10-01T09:00:00.000Z",
        "settledAt": "2026-10-01T09:00:00.000Z", "changed": null, "here": [], "issue": null,
        "branch": "althar/add-a-retry", "lead": "claude-code",
    });
    serde_json::from_value(spread(base, over)).unwrap_or_else(|error| panic!("a task: {error}"))
}

fn github() -> Host {
    serde_json::from_value(json!({
        "product": "github", "name": "GitHub", "webUrl": "https://github.com", "connected": true,
    }))
    .unwrap_or_else(|error| panic!("a host: {error}"))
}

/// Where a repository's work goes, as the runtime read it: on a host, and connected there or not.
fn on(product: &str, path: &str, state: Option<&str>) -> RepositoryHost {
    serde_json::from_value(json!({
        "product": product,
        "name": if product == "github" { "GitHub" } else { "GitLab" },
        "instance": null,
        "path": path,
        "url": format!("https://{product}.com/{path}"),
        "account": state.map(|state| json!({ "login": "me", "state": state })),
    }))
    .unwrap_or_else(|error| panic!("a host: {error}"))
}

fn gitlab_option() -> Value {
    json!({
        "product": "gitlab", "service": "gitlab", "name": "GitLab", "host": true, "tracker": true,
        "hostedUrl": "https://gitlab.com", "selfHosted": true, "browserSignIn": true, "tokenNeeds": null,
        "tokenPrefixes": ["glpat-"], "tokenHelpForKey": null, "keyChecks": [],
    })
}

fn github_connection() -> Value {
    json!({
        "id": "conn1", "product": "github", "name": "GitHub", "webUrl": "https://github.com",
        "account": { "login": "you", "name": "You" }, "auth": "device_flow", "state": "ready",
    })
}

/// What can be connected here, and what is: GitHub and Linear take a token; nothing connected yet.
fn connection_list_json() -> Value {
    json!({
        "cursor": 2,
        "connections": [],
        "products": [
            {
                "product": "github", "service": "github", "name": "GitHub", "host": true, "tracker": true,
                "hostedUrl": "https://github.com", "selfHosted": true, "browserSignIn": false, "tokenNeeds": null,
                "tokenPrefixes": ["github_pat_", "ghp_"], "tokenHelpForKey": null, "keyChecks": [],
            },
            {
                "product": "linear", "service": "linear", "name": "Linear", "host": false, "tracker": true,
                "hostedUrl": "https://linear.app", "selfHosted": false, "workspaces": true, "browserSignIn": false,
                "tokenNeeds": null, "tokenPrefixes": ["lin_api_"], "tokenHelpForKey": null, "keyChecks": [],
            },
        ],
        "places": [{
            "product": "github", "webUrl": "https://github.com", "project": "kestrel", "remote": null,
            "repositories": ["northwind/kestrel-api"],
        }],
    })
}

fn list_of(json: Value) -> ConnectionList {
    serde_json::from_value(json).unwrap_or_else(|error| panic!("a connection list: {error}"))
}

fn connection_list() -> ConnectionList {
    list_of(connection_list_json())
}

/// `{ ...connectionList, ...over }`.
fn list_with(over: Value) -> ConnectionList {
    list_of(spread(connection_list_json(), over))
}

fn project_rules(over: Value) -> ProjectRulesView {
    let base = json!({
        "projectId": "p1",
        "revision": 1,
        "permissions": "rules",
        "allowEverything": false,
        "alwaysAsk": ["default-branch", "force-push", "many-branches", "delete-branch", "deploy", "outside"],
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
    serde_json::from_value(spread(base, over)).unwrap_or_else(|error| panic!("rules: {error}"))
}

fn tracker(
    product: Product,
    at: &str,
    key: Option<&str>,
    url: Option<&str>,
    connections: &[&str],
) -> Tracker {
    Tracker {
        product,
        at: Some(at.to_owned()),
        key: key.map(str::to_owned),
        url: url.map(str::to_owned),
        connections: connections.iter().map(|id| (*id).to_owned()).collect(),
        bound: false,
    }
}

fn repository(id: &str, name: &str, host: Option<RepositoryHost>) -> RepositoryPart {
    RepositoryPart {
        id: id.to_owned(),
        name: name.to_owned(),
        host,
    }
}

/// An `open` that records the addresses it is given.
type Opened = Rc<RefCell<Vec<String>>>;

/// What `recording` gives: the addresses opened, and the `open` that records them.
struct Recording {
    opened: Opened,
    open: Rc<dyn Fn(&str)>,
}

fn recording() -> Recording {
    let opened = Opened::default();
    let log = Rc::clone(&opened);
    Recording {
        opened,
        open: Rc::new(move |url: &str| log.borrow_mut().push(url.to_owned())),
    }
}

fn nothing() -> Rc<dyn Fn(&str)> {
    Rc::new(|_: &str| {})
}

#[test]
fn says_what_it_is_made_of_each_repository_with_its_hosts_mark_then_the_trackers_its_tasks_name_each_opening_where_it_lives()
 {
    let Recording { opened, open } = recording();
    let repositories = [
        repository(
            "api",
            "kestrel-api",
            Some(on("github", "kestrel/api", Some("ready"))),
        ),
        repository(
            "web",
            "kestrel-web",
            Some(on("github", "kestrel/web", None)),
        ),
        repository("ops", "kestrel-ops", None),
    ];
    let trackers = [tracker(
        Product::Linear,
        "linear.app",
        Some("KES"),
        Some("https://linear.app/acme/team/KES"),
        &[],
    )];
    let host = github();
    let parts = parts_of(PartsInput {
        repositories: Some(&repositories),
        names: &[],
        host: Some(&host),
        trackers: &trackers,
        open,
    });
    let seen: Vec<_> = parts
        .iter()
        .map(|part| {
            (
                part.id.as_str(),
                part.name.as_str(),
                part.brand,
                part.open_label.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        seen,
        vec![
            (
                "api",
                "kestrel-api",
                Some(Brand::GitHub),
                Some("Open on GitHub")
            ),
            // Not connected there: it opens all the same, from its remote.
            (
                "web",
                "kestrel-web",
                Some(Brand::GitHub),
                Some("Open on GitHub")
            ),
            ("ops", "kestrel-ops", None, None),
            (
                "tracker:linear:linear.app:https://linear.app/acme/team/KES:KES",
                "KES issues",
                Some(Brand::Linear),
                Some("Open on Linear"),
            ),
        ]
    );
    for at in [1, 3] {
        if let Some(on_open) = &parts[at].on_open {
            on_open();
        }
    }
    assert_eq!(
        *opened.borrow(),
        vec![
            "https://github.com/kestrel/web".to_owned(),
            "https://linear.app/acme/team/KES".to_owned()
        ]
    );
    assert!(parts[2].on_open.is_none());
}

#[test]
fn shows_three_trackers_by_name_and_counts_the_rest() {
    let trackers: Vec<Tracker> = ["A", "B", "C", "D", "E"]
        .into_iter()
        .map(|key| tracker(Product::Linear, "linear.app", Some(key), None, &[]))
        .collect();
    let parts = parts_of(PartsInput {
        repositories: Some(&[]),
        names: &[],
        host: None,
        trackers: &trackers,
        open: nothing(),
    });
    assert_eq!(
        parts
            .iter()
            .map(|part| part.name.as_str())
            .collect::<Vec<_>>(),
        vec!["A issues", "B issues", "C issues", "+2 more"]
    );
    // Without an address to build on, they are words.
    assert!(!parts.iter().any(|part| part.on_open.is_some()));
}

#[test]
fn says_its_repositories_by_name_on_the_projects_host_until_they_are_read() {
    let names = ["api".to_owned(), "web".to_owned()];
    let host = github();
    let parts = parts_of(PartsInput {
        repositories: None,
        names: &names,
        host: Some(&host),
        trackers: &[],
        open: nothing(),
    });
    let seen: Vec<_> = parts
        .iter()
        .map(|part| {
            (
                part.id.as_str(),
                part.name.as_str(),
                part.brand,
                part.open_label.is_some(),
            )
        })
        .collect();
    assert_eq!(
        seen,
        vec![
            ("api", "api", Some(Brand::GitHub), false),
            ("web", "web", Some(Brand::GitHub), false)
        ]
    );
    let parts = parts_of(PartsInput {
        repositories: None,
        names: &names[..1],
        host: None,
        trackers: &[],
        open: nothing(),
    });
    let seen: Vec<_> = parts
        .iter()
        .map(|part| (part.id.as_str(), part.name.as_str(), part.brand))
        .collect();
    assert_eq!(seen, vec![("api", "api", None)]);
}

#[test]
fn names_each_tracker_key_its_tasks_issues_share_the_most_used_first_and_none_for_a_hosts_own_issues()
 {
    let issue = |key: &str, product: &str| json!({ "product": product, "key": key, "title": key, "url": format!("https://x/acme/issue/{key}") });
    let list = connection_list();
    assert_eq!(
        trackers_of::<BoardTask>(&[], Some(&list)),
        Vec::<Tracker>::new()
    );
    assert_eq!(
        trackers_of(
            &[
                task(json!({ "issue": issue("#12", "github") })),
                task(json!({ "issue": issue("KES-1", "github") })),
            ],
            Some(&list)
        ),
        Vec::<Tracker>::new()
    );
    assert_eq!(
        trackers_of(
            &[
                task(json!({ "issue": issue("OPS-1", "linear") })),
                task(json!({ "issue": issue("KES-231", "linear") })),
                task(json!({ "issue": issue("KES-240", "linear") })),
                task(json!({})),
            ],
            Some(&list)
        ),
        vec![
            tracker(
                Product::Linear,
                "x",
                Some("KES"),
                Some("https://x/acme/team/KES"),
                &[]
            ),
            tracker(
                Product::Linear,
                "x",
                Some("OPS"),
                Some("https://x/acme/team/OPS"),
                &[]
            ),
        ]
    );
    assert_eq!(
        trackers_of(&[task(json!({ "issue": issue("KES-1", "linear") }))], None),
        Vec::<Tracker>::new()
    );
}

#[test]
fn keeps_the_connections_a_trackers_issues_are_read_through_the_most_used_first() {
    let through = |key: &str, connection_id: &str| {
        json!({
            "product": "linear", "key": key, "title": key,
            "url": format!("https://linear.app/acme/issue/{key}"), "connectionId": connection_id,
        })
    };
    let list = connection_list();
    let trackers = trackers_of(
        &[
            task(json!({ "issue": through("KES-1", "conn_a") })),
            task(json!({ "issue": through("KES-2", "conn_b") })),
            task(json!({ "issue": through("KES-3", "conn_b") })),
        ],
        Some(&list),
    );
    assert_eq!(
        trackers
            .iter()
            .map(|tracker| tracker.connections.clone())
            .collect::<Vec<_>>(),
        vec![vec!["conn_b".to_owned(), "conn_a".to_owned()]]
    );
}

fn conn(id: &str, key: &str) -> Value {
    spread(
        github_connection(),
        json!({
            "id": id, "product": "linear", "webUrl": "https://linear.app",
            "workspace": { "key": key, "name": key },
        }),
    )
}

fn binding(connection_id: &str, container: Option<(&str, &str)>) -> ProjectTracker {
    ProjectTracker {
        connection_id: connection_id.to_owned(),
        container: container.map(|(id, name)| ProjectTrackerContainer {
            id: id.to_owned(),
            name: name.to_owned(),
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Each tracker's key and whether it is the bound one.
fn keyed(trackers: &[Tracker]) -> Vec<(Option<&str>, bool)> {
    trackers
        .iter()
        .map(|tracker| (tracker.key.as_deref(), tracker.bound))
        .collect()
}

#[test]
fn puts_the_tracker_a_project_is_bound_to_first_once_and_keeps_what_its_issues_name() {
    let learned = tracker(
        Product::Linear,
        "linear.app",
        Some("KES"),
        None,
        &["conn_a"],
    );
    let list = list_with(json!({ "connections": [conn("conn_a", "a"), conn("conn_b", "b")] }));
    // Nothing bound: as learned. Nothing at all: nothing.
    assert_eq!(
        trackers_with_binding(std::slice::from_ref(&learned), None, Some(&list), None),
        vec![learned.clone()]
    );
    assert_eq!(
        trackers_with_binding(&[], None, Some(&list), None),
        Vec::<Tracker>::new()
    );
    // Bound, nothing learned: its own, on its workspace.
    assert_eq!(
        trackers_with_binding(&[], Some(&binding("conn_b", None)), Some(&list), None),
        vec![Tracker {
            bound: true,
            ..tracker(
                Product::Linear,
                "linear.app",
                None,
                Some("https://linear.app/b"),
                &["conn_b"]
            )
        }]
    );
    // Bound to a workspace alone: it stands apart, and no learned team is taken for its drafts' destination, whichever
    // or however many there are.
    let fnt = Tracker {
        key: Some("FNT".to_owned()),
        url: Some("https://linear.app/a/team/FNT".to_owned()),
        ..learned.clone()
    };
    assert_eq!(
        keyed(&trackers_with_binding(
            &[learned.clone(), fnt.clone()],
            Some(&binding("conn_a", None)),
            Some(&list),
            Some("KES")
        )),
        vec![(None, true), (Some("KES"), false), (Some("FNT"), false)]
    );
    // Bound to another: the bound first, the learned after, unbound.
    assert_eq!(
        keyed(&trackers_with_binding(
            std::slice::from_ref(&learned),
            Some(&binding("conn_b", None)),
            Some(&list),
            None
        )),
        vec![(None, true), (Some("KES"), false)]
    );
    // Bound to a team: only that team's issues on its connection are it; another team's are not, and the bound is still
    // first.
    let team = Some(("t", "Blushh Core"));
    assert_eq!(
        keyed(&trackers_with_binding(
            std::slice::from_ref(&learned),
            Some(&binding("conn_a", team)),
            Some(&list),
            Some("FNT")
        )),
        vec![(None, true), (Some("KES"), false)]
    );
    // Its team's key unread (signed out, failed, pending): no learned team is taken for it, so another team's issues
    // never become the bound row.
    assert_eq!(
        keyed(&trackers_with_binding(
            std::slice::from_ref(&learned),
            Some(&binding("conn_a", team)),
            Some(&list),
            None
        )),
        vec![(None, true), (Some("KES"), false)]
    );
    // Cards with no team key can't be told to be on the bound board: their own tracker, drafts elsewhere.
    let card = tracker(
        Product::Trello,
        "trello.com",
        None,
        Some("https://trello.com"),
        &["conn_t"],
    );
    let mut connections = vec![conn("conn_a", "a"), conn("conn_b", "b")];
    connections.push(spread(
        conn("conn_t", "t"),
        json!({ "product": "trello", "webUrl": "https://trello.com", "workspace": null }),
    ));
    let trello = list_with(json!({ "connections": connections }));
    let list_container = Some(("list", "Doing"));
    assert_eq!(
        trackers_with_binding(
            std::slice::from_ref(&card),
            Some(&binding("conn_t", list_container)),
            Some(&trello),
            None
        )
        .iter()
        .map(|tracker| (tracker.connections.clone(), tracker.bound))
        .collect::<Vec<_>>(),
        vec![
            (vec!["conn_t".to_owned()], true),
            (vec!["conn_t".to_owned()], false)
        ]
    );
    // Real Trello has no workspace: the two share product, host, link and no key, yet are told apart, so rows never
    // share a React key.
    let rows = trackers_with_binding(
        std::slice::from_ref(&card),
        Some(&binding("conn_t", list_container)),
        Some(&trello),
        None,
    );
    assert_eq!(
        rows.iter()
            .map(tracker_id_of)
            .collect::<std::collections::HashSet<_>>()
            .len(),
        2
    );
    // The header names them once.
    let parts = parts_of(PartsInput {
        repositories: Some(&[]),
        names: &[],
        host: None,
        trackers: &rows,
        open: nothing(),
    });
    assert_eq!(
        parts
            .iter()
            .filter(|part| part.id.starts_with("tracker:"))
            .count(),
        1
    );
    // Two workspaces with the same team key are two trackers, and the bound link is its own.
    let issue = |connection_id: &str, workspace: &str| {
        task(json!({ "issue": {
            "product": "linear", "key": "FNT-1", "title": "t",
            "url": format!("https://linear.app/{workspace}/issue/FNT-1/a"), "connectionId": connection_id,
        } }))
    };
    // The renderer's fixture is a connection spread with a tracker's fields; here it is a Linear option that tracks and
    // has workspaces, as the contract's `ProductOption` has it.
    let workspaced = list_with(json!({
        "connections": [conn("conn_a", "a"), conn("conn_b", "b")],
        "products": [{
            "product": "linear", "service": "linear", "name": "Linear", "host": false, "tracker": true,
            "hostedUrl": "https://linear.app", "selfHosted": false, "workspaces": true, "browserSignIn": false,
            "tokenNeeds": null, "tokenPrefixes": ["lin_api_"], "tokenHelpForKey": null, "keyChecks": [],
        }],
    }));
    let both = trackers_of(
        &[issue("conn_a", "a"), issue("conn_b", "b")],
        Some(&workspaced),
    );
    assert_eq!(both.len(), 2);
    // With no connection to say, the link does: two workspaces stay two, and one workspace with and without a connection
    // stays one.
    let link_only = |workspace: &str| {
        task(json!({ "issue": {
            "product": "linear", "key": "FNT-1", "title": "t",
            "url": format!("https://linear.app/{workspace}/issue/FNT-1/a"),
        } }))
    };
    assert_eq!(
        trackers_of(&[link_only("a"), link_only("b")], Some(&workspaced)).len(),
        2
    );
    let mixed = trackers_of(&[issue("conn_a", "a"), link_only("a")], Some(&workspaced));
    assert_eq!(mixed.len(), 1);
    assert_eq!(mixed[0].connections, vec!["conn_a".to_owned()]);
    // Bound row's standing is the bound connection's alone, whatever else its issues were read through.
    let second = spread(conn("conn_a2", "a"), json!({ "state": "reauth_required" }));
    let shared = Tracker {
        connections: vec!["conn_a2".to_owned(), "conn_a".to_owned()],
        ..learned.clone()
    };
    let with_second = list_with(json!({
        "connections": [conn("conn_a", "a"), conn("conn_b", "b"), second],
    }));
    assert_eq!(
        trackers_with_binding(
            &[shared],
            Some(&binding("conn_a", team)),
            Some(&with_second),
            Some("KES")
        )[0]
        .connections,
        vec!["conn_a".to_owned()]
    );
    assert_eq!(
        trackers_with_binding(
            std::slice::from_ref(&learned),
            Some(&binding("conn_a", team)),
            Some(&list),
            Some("KES")
        ),
        vec![Tracker {
            bound: true,
            ..learned.clone()
        }]
    );
    // Its issues name no connection: the bound keeps its own, and only a link on its workspace is it.
    let bare = Tracker {
        key: Some("FNT".to_owned()),
        url: Some("https://linear.app/b/team/FNT".to_owned()),
        connections: vec![],
        ..learned.clone()
    };
    assert_eq!(
        trackers_with_binding(
            std::slice::from_ref(&bare),
            Some(&binding("conn_b", team)),
            Some(&list),
            Some("FNT")
        ),
        vec![Tracker {
            connections: vec!["conn_b".to_owned()],
            bound: true,
            ..bare.clone()
        }]
    );
    let elsewhere = Tracker {
        url: Some("https://linear.app/a/team/FNT".to_owned()),
        ..bare.clone()
    };
    assert_eq!(
        trackers_with_binding(
            std::slice::from_ref(&elsewhere),
            Some(&binding("conn_b", team)),
            Some(&list),
            Some("FNT")
        )
        .iter()
        .map(|tracker| (tracker.url.clone(), tracker.bound))
        .collect::<Vec<_>>(),
        vec![
            (Some("https://linear.app/b".to_owned()), true),
            (Some("https://linear.app/a/team/FNT".to_owned()), false)
        ]
    );
    // Disconnected since: still there, for Althar can't reach it.
    let disconnected = ProjectTracker {
        gone: Some(Some(ProjectTrackerGone {
            product: "linear".to_owned(),
            web_url: "https://linear.app".to_owned(),
            workspace: Some("FNT".to_owned()),
            ..Default::default()
        })),
        ..binding("gone", None)
    };
    assert_eq!(
        trackers_with_binding(&[], Some(&disconnected), Some(&list), None),
        vec![Tracker {
            bound: true,
            ..tracker(
                Product::Linear,
                "linear.app",
                None,
                Some("https://linear.app"),
                &["gone"]
            )
        }]
    );
}

#[test]
fn names_a_tracker_whose_issues_share_no_key_once_by_its_name_trellos_cards() {
    let mut linear = connection_list_json()["products"][1].clone();
    linear["product"] = json!("trello");
    linear["service"] = json!("trello");
    linear["name"] = json!("Trello");
    let mut products = connection_list_json()["products"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    products.push(linear);
    let list = list_with(json!({ "products": products }));
    let card = |key: &str| {
        task(json!({ "issue": {
            "product": "trello", "key": key, "title": key, "url": format!("https://trello.com/c/{key}/1-refunds"),
        } }))
    };
    let trackers = trackers_of(&[card("aBcD1234"), card("xYz98765")], Some(&list));
    assert_eq!(
        trackers,
        vec![tracker(
            Product::Trello,
            "trello.com",
            None,
            Some("https://trello.com"),
            &[]
        )]
    );
    let parts = parts_of(PartsInput {
        repositories: Some(&[]),
        names: &[],
        host: None,
        trackers: &trackers,
        open: nothing(),
    });
    assert_eq!(
        parts
            .iter()
            .map(|part| part.name.as_str())
            .collect::<Vec<_>>(),
        vec!["Trello cards"]
    );
}

#[test]
fn works_out_a_keys_space_from_the_link_of_one_of_its_issues() {
    assert_eq!(
        tracker_url_of(
            Product::Linear,
            Some("KES"),
            "https://linear.app/acme/issue/KES-231/refund-keys"
        )
        .as_deref(),
        Some("https://linear.app/acme/team/KES")
    );
    assert_eq!(
        tracker_url_of(
            Product::JiraCloud,
            Some("PAY"),
            "https://acme.atlassian.net/browse/PAY-9"
        )
        .as_deref(),
        Some("https://acme.atlassian.net/browse/PAY")
    );
    assert_eq!(
        tracker_url_of(Product::Linear, Some("KES"), "not an address"),
        None
    );
    assert_eq!(
        tracker_url_of(Product::Linear, Some("KES"), "javascript:alert(1)"),
        None
    );
}

#[test]
fn marks_each_host_its_repositories_are_on_once_faint_while_althar_isnt_connected_there() {
    let repositories = vec![
        Some(on("github", "a/api", None)),
        Some(on("github", "a/web", None)),
        None,
    ];
    let hosts = |all: &[Option<RepositoryHost>]| host_marks_of(all.iter().map(Option::as_ref));
    let mark = |brand: Brand, name: &str, faint: bool| MarkGlance {
        id: brand,
        name: name.to_owned(),
        brand,
        faint,
    };
    assert_eq!(
        hosts(&repositories),
        vec![mark(Brand::GitHub, "GitHub", true)]
    );
    // Connected on one of them, the mark is whole; a sign-in that stopped working doesn't count.
    let mut connected = repositories.clone();
    connected.push(Some(on("github", "a/ops", Some("ready"))));
    assert_eq!(
        hosts(&connected),
        vec![mark(Brand::GitHub, "GitHub", false)]
    );
    assert_eq!(
        hosts(&[Some(on("gitlab", "a/b", Some("reauth_required")))]),
        vec![mark(Brand::GitLab, "GitLab", true)]
    );
    // A host Althar doesn't know has no mark.
    let mut unknown = on("github", "a/b", None);
    unknown.product = None;
    unknown.name = "git.example.com".to_owned();
    assert_eq!(hosts(&[Some(unknown)]), Vec::<MarkGlance>::new());
}

#[test]
fn says_who_althar_is_connected_as_on_that_very_server() {
    let connection = spread(
        github_connection(),
        json!({
            "id": "c3", "product": "gitlab", "name": "GitLab", "webUrl": "https://gitlab.com",
            "account": { "login": "me", "name": null },
        }),
    );
    let mut products = connection_list_json()["products"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    products.push(gitlab_option());
    let list = list_with(json!({ "products": products, "connections": [connection.clone()] }));
    assert_eq!(
        connected_as(Some(&list), Product::Gitlab, Some("gitlab.com")).as_deref(),
        Some("me")
    );
    // GitLab.com is connected; the company's own GitLab isn't.
    assert_eq!(
        connected_as(Some(&list), Product::Gitlab, Some("git.acme.dev")),
        None
    );
    // A signed-out connection doesn't count.
    let signed_out = list_with(json!({
        "products": list.products.iter().filter_map(|option| serde_json::to_value(option).ok()).collect::<Vec<_>>(),
        "connections": [spread(connection, json!({ "state": "reauth_required" }))],
    }));
    assert_eq!(connected_as(Some(&signed_out), Product::Gitlab, None), None);
}

#[test]
fn says_its_rules_in_a_line_who_answers_and_what_always_asks_you() {
    let line = rules_line_of(&project_rules(json!({
        "permissions": "coordinator", "alwaysAsk": ["deploy", "default-branch"],
    })));
    assert_eq!(line.policy, "The coordinator decides");
    assert_eq!(
        line.asks,
        "Always asks you: Pushing to the default branch, deploying and publishing."
    );
    let line = rules_line_of(&project_rules(json!({
        "alwaysAsk": [],
        "commands": [
            { "pattern": "npm publish", "decision": "ask" },
            { "pattern": "rm", "decision": "never" },
        ],
    })));
    assert_eq!(line.policy, "Allow, except what you keep");
    assert_eq!(line.asks, "Always asks you: “npm publish”.");
    assert_eq!(
        rules_line_of(&project_rules(
            json!({ "permissions": "ask", "alwaysAsk": [] })
        ))
        .asks,
        "Nothing always asks you."
    );
    // More than two: a count, not a list that runs on.
    assert_eq!(
        rules_line_of(&project_rules(json!({
            "alwaysAsk": ["deploy", "default-branch"],
            "commands": [{ "pattern": "npm publish", "decision": "ask" }],
        })))
        .asks,
        "3 things always ask you."
    );
    // With everything allowed, what always asks is kept but asks nothing.
    let line = rules_line_of(&project_rules(json!({
        "allowEverything": true,
        "alwaysAsk": ["deploy"],
        "commands": [{ "pattern": "npm publish", "decision": "ask" }],
    })));
    assert_eq!(line.policy, "Allow everything");
    assert_eq!(line.asks, "Nothing waits for you.");
}
