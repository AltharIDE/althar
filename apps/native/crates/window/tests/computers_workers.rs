//! The workspace's workers as the window lists them (`addWorker.test.ts`, `workerFetches.test.ts`), and one that can't
//! reach its workspace, in words (`workerReach.test.ts`).
#![cfg(feature = "views")]

use althar_client::elsewhere::model::{WorkerReach, WorkerReachFound};
use althar_contract::{AgentStatus, WorkerReadinessAgent, WorkspaceWorker, WorkspaceWorkerBehind};
use althar_kit_setup::computers::overview::ComputerWorker;
use althar_kit_setup::computers::{WorkerReachTone, WorkerReachView};
use althar_window::shared::computers::computer_workers::{
    computer_worker_of, mib_of, with_check, worker_kind_of,
};
use althar_window::shared::computers::worker_check::Checked;
use althar_window::shared::computers::worker_reach::{
    AwayFacts, Between, TAILSCALE, away_facts_of, away_line_of, away_view_of, code_waited_of,
    joined_view_of, reach_view_of, tried_of, unconnected_view_of, via_of,
};
use althar_window::shared::computers::worker_updates::name_of;
use althar_window::shared::computers::workers::{
    LoadWorker, WorkerState, failed_starts_of, load_worker_of, worker_state_of,
};
use jiff::Timestamp;
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

fn merged(mut base: Value, more: Value) -> Value {
    for (key, value) in more.as_object().unwrap() {
        base[key] = value.clone();
    }
    base
}

fn capacity(more: Value) -> Value {
    merged(
        json!({ "platform": "linux", "architecture": "arm64", "cpuCores": 1, "freeMemoryMib": 2048, "freeDiskMib": 640 }),
        more,
    )
}

fn worker(more: Value) -> WorkspaceWorker {
    let base = json!({
        "workerId": format!("wrk_{}", "1".repeat(32)), "connected": true, "busy": false, "providers": ["codex"],
        "projects": [], "task": null,
    });
    serde_json::from_value(merged(base, more)).unwrap()
}

fn task(id: &str) -> Value {
    json!({ "taskId": id, "threadId": "thr_1", "title": "Fix it", "project": "Kestrel" })
}

fn at_once() -> Value {
    json!({ "count": 3, "own": null, "machine": { "count": 3, "cores": 8, "memory": 16 } })
}

fn itself(id: &str) -> String {
    id.to_owned()
}

fn agent_name(id: &str) -> String {
    match id {
        "claude-code" => "Claude Code",
        _ => "Codex",
    }
    .to_owned()
}

fn state(more: Value) -> WorkerState {
    worker_state_of(&worker(more))
}

fn load_at(more: Value, now: Timestamp) -> LoadWorker {
    load_worker_of(&worker(more), agent_name, now)
}

fn load(more: Value) -> LoadWorker {
    load_at(more, Timestamp::now())
}

fn computer(more: Value) -> ComputerWorker {
    computer_worker_of(&worker(more), &itself, true, &[])
}

/* ---- a worker, as the window lists it ---- */

#[test]
fn says_where_each_stands_and_what_it_has_free() {
    assert_eq!(state(json!({ "connected": false })), WorkerState::Offline);
    assert_eq!(state(json!({ "busy": true })), WorkerState::Working);
    for full in ["freeDiskMib", "freeMemoryMib"] {
        let full = capacity(json!({ full: 0 }));
        assert_eq!(state(json!({ "capacity": full })), WorkerState::Full);
    }
    let free = json!({ "capacity": capacity(json!({})) });
    assert_eq!(state(free.clone()), WorkerState::Free);
    assert_eq!(
        (mib_of(2048), mib_of(640)),
        ("2 GB".into(), "640 MB".into())
    );
    let kind = |more| {
        let worker = worker(json!({ "capacity": capacity(more) }));
        worker_kind_of(worker.capacity.as_ref().unwrap())
    };
    assert_eq!(kind(json!({})), "Linux · arm64 · 1 core");
    assert_eq!(kind(json!({ "cpuCores": 8 })), "Linux · arm64 · 8 cores");
}

#[test]
fn lists_it_for_the_load_peek_on_one_line() {
    // Never as one task: an older release takes one, and a stopped task isn't at work there.
    let plain = load(json!({}));
    assert_eq!((plain.state, plain.agents), (WorkerState::Free, None));
    assert_eq!(plain.name, name_of(&worker(json!({}))));
    let legacy = |more| {
        merged(
            json!({ "busy": true, "tasks": [task("tsk_1")], "task": task("tsk_1") }),
            more,
        )
    };
    assert_eq!(
        load(legacy(json!({ "activity": "idle" }))).state,
        WorkerState::Free
    );
    assert_eq!(
        load(legacy(json!({ "activity": "working" }))).state,
        WorkerState::Working
    );
    assert_eq!(load(legacy(json!({}))).state, WorkerState::Working);
    let two = json!({
        "capacity": capacity(json!({})), "atOnce": at_once(), "tasks": [task("t1"), task("t2")], "task": task("t1"),
    });
    let shown = load(two.clone());
    let agents = shown.agents.unwrap();
    assert_eq!(
        (shown.state, agents.0, agents.1),
        (WorkerState::Working, 2, 3)
    );
    assert_eq!((shown.cpu, shown.memory), (None, None));
    // Its use, where it reports it: memory from what it has free of all it has.
    let used = capacity(json!({ "totalMemoryMib": 8192, "cpuPercent": 46 }));
    let shown = load(merged(two, json!({ "capacity": used })));
    assert_eq!((shown.cpu, shown.memory), (Some(0.46), Some(0.75)));
    let updating = json!({ "activity": "updating", "busy": true, "atOnce": at_once() });
    let shown = load(updating.clone());
    assert_eq!((shown.state, shown.agents), (WorkerState::Updating, None));
    assert_eq!(
        load(merged(updating, json!({ "connected": false }))).state,
        WorkerState::Offline
    );
    // An update asked for or waiting on its tasks: it says so, idle or at work, and keeps its count.
    let pending = |more| {
        merged(
            json!({ "atOnce": at_once(), "update": { "state": "waiting" } }),
            more,
        )
    };
    let idle = load(pending(json!({ "activity": "idle", "busy": true })));
    assert_eq!(
        (idle.state, idle.update_next, idle.agents.unwrap().0),
        (WorkerState::Free, true, 0)
    );
    let asked = json!({ "activity": "idle", "update": { "state": "asked" } });
    assert!(load(pending(asked)).update_next);
    assert!(!load(json!({ "activity": "idle", "atOnce": at_once() })).update_next);
    assert!(!load(pending(json!({ "connected": false }))).update_next);
    let full = load(pending(
        json!({ "capacity": capacity(json!({ "freeDiskMib": 0 })) }),
    ));
    assert_eq!((full.state, full.update_next), (WorkerState::Full, true));
    assert!(!load(pending(json!({ "update": { "state": "started" } }))).update_next);
    // Offline: since when it left, where the workspace says.
    let now = "2026-12-01T12:00:00Z".parse().unwrap();
    let left = json!({
        "connected": false, "seen": { "connectedAt": "2026-12-01T09:00:00Z", "leftAt": "2026-12-01T11:48:00Z" },
    });
    assert_eq!(load_at(left, now).away.as_deref(), Some("12m ago"));
    assert_eq!(load_at(json!({ "connected": false }), now).away, None);
}

/// One the workspace set up, Claude Code signed in there, its check as `agents` says.
fn added(agents: Value, more: Value) -> Value {
    merged(
        json!({
            "capacity": capacity(json!({})), "anyProject": true, "providers": ["claude-code", "codex"],
            "signedIn": ["claude-code"],
            "readiness": { "sandbox": { "starts": true }, "tools": [], "models": [], "agents": agents },
        }),
        more,
    )
}

#[test]
fn is_not_ready_where_none_of_the_agents_signed_in_there_could_start_and_free_where_any_did() {
    let problem = "Invalid API key · Please run /login";
    let claude = json!([{ "providerId": "claude-code", "starts": false, "problem": problem }]);
    let failing = |more| added(claude.clone(), more);
    assert_eq!(state(failing(json!({}))), WorkerState::Unready);
    assert_eq!(
        failed_starts_of(&worker(failing(json!({})))).map(|failed| {
            let said =
                |agent: &WorkerReadinessAgent| (agent.provider_id.clone(), agent.problem.clone());
            failed.into_iter().map(said).collect()
        }),
        Some(vec![("claude-code".into(), Some(problem.into()))])
    );
    let why = Some("Claude Code couldn’t start");
    assert_eq!(load(failing(json!({}))).why.as_deref(), why);
    // Idle, though a stopped task's folder is kept there: still not ready, and why.
    let kept = failing(json!({ "activity": "idle", "busy": true, "tasks": [task("t")] }));
    let kept = load(kept);
    assert_eq!(
        (kept.state, kept.why.as_deref()),
        (WorkerState::Unready, why)
    );
    // Each named, where several are signed in and none started; one that starts is enough.
    let both = |codex: bool| {
        added(
            json!([{ "providerId": "claude-code", "starts": false }, { "providerId": "codex", "starts": codex }]),
            json!({ "signedIn": ["claude-code", "codex"] }),
        )
    };
    assert_eq!(
        load(both(false)).why.as_deref(),
        Some("Claude Code and Codex couldn’t start")
    );
    let one = load(both(true));
    assert_eq!((one.state, one.why), (WorkerState::Free, None));
    // Its check hasn't said of one signed in yet, none is signed in, or at work or offline: as those say.
    let unsaid = json!({ "signedIn": ["claude-code", "codex"] });
    assert_eq!(state(failing(unsaid)), WorkerState::Free);
    assert_eq!(state(failing(json!({ "signedIn": [] }))), WorkerState::Free);
    assert_eq!(
        state(failing(json!({ "busy": true }))),
        WorkerState::Working
    );
    assert_eq!(
        state(failing(json!({ "connected": false }))),
        WorkerState::Offline
    );
    // One its workspace didn't set up says nothing of sign-ins: each agent its check started counts.
    let mut enrolled = failing(json!({}));
    enrolled.as_object_mut().unwrap().remove("signedIn");
    assert_eq!(state(enrolled), WorkerState::Unready);
}

fn blocked(sandbox: Value) -> Value {
    json!({ "readiness": { "sandbox": sandbox, "tools": [], "models": [] } })
}

#[test]
fn says_why_its_agents_sandbox_cant_start_with_the_one_command_that_lets_it() {
    let fails = |problem: &str, fix: Option<&str>| {
        let mut sandbox = json!({ "starts": false, "problem": problem });
        if let Some(fix) = fix {
            sandbox["fix"] = json!(fix);
        }
        computer(blocked(sandbox)).unready.unwrap()
    };
    assert!(computer(json!({})).unready.is_none());
    assert!(
        computer(blocked(json!({ "starts": true })))
            .unready
            .is_none()
    );
    let named = fails("NoUserNamespaces", Some("sudo sh -c x"));
    assert_eq!(named.title, "Its agents’ sandbox can’t start.");
    assert_eq!(named.command.as_deref(), Some("sudo sh -c x"));
    let body = |problem: &str| fails(problem, None).body.unwrap();
    assert!(body("NoUserNamespaces").contains("keeps user namespaces off"));
    assert!(body("NoBubblewrap").contains("add it again"));
    assert!(body("NoSocat").contains("add it again"));
    assert_eq!(
        body("Failed"),
        "Its check found bubblewrap couldn’t make a sandbox there."
    );
    let off = json!({ "starts": false, "problem": "NoUserNamespaces" });
    let shown = load(blocked(off));
    assert_eq!(
        shown.why.as_deref(),
        Some("Its agents’ sandbox can’t start")
    );
}

#[test]
fn lists_it_for_computers_with_who_is_signed_in_and_whether_its_agents_sign_in_from_here() {
    let plain = computer(json!({}));
    assert_eq!(
        (plain.managed, plain.reachable, plain.stranded),
        (Some(false), Some(false), Some(false))
    );
    assert_eq!((plain.kind, plain.memory_free), (None, None));
    assert_eq!(plain.agents[0].signed_in, None);
    let added = computer(json!({
        "name": "box", "ssh": "build@box", "anyProject": true, "signedIn": ["codex"], "capacity": capacity(json!({})),
        "connected": false, "busy": true, "task": task("tsk_1"),
    }));
    assert_eq!(added.name, "box");
    assert_eq!(added.disk_free.as_deref(), Some("640 MB"));
    assert_eq!(added.tasks[0].id, "thr_1");
    assert_eq!(
        (added.managed, added.reachable, added.stranded),
        (Some(true), Some(true), Some(true))
    );
    assert_eq!(added.agents[0].signed_in, Some(true));
}

#[test]
fn names_workspace_agents_the_worker_cannot_run_and_the_provider_sign_ins_it_needs() {
    let agent = |id: &str, accounts: Value| -> AgentStatus {
        serde_json::from_value(json!({
            "id": id, "name": id, "accounts": accounts, "addsAccounts": true, "download": null, "guide": null,
            "installed": true, "kept": false, "login": "", "problem": null, "signIn": "signed_in", "version": null,
            "ways": [],
        }))
        .unwrap()
    };
    let account = json!([{
        "id": "a", "name": "Default", "home": null, "signIn": "signed_in", "paidBy": "plan", "outUntil": null,
        "adoptedFrom": null, "providers": [{ "id": "opencode-go", "name": "OpenCode Go", "refusedAt": null }],
    }]);
    let agents = [
        agent("copilot-direct", json!([])),
        agent("opencode", account),
    ];
    let read = worker(json!({ "anyProject": true, "providers": ["opencode"], "signedIn": [] }));
    let shown = computer_worker_of(&read, &itself, false, &agents).agents;
    assert_eq!(shown[0].signed_in, Some(false));
    assert_eq!(shown[0].provider_names, Some(vec!["OpenCode Go".into()]));
    assert_eq!(
        (shown[1].id.as_deref(), shown[1].unsupported),
        (Some("copilot-direct"), Some(true))
    );
}

#[test]
fn is_not_ready_where_it_cant_fetch_a_projects_repository_with_the_commands_that_sign_it_in() {
    let meridian = |fetches: bool| {
        json!({ "access": [
            { "projectId": "proj_m", "repository": "meridian/web", "fetches": true },
            { "projectId": "proj_m", "repository": "meridian/api", "host": "GitHub", "fetches": fetches,
              "problem": "fatal", "signIn": ["gh auth login", "gh auth setup-git"] },
        ] })
    };
    assert_eq!(state(meridian(false)), WorkerState::Unready);
    let cant = computer(meridian(false)).cant_fetch.unwrap();
    assert_eq!(cant.len(), 1);
    assert_eq!(cant[0].repository, "meridian/api");
    assert_eq!(cant[0].sign_in.as_ref().unwrap().len(), 2);
    assert_eq!(
        load(meridian(false)).why.as_deref(),
        Some("Can’t fetch meridian/api")
    );
    assert_eq!(state(meridian(true)), WorkerState::Free);
    assert!(computer(meridian(true)).cant_fetch.is_none());
}

#[test]
fn says_what_check_again_came_to_on_what_it_was_pressed_for() {
    let sandbox = computer(blocked(
        json!({ "starts": false, "problem": "NoUserNamespaces" }),
    ));
    let checking = with_check(sandbox.clone(), Some(&Checked::Checking));
    let unready = checking.unready.unwrap();
    assert_eq!((unready.checking, unready.note), (Some(true), None));
    let failed = with_check(sandbox, Some(&Checked::Failed));
    assert!(
        (failed.unready.unwrap().note)
            .unwrap()
            .starts_with("Couldn’t check Linux worker 111111 over SSH.")
    );
    let claude = json!([{ "providerId": "claude-code", "starts": false }]);
    let agent = with_check(computer(added(claude, json!({}))), Some(&Checked::Unsaid));
    assert!(agent.agents[0].note.is_some());
    // One not signed in there has nothing to check.
    assert!(agent.agents[1].note.is_none());
}

/* ---- one that can't reach its workspace ---- */

const NAMED: Between = Between {
    name: "hermes-box",
    workspace: "This Mac",
    addresses: None,
};

fn addresses(given: &[&str]) -> Vec<String> {
    given.iter().map(|one| (*one).to_owned()).collect()
}

fn its() -> Vec<String> {
    addresses(&["192.168.1.24:6770", "100.88.12.7:6770", "studio.local:6770"])
}

fn found(tried: &[(&str, &str)], own: &[&str], tailscale: bool) -> WorkerReach {
    let tried: Vec<Value> = (tried.iter())
        .map(|(address, result)| json!({ "address": address, "result": result }))
        .collect();
    let own = json!({ "addresses": own, "tailscale": tailscale });
    serde_json::from_value(json!({ "tried": tried, "own": own })).unwrap()
}

const TRIED: [(&str, &str); 3] = [
    ("192.168.1.24:6770", "no-answer"),
    ("100.88.12.7:6770", "no-route"),
    ("studio.local:6770", "no-name"),
];

fn view(reach: &WorkerReach, now: &[String]) -> WorkerReachView {
    let on = Between {
        addresses: Some(now),
        ..NAMED
    };
    reach_view_of(reach, on, false)
}

fn titles(view: &WorkerReachView) -> Vec<&str> {
    view.ways.iter().map(|way| way.title.as_str()).collect()
}

/// A time of 27 November 2026 here.
fn at(hour: i8, minute: i8) -> Timestamp {
    let at = date(2026, 11, 27).at(hour, minute, 0, 0);
    TimeZone::system().to_timestamp(at).unwrap()
}

#[test]
fn names_an_address_by_what_it_is_and_says_a_tailscale_one_is_out_of_reach_from_a_worker_not_on_it()
{
    let hosts = [
        ("192.168.1.24", "Local network"),
        ("10.2.0.1", "Local network"),
        ("172.20.10.3", "Local network"),
        ("100.88.12.7", "Tailscale"),
        ("studio.local", "Its name"),
        ("studio", "Its name"),
        ("mac.tail1.ts.net", "Tailscale"),
        ("fd7a::1", "IPv6"),
        ("8.8.8.8", "Internet"),
    ];
    for (host, via) in hosts {
        assert_eq!(via_of(host), via, "{host}");
    }
    let said = |reach| -> Vec<String> {
        tried_of(&reach, "hermes-box")
            .into_iter()
            .map(|one| one.said)
            .collect()
    };
    assert_eq!(
        said(found(&TRIED, &["10.0.4.17"], false)),
        [
            "No answer",
            "hermes-box isn’t on Tailscale",
            "Name not found"
        ]
    );
    assert_eq!(
        said(found(&TRIED, &["100.70.1.2"], true))[1],
        "No way there"
    );
}

#[test]
fn on_another_network_without_tailscale_says_tailscale_on_it_first_then_the_workspaces_network() {
    let reach = found(&TRIED, &["10.0.4.17"], false);
    let shown = view(&reach, &its());
    assert_eq!(shown.title, "hermes-box can’t reach This Mac");
    assert_eq!(
        shown.line.as_deref(),
        Some("It’s on another network, 10.0.4.x, without Tailscale.")
    );
    assert_eq!(shown.ways[0].title, "Install Tailscale on hermes-box");
    assert_eq!(shown.ways[0].command.as_deref(), Some(TAILSCALE));
    assert_eq!(shown.ways[1].title, "Or put it on This Mac’s network");
    assert_eq!(
        shown.ways[1].body.as_deref(),
        Some("192.168.1.x, where This Mac is at 192.168.1.24.")
    );
    assert_eq!(shown.tried.len(), 3);
    assert_eq!(
        reach_view_of(&reach, NAMED, true).title,
        "hermes-box has never reached This Mac"
    );
}

#[test]
fn says_the_way_through_on_tailscale_as_the_two_computers_are() {
    let local = [("192.168.1.24:6770", "no-answer")];
    let only = addresses(&["192.168.1.24:6770"]);
    let neither = view(&found(&local, &["10.0.4.17"], false), &only);
    assert_eq!(titles(&neither)[0], "Run Tailscale on both");
    let both = view(&found(&TRIED, &["10.0.4.17", "100.70.1.2"], true), &its());
    assert_eq!(
        both.line.as_deref(),
        Some("It’s on another network, 10.0.4.x, on Tailscale.")
    );
    assert_eq!(titles(&both)[0], "Check both are in the same tailnet");
    let worker = view(&found(&local, &["100.70.1.2"], true), &only);
    assert_eq!(
        worker.line.as_deref(),
        Some("It’s on Tailscale, and on no local network.")
    );
    assert_eq!(titles(&worker)[0], "Run Tailscale on This Mac too");
}

#[test]
fn says_the_workspaces_firewall_first_on_its_own_network_and_where_it_moved_to() {
    let same = view(&found(&TRIED, &["192.168.1.40"], false), &its());
    assert_eq!(
        titles(&same),
        [
            "Let Althar through This Mac’s firewall",
            "Install Tailscale on hermes-box"
        ]
    );
    let moved = view(
        &found(&TRIED, &["10.0.4.17"], false),
        &addresses(&["172.20.10.3:6770", "100.88.12.7:6770"]),
    );
    assert_eq!(
        moved.line.as_deref(),
        Some(
            "This Mac isn’t at 192.168.1.24 any more: it’s at 172.20.10.3 now, on another network."
        )
    );
    assert_eq!(titles(&moved)[1], "Or bring This Mac back to 192.168.1.x");
}

#[test]
fn says_what_answered_in_its_workspaces_place_or_refused_it() {
    let refused = found(&[("192.168.1.24:6770", "refused")], &[], false);
    assert_eq!(
        view(&refused, &its()).line.as_deref(),
        Some("This Mac is there, but Althar there isn’t taking workers.")
    );
    let mut rejected = found(&[("192.168.1.24:6770", "rejected")], &[], false);
    rejected.tried[0].detail = Some("ERR_SSL".into());
    let shown = view(&rejected, &its());
    assert_eq!(
        shown.line.as_deref(),
        Some("This Mac answered at 192.168.1.24, but didn’t take hermes-box (ERR_SSL).")
    );
    assert_eq!(titles(&shown), ["Remove hermes-box, then add it again"]);
    assert_eq!(shown.tried[0].said, "Refused hermes-box");
    let other = [
        ("192.168.1.24:6770", "not-home"),
        ("100.88.12.7:6770", "no-route"),
    ];
    let shown = view(&found(&other, &["10.0.4.17"], false), &its());
    assert_eq!(titles(&shown)[0], "Install Tailscale on hermes-box");
    assert_eq!(shown.tried[0].said, "Something else answers");
    let answered = view(
        &found(&[("100.88.12.7:6770", "answered")], &[], false),
        &its(),
    );
    assert_eq!(answered.title, "hermes-box reaches This Mac");
    assert_eq!(
        (answered.tone, answered.ways.len()),
        (Some(WorkerReachTone::Waiting), 0)
    );
}

#[test]
fn reads_never_connected_and_since_when_from_the_workspace() {
    let facts = |more| {
        let facts = away_facts_of(&worker(more));
        (facts.never, facts.since, facts.behind)
    };
    assert_eq!(facts(json!({ "seen": null })), (true, None, None));
    // One the workspace can't say of, as an older one can't, isn't said never to have connected.
    assert_eq!(facts(json!({})), (false, None, None));
    let left = "2026-11-27T09:41:00Z";
    let seen = json!({ "connectedAt": "2026-11-27T08:00:00Z", "leftAt": left });
    assert_eq!(
        facts(json!({ "seen": seen })),
        (false, Some(left.into()), None)
    );
    let behind = json!({ "seen": null, "behind": "workspace" });
    assert_eq!(
        facts(behind),
        (true, None, Some(WorkspaceWorkerBehind::Workspace))
    );
    // One a newer workspace names that this window doesn't: nothing said of it.
    assert_eq!(
        facts(json!({ "seen": null, "behind": "sideways" })),
        (true, None, None)
    );
}

fn away(facts: AwayFacts) -> WorkerReachView {
    let its = its();
    let on = Between {
        addresses: Some(&its),
        ..NAMED
    };
    away_view_of(on, &facts, at(12, 0))
}

fn row(facts: AwayFacts) -> Option<String> {
    away_line_of("This Mac", &facts, at(12, 0))
}

fn unreached() -> Option<WorkerReachFound> {
    Some(WorkerReachFound::Reach {
        reach: found(&TRIED, &["10.0.4.17"], false),
    })
}

#[test]
fn says_why_one_isnt_connected_from_what_it_found_else_what_the_workspace_knows() {
    let elsewhere = || AwayFacts {
        found: Some(WorkerReachFound::Elsewhere),
        ..AwayFacts::default()
    };
    let shown = away(elsewhere());
    assert_eq!(shown.title, "hermes-box belongs to another workspace now");
    assert_eq!(titles(&shown), ["Remove hermes-box here"]);
    assert_eq!(
        row(elsewhere()).as_deref(),
        Some("Added to another workspace")
    );
    let off = away(AwayFacts {
        never: true,
        found: Some(WorkerReachFound::Off),
        ..AwayFacts::default()
    });
    assert_eq!(off.title, "hermes-box doesn’t answer over SSH either");
    assert_eq!(
        titles(&off),
        [
            "Run Tailscale on both",
            "Or put hermes-box on This Mac’s network"
        ]
    );
    let unsaid = away(AwayFacts {
        since: Some(at(9, 41).to_string()),
        found: Some(WorkerReachFound::Unknown),
        ..AwayFacts::default()
    });
    assert!(
        (unsaid.title).starts_with("hermes-box has been offline since 9:41")
            || unsaid.title.contains("09:41")
    );
    assert!((unsaid.line.unwrap()).contains("Its release can’t say what it tried"));
    // Its release turned away says more than what SSH found, but not than another workspace's having it since.
    let behind = |found| AwayFacts {
        behind: Some(WorkspaceWorkerBehind::Worker),
        found,
        ..AwayFacts::default()
    };
    let old = away(behind(unreached()));
    assert_eq!(old.title, "hermes-box needs updating");
    assert_eq!(titles(&old), ["Update hermes-box"]);
    assert_eq!(
        away(behind(Some(WorkerReachFound::Elsewhere))).title,
        "hermes-box belongs to another workspace now"
    );
    let asked = away(AwayFacts {
        never: true,
        found: unreached(),
        checking: true,
        checked_at: Some(at(12, 0).to_string()),
        ..AwayFacts::default()
    });
    assert_eq!(asked.title, "hermes-box has never reached This Mac");
    assert!(asked.checking && asked.note.unwrap().starts_with("Checked at 12:00"));
}

#[test]
fn says_on_its_row_why_in_a_few_words_or_since_when() {
    let never = |found| AwayFacts {
        never: true,
        found,
        ..AwayFacts::default()
    };
    assert_eq!(
        row(never(unreached())).as_deref(),
        Some("Can’t reach This Mac")
    );
    assert_eq!(
        row(never(None)).as_deref(),
        Some("Hasn’t connected to This Mac")
    );
    let since = |found, behind| AwayFacts {
        since: Some(at(9, 41).to_string()),
        found,
        behind,
        ..AwayFacts::default()
    };
    assert!(row(since(None, None)).unwrap().starts_with("Since "));
    assert!((row(since(unreached(), None)).unwrap()).ends_with("· Can’t reach This Mac"));
    assert_eq!(row(AwayFacts::default()), None);
    let workspace = Some(WorkspaceWorkerBehind::Workspace);
    assert!(
        (row(since(None, workspace)).unwrap()).ends_with("· Update Althar on This Mac to connect")
    );
    let worker = AwayFacts {
        never: true,
        behind: Some(WorkspaceWorkerBehind::Worker),
        ..AwayFacts::default()
    };
    assert_eq!(row(worker).as_deref(), Some("Update it to connect"));
}

#[test]
fn says_the_ways_back_for_a_code_unused_one_unconnected_and_one_joined() {
    let waited = code_waited_of("This Mac", &its());
    assert_eq!(waited.title, "Nothing has used the code yet");
    assert_eq!(
        waited.ways[0].body.as_deref(),
        Some("Signed in to the same tailnet as This Mac, which is on it already, at 100.88.12.7.")
    );
    let unconnected = unconnected_view_of(NAMED);
    assert_eq!(
        unconnected.title,
        "hermes-box reaches This Mac, but hasn’t connected"
    );
    assert!(unconnected.ways.iter().all(|way| way.command.is_some()));
    let its = its();
    let joined = joined_view_of(Between {
        addresses: Some(&its),
        ..NAMED
    });
    assert!((joined.ways[0].body.as_deref().unwrap()).contains("workers connect on port 6770"));
    let unnumbered = joined_view_of(NAMED);
    assert!(!unnumbered.ways[0].body.as_deref().unwrap().contains("port"));
}
