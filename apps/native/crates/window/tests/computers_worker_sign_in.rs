//! What the window does with a worker over SSH and its workspace's calls (`workerSignIn.test.tsx`): an agent's sign-in
//! there, each step its own sign-in says; one taken out, or its projects or number changed; and Check again.

mod support;
#[path = "support/workers.rs"]
mod workers;

use althar_client::elsewhere::model::{CheckedAgent, WorkerSandbox, WorkerSignInEvent};
use althar_client::reads::keys;
use althar_contract::{ErrorCode, ErrorCodeNotFound, WorkspaceWorker, WorkspaceWorkers};
use althar_window::shared::computers::worker_check::{Checked, WorkerChecks, checked_worker};
use althar_window::shared::computers::worker_host::SignInAct;
use althar_window::shared::computers::worker_presses::{What, WorkerPresses};
use althar_window::shared::computers::worker_sign_in::{Step, WorkerSignIns};
use serde_json::{Value, json};

use support::{Opened, opened};
use workers::FakeWorkers;

const BOX: &str = "wrk_77777777777777777777777777777777";
const OTHER: &str = "wrk_88888888888888888888888888888888";

fn worker(more: Value) -> WorkspaceWorker {
    let mut worker = json!({
        "workerId": BOX, "name": "box", "ssh": "althar@box:2222", "anyProject": true, "signedIn": [],
        "connected": true, "busy": false, "providers": ["claude-code", "codex", "opencode"],
        "projects": [{ "id": "proj_m", "name": "Kestrel" }], "task": null,
        "atOnce": { "count": 3, "own": null, "machine": { "count": 3, "cores": 8, "memory": 16 } },
    });
    for (key, value) in more.as_object().unwrap() {
        worker[key] = value.clone();
    }
    serde_json::from_value(worker).unwrap()
}

fn event(event: Value) -> WorkerSignInEvent {
    serde_json::from_value(event).unwrap()
}

fn agent(id: &str, signed_in: bool, more: Value) -> CheckedAgent {
    let mut agent = json!({ "id": id, "name": id, "signedIn": signed_in });
    for (key, value) in more.as_object().unwrap() {
        agent[key] = value.clone();
    }
    serde_json::from_value(agent).unwrap()
}

/* ---- an agent's sign-in on a worker ---- */

fn step(signing: &WorkerSignIns) -> Option<Step> {
    signing.signing_in().map(|on| on.step)
}

#[test]
fn shows_each_step_its_sign_in_says_and_once_signed_in_holds_who_is_until_a_read_says_the_same() {
    let on = opened();
    let app = FakeWorkers::new();
    let signing = WorkerSignIns::new(Some(app.clone()), &on.scope);
    // Nothing under way: what the app says is no one's.
    app.say(&event(json!({ "kind": "failed", "message": "stray" })));
    assert_eq!(signing.signing_in(), None);
    signing.start(&worker(json!({})), "claude-code");
    assert_eq!(step(&signing), Some(Step::Starting));
    assert_eq!(
        app.last_asked(),
        "sign in althar@box:2222 claude-code browser"
    );
    // Its program downloading first: a share of its whole, none where the whole isn't known, never past all of it.
    for (bytes, total, percent) in [
        (50, json!(200), 25.),
        (50, Value::Null, 0.),
        (300, json!(200), 100.),
    ] {
        let mut getting = json!({ "kind": "getting", "bytes": bytes });
        if !total.is_null() {
            getting["totalBytes"] = total;
        }
        app.say(&event(getting));
        assert_eq!(step(&signing), Some(Step::Getting { percent }));
    }
    let link = "https://claude.ai/oauth";
    let browser = |refused: Option<&str>| {
        Some(Step::Browser {
            link: Some(link.into()),
            paste: true,
            refused: refused.map(str::to_owned),
        })
    };
    app.say(&event(
        json!({ "kind": "browser", "link": link, "paste": true }),
    ));
    assert_eq!(step(&signing), browser(None));
    signing.paste("CODE#1");
    assert_eq!(
        *app.sign_in_acts.borrow(),
        [SignInAct::Paste("CODE#1".into())]
    );
    // Check is a terminal sign-in's: on a page's, it shows no checking.
    signing.check();
    assert_eq!(step(&signing), browser(None));
    app.say(&event(
        json!({ "kind": "refused", "message": "That code didn’t work." }),
    ));
    assert_eq!(step(&signing), browser(Some("That code didn’t work.")));
    // What changes nothing it shows leaves it as it is.
    app.say(&event(json!({ "kind": "open", "url": link })));
    assert_eq!(step(&signing), browser(Some("That code didn’t work.")));
    let code = Some(Step::Code {
        code: "ABCD-1234".into(),
        page: "https://auth.openai.com/device".into(),
    });
    app.say(&event(json!({
        "kind": "device", "code": "ABCD-1234", "page": "https://auth.openai.com/device", "minutes": 15,
    })));
    assert_eq!(step(&signing), code);
    // A refusal is a pasted code's: with no code pasted it changes nothing.
    app.say(&event(json!({ "kind": "refused", "message": "no" })));
    assert_eq!(step(&signing), code);
    app.say(&event(json!({ "kind": "agents", "agents": [
        { "id": "claude-code", "name": "Claude Code", "signedIn": true },
        { "id": "codex", "name": "Codex", "signedIn": false },
    ] })));
    assert_eq!(signing.signing_in(), None);
    let held = Some(vec!["claude-code".to_owned()]);
    assert_eq!(signing.held(BOX), held);
    // A read that doesn't say so yet leaves it held; one that does lets it go.
    signing.confirmed(&[worker(json!({}))]);
    assert_eq!(signing.held(BOX), held);
    signing.confirmed(&[worker(json!({ "signedIn": ["claude-code"] }))]);
    assert_eq!(signing.held(BOX), None);
}

#[test]
fn says_why_one_fails_at_its_start_or_later_and_cancel_ends_it_here_and_on_the_worker() {
    let on = opened();
    let app = FakeWorkers::new();
    let signing = WorkerSignIns::new(Some(app.clone()), &on.scope);
    let failed = |message: &str| {
        Some(Step::Failed {
            message: message.to_owned(),
        })
    };
    signing.start(&worker(json!({})), "codex");
    assert_eq!(app.last_asked(), "sign in althar@box:2222 codex device");
    app.sign_in.give(Err("ssh: Connection refused".into()));
    on.runtime.run();
    assert_eq!(step(&signing), failed("ssh: Connection refused"));
    signing.start(&worker(json!({})), "codex");
    app.sign_in.give(Err(String::new()));
    on.runtime.run();
    assert_eq!(step(&signing), failed("The sign-in couldn’t start."));
    signing.start(&worker(json!({})), "claude-code");
    app.say(&event(
        json!({ "kind": "failed", "message": "It couldn’t be downloaded to box." }),
    ));
    assert_eq!(step(&signing), failed("It couldn’t be downloaded to box."));
    signing.cancel();
    assert_eq!(signing.signing_in(), None);
    assert_eq!(app.sign_in_acts.borrow().last(), Some(&SignInAct::Cancel));
    // A worker set up with no SSH address has no way to sign in from here.
    signing.start(&worker(json!({ "ssh": null })), "codex");
    assert_eq!(signing.signing_in(), None);
}

#[test]
fn a_sign_in_refused_late_says_nothing_once_it_was_taken_back_or_another_is_under_way() {
    let on = opened();
    let app = FakeWorkers::new();
    let signing = WorkerSignIns::new(Some(app.clone()), &on.scope);
    signing.start(&worker(json!({})), "codex");
    signing.cancel();
    app.sign_in.give(Err("ssh: Connection refused".into()));
    on.runtime.run();
    assert_eq!(signing.signing_in(), None);
    signing.start(&worker(json!({})), "codex");
    signing.start(&worker(json!({})), "claude-code");
    app.sign_in.give(Err("ssh: Connection refused".into()));
    on.runtime.run();
    let under_way = signing.signing_in().unwrap();
    assert_eq!(
        (under_way.agent.as_str(), under_way.step),
        ("claude-code", Step::Starting)
    );
}

#[test]
fn keeps_a_sign_in_run_in_a_terminal_until_the_workers_check_finds_it_signed_in() {
    let on = opened();
    let app = FakeWorkers::new();
    let signing = WorkerSignIns::new(Some(app.clone()), &on.scope);
    // Check before any sign-in asks nothing.
    signing.check();
    assert!(app.asked.borrow().is_empty());
    signing.start(&worker(json!({})), "opencode");
    let command = "ssh -t -p 2222 althar@box 'opencode auth login'";
    let terminal = |checking, not_yet| {
        Some(Step::Terminal {
            command: command.into(),
            checking,
            not_yet,
        })
    };
    app.say(&event(json!({ "kind": "terminal", "command": command })));
    assert_eq!(step(&signing), terminal(false, false));
    // Its first check, before it is run there: not signed in, so the line stays.
    app.say(&event(json!({ "kind": "agents", "agents": [
        { "id": "opencode", "name": "OpenCode", "signedIn": false },
    ] })));
    assert_eq!(step(&signing), terminal(false, false));
    // Check shows it checking at once; not signed in yet, it says so.
    signing.check();
    assert_eq!(step(&signing), terminal(true, false));
    assert_eq!(app.last_asked(), "agents althar@box:2222");
    app.agents
        .give(Ok(vec![agent("opencode", false, json!({}))]));
    on.runtime.run();
    assert_eq!(step(&signing), terminal(false, true));
    // A check that couldn't reach it says nothing either way.
    signing.check();
    app.agents.give(Err("ssh: timed out".into()));
    on.runtime.run();
    assert_eq!(step(&signing), terminal(false, false));
    // Signed in there: the line goes, and who is signed in is held.
    signing.check();
    app.agents.give(Ok(vec![
        agent("opencode", true, json!({})),
        agent("codex", true, json!({})),
    ]));
    on.runtime.run();
    assert_eq!(signing.signing_in(), None);
    assert_eq!(
        signing.held(BOX),
        Some(vec!["opencode".to_owned(), "codex".to_owned()])
    );
}

#[test]
fn lets_a_checks_late_answer_change_nothing_once_that_sign_in_is_over_or_another_is_under_way() {
    let on = opened();
    let app = FakeWorkers::new();
    let signing = WorkerSignIns::new(Some(app.clone()), &on.scope);
    let terminal = event(json!({ "kind": "terminal", "command": "ssh -t althar@box" }));
    signing.start(&worker(json!({})), "opencode");
    app.say(&terminal);
    signing.check();
    signing.cancel();
    app.agents
        .give(Ok(vec![agent("opencode", false, json!({}))]));
    on.runtime.run();
    assert_eq!(signing.signing_in(), None);
    // Asked for OpenCode, answered once Claude Code's sign-in is under way instead: Claude Code's stays as it is.
    signing.start(&worker(json!({})), "opencode");
    app.say(&terminal);
    signing.check();
    signing.start(&worker(json!({})), "claude-code");
    app.agents
        .give(Ok(vec![agent("opencode", false, json!({}))]));
    on.runtime.run();
    let under_way = signing.signing_in().unwrap();
    assert_eq!(
        (under_way.agent.as_str(), under_way.step),
        ("claude-code", Step::Starting)
    );
}

#[test]
fn does_nothing_in_a_window_with_no_way_to_reach_workers() {
    let on = opened();
    let signing = WorkerSignIns::new(None, &on.scope);
    signing.start(&worker(json!({})), "codex");
    signing.paste("CODE");
    signing.check();
    signing.cancel();
    assert_eq!(signing.signing_in(), None);
}

/* ---- a worker taken out, or changed ---- */

fn read(on: &Opened, workers: &[WorkspaceWorker]) -> WorkspaceWorkers {
    let read: WorkspaceWorkers =
        serde_json::from_value(json!({ "enabled": true, "workers": workers })).unwrap();
    let kept = read.clone();
    (on.workspace.reads()).set::<WorkspaceWorkers>(&keys::workers().key, move |_| Some(kept));
    read
}

fn two(on: &Opened) -> WorkspaceWorkers {
    read(
        on,
        &[
            worker(json!({})),
            worker(json!({ "workerId": OTHER, "name": "other" })),
        ],
    )
}

fn answers(on: &Opened, workers: &WorkspaceWorkers) {
    let answer = serde_json::to_value(workers).unwrap();
    on.calls.answer("GetWorkers", move |_| Ok(answer.clone()));
}

fn names(workers: &WorkspaceWorkers) -> Vec<String> {
    (workers.workers.iter())
        .filter_map(|one| one.name.clone())
        .collect()
}

#[test]
fn one_taken_out_is_off_the_list_at_once_and_back_with_why_where_the_workspace_refuses() {
    let on = opened();
    let presses = WorkerPresses::new(on.workspace.clone(), &on.scope);
    let read = two(&on);
    answers(&on, &read);
    on.calls.refuse(
        "RemoveWorker",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    presses.remove(BOX);
    assert_eq!(names(&presses.over(&read)), ["other"]);
    on.runtime.run();
    assert_eq!(names(&presses.over(&read)), ["box", "other"]);
    let failed = presses.failed();
    assert_eq!((failed[0].0.as_str(), failed[0].1), (BOX, What::Removed));
    assert!(!failed[0].2.is_empty());
    // Pressed again, why goes at once; kept, an older read never brings it back, until one made since says so.
    on.calls.accept("RemoveWorker");
    let mut left = read.clone();
    left.workers.remove(0);
    answers(&on, &left);
    on.calls.hold("GetWorkers");
    presses.remove(BOX);
    assert!(presses.failed().is_empty());
    on.runtime.run();
    assert_eq!(names(&presses.over(&read)), ["other"]);
    on.calls.let_go("GetWorkers");
    on.runtime.run();
    let now = (on.workspace.reads())
        .get::<WorkspaceWorkers>(&keys::workers().key)
        .unwrap();
    assert_eq!(names(&presses.over(&now)), ["other"]);
}

#[test]
fn shows_its_projects_at_once_on_it_alone_and_takes_them_back_with_why_where_the_workspace_refuses()
{
    let on = opened();
    let presses = WorkerPresses::new(on.workspace.clone(), &on.scope);
    let read = two(&on);
    answers(&on, &read);
    on.calls.refuse(
        "SetWorkerProjects",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    presses.set_projects(BOX, Vec::new());
    let counts = |workers: WorkspaceWorkers| -> Vec<usize> {
        (workers.workers.iter())
            .map(|one| one.projects.len())
            .collect()
    };
    assert_eq!(counts(presses.over(&read)), [0, 1]);
    on.runtime.run();
    let sent = &on.calls.made_of("SetWorkerProjects")[0];
    assert_eq!(
        (&sent["workerId"], &sent["projectIds"]),
        (&json!(BOX), &json!([]))
    );
    assert_eq!(counts(presses.over(&read)), [1, 1]);
    assert_eq!(presses.failed()[0].1, What::Projects);
}

#[test]
fn holds_a_workers_number_over_older_reads_until_one_made_after_it_was_kept() {
    let on = opened();
    let presses = WorkerPresses::new(on.workspace.clone(), &on.scope);
    let read = two(&on);
    let shown = |of: &WorkspaceWorkers| {
        let at_once = presses.over(of).workers[0].at_once.clone().unwrap();
        (at_once.count, at_once.own)
    };
    on.calls.accept("SetWorkerAgentsAtOnce");
    on.calls.hold("SetWorkerAgentsAtOnce");
    on.calls.hold("GetWorkers");
    presses.set_at_once(BOX, Some(5));
    // Another chosen meanwhile: the first's answer lets nothing go.
    presses.set_at_once(BOX, Some(6));
    assert_eq!(shown(&read), (6, Some(6)));
    on.runtime.run();
    on.calls.let_go("SetWorkerAgentsAtOnce");
    on.runtime.run();
    assert_eq!(
        (shown(&read), on.calls.held("GetWorkers")),
        ((6, Some(6)), 0)
    );
    on.calls.let_go("SetWorkerAgentsAtOnce");
    on.runtime.run();
    assert_eq!(
        (shown(&read), on.calls.held("GetWorkers")),
        ((6, Some(6)), 1)
    );
    // The read made since says what the workspace has, a later choice made elsewhere too.
    let mut later = read.clone();
    let at_once = later.workers[0].at_once.as_mut().unwrap();
    (at_once.count, at_once.own) = (2, Some(2));
    answers(&on, &later);
    on.calls.let_go("GetWorkers");
    on.runtime.run();
    assert_eq!(shown(&later), (2, Some(2)));
}

#[test]
fn goes_back_to_a_workers_default_number() {
    let on = opened();
    let presses = WorkerPresses::new(on.workspace.clone(), &on.scope);
    let own = json!({ "count": 6, "own": 6, "machine": { "count": 3, "cores": 8, "memory": 16 } });
    let read = read(&on, &[worker(json!({ "atOnce": own }))]);
    on.calls.accept("SetWorkerAgentsAtOnce");
    presses.set_at_once(BOX, None);
    let at_once = presses.over(&read).workers[0].at_once.clone().unwrap();
    assert_eq!((at_once.count, at_once.own), (3, None));
}

/* ---- Check again ---- */

const FIX: &str = "sudo sh -c 'apparmor_parser -r /etc/apparmor.d/althar-worker-bwrap'";

fn blocked() -> WorkspaceWorker {
    worker(json!({ "readiness": {
        "sandbox": { "starts": false, "problem": "NoUserNamespaces", "fix": FIX }, "tools": [], "models": [],
    } }))
}

fn starting() -> WorkspaceWorker {
    worker(json!({ "readiness": { "sandbox": { "starts": true }, "tools": [], "models": [] } }))
}

fn sandbox(value: Value) -> WorkerSandbox {
    serde_json::from_value(value).unwrap()
}

#[test]
fn clears_the_problem_as_soon_as_the_check_says_the_sandbox_starts_and_lets_go_once_the_workspace_says_so()
 {
    let on = opened();
    let app = FakeWorkers::new();
    let checks = WorkerChecks::new(Some(app.clone()), &on.scope);
    checks.check(&blocked());
    assert_eq!(app.last_asked(), "check althar@box:2222");
    assert_eq!(checks.of(BOX), Some(Checked::Checking));
    // A read of the workspace that still says it fails changes nothing while it checks.
    checks.confirmed(&[blocked()]);
    assert_eq!(checks.of(BOX), Some(Checked::Checking));
    app.check.give(Ok(Some(sandbox(json!({ "starts": true })))));
    on.runtime.run();
    // Its problem is gone at once, though the workspace hasn't heard yet.
    let shown = checked_worker(&blocked(), checks.of(BOX).as_ref());
    assert_eq!(
        shown.readiness.unwrap().sandbox,
        starting().readiness.unwrap().sandbox
    );
    checks.confirmed(&[blocked()]);
    assert!(checks.of(BOX).is_some());
    checks.confirmed(&[starting()]);
    assert_eq!(checks.of(BOX), None);
}

#[test]
fn says_it_still_fails_and_why_where_it_couldnt_check() {
    let on = opened();
    let app = FakeWorkers::new();
    let checks = WorkerChecks::new(Some(app.clone()), &on.scope);
    checks.check(&blocked());
    let fails = json!({ "starts": false, "problem": "NoUserNamespaces", "fix": "sudo sh -c new" });
    app.check.give(Ok(Some(sandbox(fails))));
    on.runtime.run();
    assert!(matches!(checks.of(BOX), Some(Checked::Sandbox(_))));
    // The workspace agreeing it fails keeps the line; the press again checks again.
    checks.confirmed(&[blocked()]);
    assert!(checks.of(BOX).is_some());
    checks.check(&blocked());
    app.check.give(Err("Unreachable".into()));
    on.runtime.run();
    assert_eq!(checks.of(BOX), Some(Checked::Failed));
    // A release that doesn't say its check: the workspace's reads stand.
    checks.check(&blocked());
    app.check.give(Ok(None));
    on.runtime.run();
    assert_eq!(checks.of(BOX), Some(Checked::Unsaid));
    // A worker without an SSH address isn't checked from here.
    let mut unreachable = blocked();
    unreachable.ssh = None;
    checks.check(&unreachable);
    assert_eq!(app.asked.borrow().len(), 3);
    assert_eq!(checks.of(BOX), Some(Checked::Unsaid));
}

fn with_agents(agents: Value) -> WorkspaceWorker {
    worker(json!({ "signedIn": ["claude-code"], "readiness": {
        "sandbox": { "starts": true }, "tools": [], "models": [], "agents": agents,
    } }))
}

#[test]
fn checks_each_agent_where_its_sandbox_starts_and_takes_it_as_found_until_the_workspace_says_so() {
    let failing = with_agents(json!([
        { "providerId": "claude-code", "starts": false, "problem": "Invalid API key" },
    ]));
    let on = opened();
    let app = FakeWorkers::new();
    let checks = WorkerChecks::new(Some(app.clone()), &on.scope);
    checks.check(&failing);
    assert_eq!(app.last_asked(), "agents althar@box:2222");
    let started = json!({ "started": true });
    app.agents
        .give(Ok(vec![agent("claude-code", true, started)]));
    on.runtime.run();
    let agents = |worker: &WorkspaceWorker| {
        let shown = checked_worker(worker, checks.of(BOX).as_ref());
        (
            shown.readiness.unwrap().agents.unwrap()[0].starts,
            shown.signed_in.unwrap(),
        )
    };
    assert_eq!(agents(&failing), (true, vec!["claude-code".to_owned()]));
    checks.confirmed(std::slice::from_ref(&failing));
    assert!(checks.of(BOX).is_some());
    let starts = with_agents(json!([{ "providerId": "claude-code", "starts": true }]));
    checks.confirmed(std::slice::from_ref(&starts));
    assert_eq!(checks.of(BOX), None);
    // Signed out there: held until the workspace says so too.
    checks.check(&failing);
    app.agents
        .give(Ok(vec![agent("claude-code", false, json!({}))]));
    on.runtime.run();
    assert_eq!(agents(&failing).1, Vec::<String>::new());
    checks.confirmed(std::slice::from_ref(&failing));
    assert!(checks.of(BOX).is_some());
    let mut out = failing.clone();
    out.signed_in = Some(Vec::new());
    checks.confirmed(&[out]);
    assert_eq!(checks.of(BOX), None);
    // A release that says no agent: its note goes once the workspace says it starts after all.
    checks.check(&failing);
    app.agents.give(Ok(Vec::new()));
    on.runtime.run();
    assert_eq!(checks.of(BOX), Some(Checked::Unsaid));
    checks.confirmed(&[starts]);
    assert_eq!(checks.of(BOX), None);
}
