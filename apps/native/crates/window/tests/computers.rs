//! Settings › Computers (`useWorkers.test.ts`, `workerReach.test.ts`, `useApprovals.test.ts`, `useLoad.test.ts`): where a
//! worker stands and why it isn't connected, what the person chooses for one shown at once, and whether a phone approves.

mod support;

use althar_contract::{ErrorCode, ErrorCodeNotFound, WorkspaceWorker};
use althar_window::features::phones::approvals::{Approval, ApprovalsModel, print_of};
use althar_window::features::settings::computers::ComputersModel;
use althar_window::shared::computers::load::memory_of;
use althar_window::shared::computers::worker_reach::{
    TAILSCALE, away_of, host_of, on_tailscale, ways_back,
};
use althar_window::shared::computers::workers::{Standing, mib_of, standing_of, unready_of};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

use support::{Opened, opened};

fn worker(over: Value) -> Value {
    let mut worker = json!({
        "workerId": "w1", "name": "hermes", "connected": true, "busy": false, "task": null, "tasks": [],
        "projects": [{ "id": "p1", "name": "kestrel" }], "providers": ["codex"], "anyProject": true,
        "atOnce": { "count": 2, "own": null, "machine": { "count": 2, "memory": 8, "cores": 4 } },
        "seen": { "connectedAt": "2026-06-18T08:00:00.000Z" },
    });
    for (key, value) in over.as_object().unwrap() {
        worker[key] = value.clone();
    }
    worker
}

fn read(over: Value) -> WorkspaceWorker {
    serde_json::from_value(worker(over)).unwrap()
}

fn refused() -> ErrorCode {
    ErrorCode::NotFound(ErrorCodeNotFound::default())
}

#[test]
fn says_memory_as_the_system_does() {
    assert_eq!(memory_of(0.), "0 MB");
    assert_eq!(memory_of(10.), "1 MB");
    assert_eq!(memory_of(19.5 * 1024f64.powi(3)), "19.5 GB");
    assert_eq!(memory_of(32. * 1024f64.powi(3)), "32 GB");
    assert_eq!(
        (mib_of(640), mib_of(12_698)),
        ("640 MB".into(), "12.4 GB".into())
    );
}

#[test]
fn stands_where_its_connection_work_room_and_check_put_it() {
    let capacity = |memory: i64| json!({ "platform": "linux", "architecture": "x64", "cpuCores": 4, "freeMemoryMib": memory, "freeDiskMib": 10 });
    let sandbox =
        json!({ "starts": false, "problem": "NoUserNamespaces", "fix": "sudo sysctl x=1" });
    let checked = |sandbox: Value, starts: bool| json!({ "sandbox": sandbox, "models": [], "tools": [], "agents": [{ "providerId": "codex", "starts": starts }] });
    let fine = json!({ "starts": true });
    let stands = |over: Value| standing_of(&read(over));
    assert_eq!(stands(json!({})), Standing::Free);
    assert_eq!(
        stands(json!({ "connected": false, "busy": true })),
        Standing::Offline
    );
    assert_eq!(stands(json!({ "busy": true })), Standing::Working);
    assert_eq!(stands(json!({ "capacity": capacity(0) })), Standing::Full);
    assert_eq!(stands(json!({ "capacity": capacity(1) })), Standing::Free);
    assert_eq!(
        stands(json!({ "readiness": checked(sandbox.clone(), true) })),
        Standing::Unready
    );
    assert_eq!(
        stands(json!({ "readiness": checked(fine.clone(), false) })),
        Standing::Unready
    );
    // Signed in to none of them, nothing it could start failed.
    assert_eq!(
        stands(json!({ "readiness": checked(fine, false), "signedIn": [] })),
        Standing::Free
    );
    let access = json!([{ "fetches": false, "projectId": "p1", "repository": "a/b" }]);
    assert_eq!(stands(json!({ "access": access })), Standing::Unready);
    let unready = unready_of(&read(json!({ "readiness": checked(sandbox, true) }))).unwrap();
    assert_eq!(unready.command.as_deref(), Some("sudo sysctl x=1"));
}

#[test]
fn says_why_a_worker_isnt_connected_and_the_ways_back() {
    assert_eq!(
        (host_of("192.168.1.4:7443"), host_of("[fe80::1]:7443")),
        ("192.168.1.4", "fe80::1")
    );
    assert!(on_tailscale("100.64.0.1") && !on_tailscale("100.128.0.1") && !on_tailscale("name"));
    let addresses = ["100.70.1.2:7443".to_owned(), "192.168.1.4:7443".to_owned()];
    let ways = ways_back("This Mac", &addresses, None);
    assert_eq!(ways[0].command.as_deref(), Some(TAILSCALE));
    assert!(ways[0].body.as_ref().unwrap().contains("100.70.1.2"));
    assert!(ways[1].body.as_ref().unwrap().contains("192.168.1.x"));
    assert_eq!(ways_back("This Mac", &[], None)[1].body, None);

    let now: Timestamp = "2026-06-18T12:00:00Z".parse().unwrap();
    let never = away_of(&read(json!({ "connected": false, "seen": null })));
    assert!(never.never && never.view("hermes", "This Mac", &[], now).waiting);
    let left =
        json!({ "connectedAt": "2026-06-18T08:00:00.000Z", "leftAt": "2026-06-18T09:00:00.000Z" });
    let gone = away_of(&read(json!({ "connected": false, "seen": left })));
    assert!(!gone.never && gone.line("This Mac", now).is_some());
    let behind = away_of(&read(json!({ "connected": false, "behind": "worker" })));
    assert!(!behind.view("hermes", "This Mac", &[], now).waiting);
}

fn computers(on: &Opened, workers: Value) -> std::rc::Rc<ComputersModel> {
    serve(on, workers);
    let project = |id: &str, name: &str| {
        json!({
            "id": id, "name": name, "slug": name, "ink": "clay", "working": 0, "yours": 0, "running": 0, "tasks": 0,
            "repositories": [], "repository": null, "lastWorkAt": null, "onlyAccounts": null, "rotateAccounts": false,
            "usageLimit": "wait", "worktrees": null,
        })
    };
    let projects =
        json!({ "cursor": 0, "projects": [project("p1", "kestrel"), project("p2", "wren")] });
    on.calls
        .answer("ListProjects", move |_| Ok(projects.clone()));
    let model = ComputersModel::new(on.workspace.clone(), &on.scope);
    on.runtime.run();
    model
}

fn serve(on: &Opened, workers: Value) {
    let answer = json!({ "enabled": true, "workers": workers });
    on.calls.answer("GetWorkers", move |_| Ok(answer.clone()));
}

fn at_once(model: &ComputersModel) -> u32 {
    let workers = model.workers().unwrap();
    let count = &workers.workers[0].at_once.as_ref().unwrap().count;
    serde_json::from_value(serde_json::to_value(count).unwrap()).unwrap()
}

#[test]
fn shows_a_workers_number_at_once_and_keeps_it_over_a_read_from_before() {
    let on = opened();
    let model = computers(&on, json!([worker(json!({}))]));
    assert_eq!(at_once(&model), 2);
    on.calls.accept("SetWorkerAgentsAtOnce");
    on.calls.hold("SetWorkerAgentsAtOnce");
    model.set_at_once("w1", Some(5));
    assert_eq!(at_once(&model), 5);
    // Read again before the workspace took it: still as chosen.
    on.runtime.adjust(3_000);
    assert_eq!(at_once(&model), 5);
    serve(
        &on,
        json!([worker(
            json!({ "atOnce": { "count": 5, "own": 5, "machine": { "count": 2, "memory": 8, "cores": 4 } } })
        )]),
    );
    on.calls.let_go("SetWorkerAgentsAtOnce");
    on.runtime.run();
    assert_eq!(at_once(&model), 5);
    // Settled, a later choice made elsewhere shows.
    serve(&on, json!([worker(json!({}))]));
    on.runtime.adjust(3_000);
    assert_eq!(at_once(&model), 2);
}

#[test]
fn takes_back_what_the_workspace_refuses_and_says_why() {
    let on = opened();
    let model = computers(&on, json!([worker(json!({}))]));
    on.calls.refuse("SetWorkerAgentsAtOnce", refused());
    model.set_at_once("w1", Some(5));
    on.runtime.run();
    assert_eq!((at_once(&model), model.problems().len()), (2, 1));

    on.calls.refuse("SetWorkerProjects", refused());
    model.set_projects("w1", &["p2".to_owned()]);
    let projects =
        |model: &ComputersModel| model.workers().unwrap().workers[0].projects[0].id.clone();
    assert_eq!(projects(&model), "p2");
    on.runtime.run();
    assert_eq!(projects(&model), "p1");

    on.calls.refuse("RemoveWorker", refused());
    model.open(Some("w1"));
    model.remove("w1");
    assert_eq!(
        (model.workers().unwrap().workers.len(), model.opened()),
        (0, None)
    );
    on.runtime.run();
    assert_eq!(model.workers().unwrap().workers.len(), 1);
    on.calls.accept("RemoveWorker");
    model.remove("w1");
    on.runtime.run();
    // Off the list, even where a read still has it.
    assert!(model.workers().unwrap().workers.is_empty() && model.problems().is_empty());
}

fn approver(confirmed: Value) -> Value {
    json!({
        "approverId": "a1", "deviceId": "d1", "enrolledAt": "2026-06-18T08:00:00.000Z", "confirmedAt": confirmed,
        "revokedAt": null, "fingerprint": "abcdef0123456789ffff", "platform": "ios", "protection": "secure_enclave",
        "unlock": "biometric",
    })
}

#[test]
fn walks_a_phone_from_asked_to_confirmed_to_stopped() {
    let on = opened();
    let serve = |approvers: Value| {
        let answer = json!({ "approvers": approvers });
        on.calls
            .answer("ListApprovers", move |_| Ok(answer.clone()));
    };
    serve(json!([]));
    let model = ApprovalsModel::new(on.workspace.clone(), &on.scope).unwrap();
    let now: Timestamp = "2026-06-18T12:00:00Z".parse().unwrap();
    let of = |model: &ApprovalsModel| model.of("d1", now, &TimeZone::UTC);
    assert_eq!(of(&model), None);
    on.runtime.run();
    assert_eq!(of(&model), Some(Approval::Off));

    on.calls.refuse("CreateApproverEnrollment", refused());
    model.let_approve("d1");
    assert_eq!(of(&model), Some(Approval::Waiting(300_000)));
    on.runtime.run();
    assert_eq!(of(&model), Some(Approval::Off));
    assert!(model.problem().is_some());

    on.calls.hold("CreateApproverEnrollment");
    model.let_approve("d1");
    on.runtime.adjust(10_000);
    assert_eq!(of(&model), Some(Approval::Waiting(290_000)));
    on.runtime.adjust(290_000);
    assert_eq!(of(&model), Some(Approval::Off));

    // Enrolled from the phone: read as the workspace says its devices changed.
    serve(json!([approver(Value::Null)]));
    use althar_client::reads::{Heard, Touching};
    let change = Touching::new("client_device", "d1", None, None);
    on.workspace.feed().heard(&Heard::changed(change));
    on.runtime.run();
    assert!(
        matches!(of(&model), Some(Approval::Confirm { print, .. }) if print == "ABCD EF01 2345 6789")
    );
    on.calls.hold("ConfirmApprover");
    model.confirm("d1");
    assert!(matches!(of(&model), Some(Approval::On { since, .. }) if since == "Today"));
    on.calls.accept("RevokeApprover");
    model.stop("d1");
    on.runtime.run();
    assert_eq!(of(&model), Some(Approval::Off));
    assert_eq!(print_of("ab"), "AB");
}
