//! Adding a worker (`addWorker.test.ts`, `useAddWorker.test.tsx`): an address it can read before it starts, each answer
//! to a step shown at once and told to the app, the workspace's words where it won't sign the worker's key or make a
//! code, its last step's waits, and a setup that ended put away as the dialog closes.
#![cfg(feature = "views")]

mod support;
#[path = "support/workers.rs"]
mod workers;

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::HERE;
use althar_client::elsewhere::model::{
    WorkerCheck, WorkerReleaseState, WorkerSetup, WorkerSetupAction,
};
use althar_contract::{ErrorCode, ErrorCodeNotFound, WorkspaceWorkers};
use althar_kit_setup::computers::add_worker::WorkerPhase;
use althar_kit_setup::computers::{WorkerReachTone, WorkerWay};
use althar_store::testing::FakeWorkspace;
use althar_window::features::settings::add_worker::{
    AddWorker, CODE_GRACE, CONNECT_DEADLINE, CONNECT_GRACE, Code, Joins, Outside, REACH_AGAIN,
    check_problem, checked_line, code_view, connect_of, problem_of, setup_view, ssh_target_of,
    unavailable_of,
};
use serde_json::{Value, json};

use support::{Opened, opened, opened_as};
use workers::FakeWorkers;

const WORKER: &str = "wrk_77777777777777777777777777777777";
const BASE: &str = "https://example.invalid/host-v0.2.0";

fn setup(more: Value) -> WorkerSetup {
    let mut setup = json!({
        "target": { "target": "build@box" }, "workspace": { "id": HERE, "name": "This Mac" }, "name": "box", "phase": "running", "at": 3, "log": [],
    });
    for (key, value) in more.as_object().unwrap() {
        setup[key] = value.clone();
    }
    serde_json::from_value(setup).unwrap()
}

/* ---- in words ---- */

#[test]
fn reads_an_address_as_it_would_be_typed_after_ssh_with_a_port() {
    let read = |typed| ssh_target_of(typed).map(|target| (target.target, target.port));
    assert_eq!(
        read("ssh build@box:2222"),
        Some(("build@box".into(), Some(2222)))
    );
    assert_eq!(read(" box "), Some(("box".into(), None)));
    assert_eq!(read("[fd7a::1]:22"), Some(("[fd7a::1]".into(), Some(22))));
    assert_eq!(read("box:70000"), None);
    assert_eq!(read("box:0"), None);
    assert_eq!(read("not an address"), None);
    assert_eq!(read("-oProxyCommand=x"), None);
}

#[test]
fn says_each_stop_whether_trying_again_can_help_and_what_it_said_where_it_said_anything() {
    let of = |code: &str, said: Option<&str>| problem_of(code, &setup(json!({})), said);
    for code in [
        "Unreachable",
        "HostKeyChanged",
        "UnsupportedOS",
        "UnsupportedArchitecture",
        "NoSystemd",
        "NoUserManager",
        "NotEnoughDisk",
        "ReleaseRejected",
        "AccountConflict",
        "NoPublicKey",
        "Stopped",
    ] {
        assert!(!of(code, None).title.is_empty(), "{code}");
    }
    let linger = of("LingerOff", Some("sudo loginctl enable-linger -- build"));
    assert_eq!(
        linger.title,
        "box would stop the worker whenever you log out."
    );
    assert_eq!(
        linger.command.as_deref(),
        Some("sudo loginctl enable-linger -- build")
    );
    assert_eq!(of("LingerOff", None).command, None);
    assert_eq!(
        of("AuthFailed", None).command.as_deref(),
        Some("ssh build@box")
    );
    assert_eq!(
        of("HostKeyChanged", None).command.as_deref(),
        Some("ssh-keygen -R box")
    );
    for code in [
        "NoRelease",
        "UnsupportedOS",
        "NoUserManager",
        "AccountConflict",
    ] {
        assert!(!of(code, None).retry, "{code}");
    }
    // SSH's and the worker's own words go to main.log: the window says a short line.
    assert_eq!(of("CannotDownload", Some("curl: (6)")).body, None);
    assert_eq!(of("Whatever", Some("it broke")).body, None);
    assert_eq!(
        of("WorkerNotAdded", Some("The workspace is busy.")).title,
        "The workspace is busy."
    );
    assert_eq!(
        of("WorkerNotAdded", None).title,
        "The workspace couldn’t sign the worker’s key."
    );
}

#[test]
fn says_plainly_where_no_release_can_add_a_worker_and_the_newest_it_found() {
    let title = "There’s no Althar release with workers yet.";
    let newest =
        "The newest host release, 0.1.0, came before workers. Check again once a newer one is out.";
    let stopped = problem_of("NoWorkerRelease", &setup(json!({})), Some("0.1.0"));
    assert_eq!(
        (stopped.title.as_str(), stopped.body.as_deref()),
        (title, Some(newest))
    );
    let carried = problem_of("NoWorker", &setup(json!({ "version": "0.1.0" })), None);
    assert_eq!(carried.body.as_deref(), Some(newest));
    let none = |newest: Option<&str>| {
        unavailable_of(Some(&WorkerReleaseState::None {
            newest: newest.map(str::to_owned),
        }))
        .unwrap()
    };
    assert_eq!(none(Some("0.1.0")).title, title);
    assert_eq!(
        none(None).body.as_deref(),
        Some("No host release is published. Check again once one is out.")
    );
    assert!(unavailable_of(Some(&ready())).is_none());
    assert!(unavailable_of(None).is_none());
}

const JOINS: Joins = Joins {
    workspace: "This Mac",
    addresses: None,
};

#[test]
fn draws_a_setup_as_the_dialog_has_it() {
    let view = |more| setup_view(&setup(more), JOINS, false);
    let plain = view(json!({ "at": 2 }));
    assert_eq!((plain.name.as_str(), plain.at), ("box", 2));
    assert!(plain.progress.is_none() && plain.host_key.is_none() && plain.problem.is_none());
    let empty = view(json!({ "progress": { "bytes": 0, "total": 0 } }));
    assert_eq!(empty.progress.unwrap().fraction, 0.);
    let half =
        view(json!({ "progress": { "bytes": 1_048_576, "total": 2_097_152 }, "sending": true }));
    let half = half.progress.unwrap();
    assert_eq!(
        (half.fraction, half.megabytes, half.sending),
        (0.5, 2., true)
    );
    let key = json!({ "host": "box", "type": "RSA", "fingerprint": "SHA256:x" });
    let key = view(json!({ "hostKey": key })).host_key.unwrap();
    assert_eq!(
        (key.fingerprint.as_str(), key.kind.as_deref()),
        ("SHA256:x", Some("RSA"))
    );
    let failed = view(json!({ "phase": "failed", "problem": { "code": "Unreachable" } }));
    assert!(failed.problem.unwrap().retry);
}

fn check(sandbox: Value, agents: Value, allowed: Option<&str>) -> WorkerCheck {
    let mut check = json!({ "sandbox": sandbox, "agents": agents });
    if let Some(allowed) = allowed {
        check["allowed"] = json!(allowed);
    }
    serde_json::from_value(check).unwrap()
}

#[test]
fn says_what_a_workers_check_found_and_what_stops_a_task_there() {
    let starts = || json!({ "starts": true });
    let agent = |name: &str, more: Value| {
        let mut agent = json!({ "id": name, "name": name, "signedIn": true });
        for (key, value) in more.as_object().unwrap() {
            agent[key] = value.clone();
        }
        agent
    };
    let up = |name| agent(name, json!({ "started": true }));
    assert_eq!(
        checked_line(&check(starts(), json!([]), None)),
        "Its sandbox starts. Sign its agents in on its sheet."
    );
    let both = check(starts(), json!([up("Claude Code"), up("Codex")]), None);
    assert_eq!(
        checked_line(&both),
        "Its sandbox starts, and Claude Code and Codex started."
    );
    assert!(check_problem(&both, "box").is_none());
    let fix = "sudo sh -c x";
    let fails = |fix: Option<&str>, allowed| {
        let mut sandbox = json!({ "starts": false, "problem": "NoUserNamespaces" });
        if let Some(fix) = fix {
            sandbox["fix"] = json!(fix);
        }
        check_problem(&check(sandbox, json!([]), allowed), "box").unwrap()
    };
    let named = fails(Some(fix), None);
    assert_eq!(named.title, "Its agents’ sandbox can’t start on box.");
    assert_eq!(named.command.as_deref(), Some(fix));
    let body = |fix, allowed| fails(fix, allowed).body.unwrap();
    assert!(body(None, None).contains("keeps user namespaces off"));
    assert!(
        body(Some(fix), Some("NeedsAdministrator")).contains("can’t use sudo without a password")
    );
    assert!(body(Some(fix), Some("SandboxStillFails")).contains("still can’t after that"));
    let missing = json!({ "starts": false, "problem": "NoSocat" });
    assert_eq!(
        check_problem(&check(missing, json!([]), None), "box")
            .unwrap()
            .title,
        "The worker on box is missing what its sandbox needs."
    );
    let off = agent(
        "Codex",
        json!({ "started": false, "message": "Not signed in." }),
    );
    let off = check_problem(&check(starts(), json!([off]), None), "box").unwrap();
    assert_eq!(
        (off.title.as_str(), off.body.as_deref()),
        ("Codex couldn’t start on box.", Some("Not signed in."))
    );
}

#[test]
fn gives_the_codes_line_says_it_is_being_made_or_why_the_workspace_made_none() {
    let now = 1_000_000.;
    let code = |expires_at| Code {
        code: "althar-worker1.e30".into(),
        expires_at,
    };
    assert_eq!(
        code_view(Some(&code(now + 600_000.)), None, now, Some(BASE)).command,
        Some(format!(
            "curl -fsSL {BASE}/althar-worker.sh | ALTHAR_RELEASE_BASE={BASE} sh -s -- join 'althar-worker1.e30'"
        ))
    );
    // One run out is being made again.
    assert_eq!(
        code_view(Some(&code(now)), None, now, Some(BASE)).command,
        None
    );
    assert_eq!(
        code_view(Some(&code(now + 1.)), None, now, None).command,
        None
    );
    let failed = code_view(None, Some("The workspace is busy."), now, Some(BASE));
    assert_eq!(failed.failed.as_deref(), Some("The workspace is busy."));
}

fn reach(result: &str) -> Value {
    json!({ "kind": "reach", "reach": {
        "tried": [{ "address": "100.88.12.7:6770", "result": result }],
        "own": { "addresses": ["10.0.4.17"], "tailscale": false },
    } })
}

fn done(more: Value) -> WorkerSetup {
    let mut all = json!({ "phase": "done", "at": 6, "workerId": WORKER });
    for (key, value) in more.as_object().unwrap() {
        all[key] = value.clone();
    }
    setup(all)
}

#[test]
fn says_its_last_step_its_connection() {
    let connect = |more, overdue| connect_of(&done(more), JOINS, overdue);
    let waiting = connect(json!({}), false).unwrap();
    assert!(!waiting.reaching && waiting.reach.is_none() && waiting.failed.is_none());
    assert!(
        connect(json!({ "reaching": true }), false)
            .unwrap()
            .reaching
    );
    // Not yet checked, or stopped at its check: no last step yet.
    assert!(connect(json!({ "at": 5 }), false).is_none());
    let cant = connect(json!({ "reach": reach("no-route") }), false).unwrap();
    assert_eq!(cant.failed.as_deref(), Some("It can’t reach This Mac."));
    assert_eq!(cant.reach.unwrap().title, "box can’t reach This Mac");
    let soon = connect(json!({ "reach": reach("answered") }), false).unwrap();
    assert_eq!(
        (soon.failed, soon.reach.unwrap().tone),
        (None, Some(WorkerReachTone::Waiting))
    );
    let overdue = connect(json!({ "reach": reach("answered") }), true).unwrap();
    assert_eq!(
        overdue.failed.as_deref(),
        Some("It reaches This Mac, but hasn’t connected.")
    );
    let failed = |kind: &str| {
        let found = json!({ "reach": { "kind": kind } });
        connect(found, false).unwrap().failed.unwrap()
    };
    assert_eq!(failed("unknown"), "It hasn’t connected to This Mac.");
    assert_eq!(failed("off"), "It doesn’t answer over SSH any more.");
}

/* ---- as its dialog goes ---- */

fn ready() -> WorkerReleaseState {
    WorkerReleaseState::Ready {
        version: "0.2.0".into(),
        base: BASE.into(),
    }
}

struct Adding {
    on: Opened,
    app: Rc<FakeWorkers>,
    adder: Rc<AddWorker>,
    added: Rc<RefCell<Vec<String>>>,
}

/// The dialog open, over SSH.
fn adding() -> Adding {
    adding_to(opened(), FakeWorkers::new(), "This Mac")
}

fn adding_to(on: Opened, app: Rc<FakeWorkers>, name: &str) -> Adding {
    let added: Rc<RefCell<Vec<String>>> = Rc::default();
    let hears = added.clone();
    let adder = AddWorker::new(
        on.workspace.clone(),
        Some(app.clone()),
        Outside {
            here: true,
            workspace: name.into(),
            added: Box::new(move |id| hears.borrow_mut().push(id.to_owned())),
        },
        &on.scope,
    );
    adder.open();
    Adding {
        on,
        app,
        adder,
        added,
    }
}

impl Adding {
    fn phase(&self) -> Option<WorkerPhase> {
        self.adder.setup().map(|setup| setup.phase)
    }

    fn last_act(&self) -> WorkerSetupAction {
        self.app.acts.borrow().last().cloned().expect("it was told")
    }

    /// Its worker as the workspace reads it.
    fn reads(&self, connected: bool, joined_with: &[&str]) {
        let workers: WorkspaceWorkers = serde_json::from_value(json!({
            "enabled": true, "adds": true, "addresses": ["100.88.12.7:6770"], "workers": [{
                "workerId": WORKER, "name": "box", "connected": connected, "busy": false, "providers": [],
                "projects": [], "task": null, "joinedWith": joined_with,
            }],
        }))
        .unwrap();
        self.adder.set_workers(Some(Rc::new(workers)));
    }

    fn codes(&self, code: &str) {
        let expires = jiff::Timestamp::now().as_millisecond() + 600_000;
        let made = json!({ "code": code, "expiresAt": expires, "id": code });
        self.on
            .calls
            .answer("CreateWorkerCode", move |_| Ok(made.clone()));
    }

    fn command(&self) -> Option<String> {
        self.adder.code()?.command
    }
}

#[test]
fn asks_for_an_address_it_can_read_shows_the_setup_at_once_and_takes_it_back_where_it_wont_start() {
    let a = adding();
    a.adder.add();
    assert_eq!(
        a.adder.address_error().as_deref(),
        Some("Give its SSH address, as you would after ssh.")
    );
    a.adder.set_address("not an address");
    assert_eq!(a.adder.address_error(), None);
    a.adder.add();
    assert_eq!(
        a.adder.address_error().as_deref(),
        Some("That isn’t an SSH address. Use a name from your SSH config, or user@host.")
    );
    a.adder.set_address("ssh build@box:2222");
    a.adder.add();
    let shown = a.adder.setup().unwrap();
    assert_eq!(
        (shown.name.as_str(), shown.phase, shown.at),
        ("box", WorkerPhase::Running, 0)
    );
    assert_eq!(a.app.last_asked(), "set up build@box Some(2222) true here");
    a.app
        .set_up
        .give(Err("Another worker is being added.".into()));
    a.on.runtime.run();
    assert!(a.adder.setup().is_none());
    assert_eq!(
        a.adder.address_error().as_deref(),
        Some("Another worker is being added.")
    );
}

#[test]
fn has_its_workspace_sign_the_workers_key_once_and_hands_what_it_gave_to_the_app() {
    let a = adding();
    let grant = json!({
        "addresses": [], "authority": "ca", "certificate": "cert", "port": 6770, "serverName": "s",
        "workerId": WORKER, "workspaceId": "ws",
    });
    a.on.calls.answer("AddWorker", move |_| Ok(grant.clone()));
    let enroll = || {
        setup(json!({
            "phase": "enroll", "publicKey": "key_1", "target": { "target": "build@box", "port": 2222 },
        }))
    };
    a.app.tell(Some(enroll()));
    a.app.tell(Some(enroll()));
    a.on.runtime.run();
    let signed = a.on.calls.made_of("AddWorker");
    assert_eq!(signed.len(), 1);
    assert_eq!(
        (&signed[0]["publicKey"], &signed[0]["ssh"]),
        (&json!("key_1"), &json!("build@box:2222"))
    );
    assert!(
        matches!(a.last_act(), WorkerSetupAction::Enroll { grant } if grant["workerId"] == WORKER)
    );
}

#[test]
fn has_only_the_workspace_that_started_the_setup_sign_its_key_with_another_ones_screen_kept() {
    let app = FakeWorkers::new();
    // This computer's screen is kept, and hears the app first.
    let here = adding_to(opened(), app.clone(), "This Mac");
    let studio = adding_to(
        opened_as("home_studio", FakeWorkspace::new()),
        app.clone(),
        "studio",
    );
    for one in [&here, &studio] {
        one.on.calls.answer("AddWorker", |_| Ok(json!({
            "addresses": [], "authority": "ca", "certificate": "cert", "port": 6770, "serverName": "s",
            "workerId": WORKER, "workspaceId": "ws",
        })));
    }
    studio.adder.set_address("build@box");
    studio.adder.add();
    assert!(app.last_asked().ends_with("home_studio"));
    let of_studio = |more: Value| {
        let mut all = json!({ "workspace": { "id": "home_studio", "name": "studio" } });
        for (key, value) in more.as_object().unwrap() {
            all[key] = value.clone();
        }
        setup(all)
    };
    app.tell(Some(of_studio(
        json!({ "phase": "enroll", "publicKey": "key_1" }),
    )));
    here.on.runtime.run();
    studio.on.runtime.run();
    assert!(here.on.calls.made_of("AddWorker").is_empty());
    assert_eq!(studio.on.calls.made_of("AddWorker").len(), 1);
    assert_eq!(app.acts.borrow().len(), 1);

    // Checked, not connected: only its own workspace has it asked why, and both say which one it joins.
    app.tell(Some(of_studio(json!({
        "phase": "done", "at": 6, "workerId": WORKER,
    }))));
    let asked = app.acts.borrow().len();
    here.on.runtime.adjust(CONNECT_GRACE);
    assert_eq!(app.acts.borrow().len(), asked);
    studio.on.runtime.adjust(CONNECT_GRACE);
    assert!(matches!(studio.last_act(), WorkerSetupAction::Reach { .. }));
}

#[test]
fn fails_in_words_where_the_workspace_wont_sign_the_key_and_tells_the_app_for_its_log() {
    let a = adding();
    let refusal = ErrorCode::NotFound(ErrorCodeNotFound::default());
    a.on.calls.refuse("AddWorker", refusal);
    a.app.tell(Some(setup(
        json!({ "phase": "enroll", "publicKey": "key_1" }),
    )));
    a.on.runtime.run();
    let shown = a.adder.setup().unwrap();
    assert_eq!(shown.phase, WorkerPhase::Failed);
    let title = shown.problem.unwrap().title;
    assert_eq!(
        a.last_act(),
        WorkerSetupAction::Unsigned { said: Some(title) }
    );
}

#[test]
fn shows_each_answer_to_a_step_at_once_and_tells_the_app() {
    let a = adding();
    let key = json!({ "host": "box", "type": "ssh-ed25519", "fingerprint": "SHA256:abc" });
    a.app
        .tell(Some(setup(json!({ "phase": "trust", "hostKey": key }))));
    a.adder.trust();
    assert_eq!(a.phase(), Some(WorkerPhase::Running));
    assert_eq!(a.last_act(), WorkerSetupAction::Trust);
    a.app.tell(Some(setup(
        json!({ "phase": "failed", "problem": { "code": "Unreachable" } }),
    )));
    a.adder.again();
    let again = a.adder.setup().unwrap();
    assert_eq!((again.phase, again.at), (WorkerPhase::Running, 0));
    assert_eq!(a.last_act(), WorkerSetupAction::Again);
    a.adder.stop();
    assert_eq!(a.last_act(), WorkerSetupAction::Stop);
    for press in [AddWorker::check_worker, AddWorker::allow] {
        a.app.tell(Some(done(json!({ "at": 5 }))));
        press(&a.adder);
        assert!(a.adder.setup().unwrap().checking);
    }
    assert_eq!(a.last_act(), WorkerSetupAction::Sandbox);
    a.adder.reach();
    assert_eq!(a.last_act(), WorkerSetupAction::Reach { addresses: None });
}

#[test]
fn puts_away_a_setup_that_ended_as_the_dialog_closes_and_leaves_one_that_goes_on() {
    let a = adding();
    a.app.tell(Some(setup(json!({}))));
    a.adder.close();
    assert!(!a.adder.is_open());
    assert!(a.app.acts.borrow().is_empty());
    assert_eq!(a.phase(), Some(WorkerPhase::Running));
    a.adder.open();
    a.app.tell(Some(setup(
        json!({ "phase": "failed", "problem": { "code": "Unreachable" } }),
    )));
    a.adder.close();
    assert_eq!(a.last_act(), WorkerSetupAction::Dismiss);
    assert!(a.adder.setup().is_none());
}

#[test]
fn gives_way_to_the_workers_sheet_once_it_connects() {
    let a = adding();
    a.app.tell(Some(done(json!({}))));
    a.reads(false, &[]);
    assert!(a.added.borrow().is_empty());
    a.reads(true, &[]);
    assert_eq!(*a.added.borrow(), [WORKER]);
    assert!(!a.adder.is_open());
    assert_eq!(a.last_act(), WorkerSetupAction::Dismiss);
    a.reads(true, &[]);
    assert_eq!(a.added.borrow().len(), 1);
}

#[test]
fn asks_an_added_worker_why_it_hasnt_connected_again_while_it_reaches_and_fails_at_its_deadline() {
    let a = adding();
    a.reads(false, &[]);
    a.app.tell(Some(done(json!({}))));
    a.on.runtime.adjust(CONNECT_GRACE - 1);
    assert!(a.app.acts.borrow().is_empty());
    a.on.runtime.adjust(1);
    let asks = WorkerSetupAction::Reach {
        addresses: Some(vec!["100.88.12.7:6770".into()]),
    };
    assert_eq!(a.last_act(), asks);
    assert!(a.adder.setup().unwrap().connect.unwrap().reaching);
    // It reaches its workspace: asked again a while later, and the step fails at its deadline.
    let reached = || done(json!({ "reach": reach("answered") }));
    a.app.tell(Some(reached()));
    a.on.runtime.adjust(REACH_AGAIN);
    assert_eq!(a.app.acts.borrow().len(), 2);
    a.app.tell(Some(reached()));
    let failed = || a.adder.setup().unwrap().connect.unwrap().failed;
    a.on.runtime.adjust(CONNECT_DEADLINE - REACH_AGAIN - 1);
    assert_eq!(failed(), None);
    a.on.runtime.adjust(1);
    assert!(failed().is_some());
    // One found unable waits for Check again.
    let b = adding();
    b.app
        .tell(Some(done(json!({ "reach": reach("no-route") }))));
    b.on.runtime.adjust(CONNECT_DEADLINE * 2);
    assert!(b.app.acts.borrow().is_empty());
}

#[test]
fn says_it_couldnt_find_out_which_release_to_install_from_until_check_again_finds_one() {
    let a = adding();
    a.codes("althar-worker1.e30");
    a.app.release.give(Err("offline".into()));
    a.adder.set_way(WorkerWay::Code);
    a.on.runtime.run();
    assert_eq!(
        a.adder.code().unwrap().failed.as_deref(),
        Some(
            "Couldn’t find out which release to install from. Check your connection, then check again."
        )
    );
    assert!(a.adder.unavailable().is_none());
    a.adder.check();
    assert!(a.adder.checking());
    assert_eq!(a.app.last_asked(), "release true");
    a.app.release.give(Ok(ready()));
    a.on.runtime.run();
    assert!(a.command().unwrap().contains("join 'althar-worker1.e30'"));
    assert!(!a.adder.checking());
}

#[test]
fn keeps_the_workspaces_words_while_check_again_asks_it_for_a_code_and_drops_one_asked_before_it_left()
 {
    let a = adding();
    a.app.release.give(Ok(ready()));
    let refusal = ErrorCode::NotFound(ErrorCodeNotFound::default());
    a.on.calls.refuse("CreateWorkerCode", refusal);
    a.adder.set_way(WorkerWay::Code);
    a.on.runtime.run();
    let failed = a.adder.code().unwrap().failed;
    assert!(failed.is_some());
    a.on.calls.hold("CreateWorkerCode");
    a.adder.check();
    a.app.release.give(Ok(ready()));
    a.on.runtime.run();
    assert!(a.adder.checking());
    assert_eq!(a.adder.code().unwrap().failed, failed);
    // Over SSH and back: the code's way asks afresh, and shows only the code asked last.
    a.adder.set_way(WorkerWay::Ssh);
    a.codes("althar-worker2.e30");
    a.adder.set_way(WorkerWay::Code);
    a.on.runtime.run();
    a.on.calls.let_go_last("CreateWorkerCode");
    a.on.runtime.run();
    assert!(a.command().unwrap().contains("althar-worker2"));
    a.codes("althar-worker1.e30");
    a.on.calls.let_go("CreateWorkerCode");
    a.on.runtime.run();
    assert!(a.command().unwrap().contains("althar-worker2"));
}

#[test]
fn opens_the_sheet_of_the_worker_that_joined_with_its_code_and_says_the_ways_back_while_none_has() {
    let a = adding();
    a.app.release.give(Ok(ready()));
    a.codes("code_1");
    a.adder.set_way(WorkerWay::Code);
    a.on.runtime.run();
    assert!(a.adder.code().unwrap().waited.is_none());
    a.on.runtime.adjust(CODE_GRACE);
    let waited = |a: &Adding| a.adder.code().unwrap().waited.unwrap().title;
    assert_eq!(waited(&a), "Nothing has used the code yet");
    // Another worker added meanwhile isn't this dialog's.
    a.reads(true, &["code_9"]);
    a.on.runtime.run();
    assert!(a.added.borrow().is_empty());
    a.reads(false, &["code_1"]);
    a.on.runtime.run();
    assert_eq!(waited(&a), "box joined This Mac, but hasn’t connected");
    a.reads(true, &["code_1"]);
    assert_eq!(*a.added.borrow(), [WORKER]);
    assert!(!a.adder.is_open());
}

#[test]
fn a_setup_that_didnt_start_takes_nothing_from_the_one_asked_for_since() {
    let a = adding();
    a.adder.set_address("ssh build@box");
    a.adder.add();
    a.adder.set_address("ssh build@bench");
    a.adder.add();
    a.app.set_up.give(Err("It couldn’t be reached.".into()));
    a.on.runtime.run();
    assert_eq!(a.adder.setup().expect("under way").name, "bench");
    assert_eq!(a.adder.address_error(), None);
}
