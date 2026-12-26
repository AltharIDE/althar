//! Adding a worker over SSH, as `apps/desktop/tests/main/workspaces/workerSetup.test.ts` tests it, with a fake computer in
//! the place of OpenSSH and the network: what is asked of the machine by the operation `ssh.sh` is given, what goes to the
//! log, and what is told to the window.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use althar_client::elsewhere::model::{
    CheckedAgent, SandboxAllowed, SetupWorkspace, WorkerPhase, WorkerReach, WorkerReachFound,
    WorkerReachResult, WorkerReachTried, WorkerSandbox, WorkerSetup, WorkerSetupAction,
    WorkerSignInEvent,
};
use althar_contract::transport::ssh::SshTarget;
use althar_shell::workspaces::release::{HostRelease, ReleaseFile, ReleaseProblem, WorkerRelease};
use althar_shell::workspaces::run::{Cancel, Ran, RunOptions};
use althar_shell::workspaces::setup::Program;
use althar_shell::workspaces::setup::steps::Event;
use althar_shell::workspaces::workers::events::reach_of;
use althar_shell::workspaces::workers::lines::{for_the_log, terminal_line, transfer_time};
use althar_shell::workspaces::workers::{
    Child, Interactive, Level, WorkerLog, WorkerSystem, Workers,
};
use serde_json::{Map, Value, json};

/// What a machine answers to an operation: the program that ran, its arguments, and how it is run.
type Answer = Box<dyn Fn(&str, &[String], RunOptions<'_>) -> Ran + Send + Sync>;

#[derive(Debug, Clone)]
struct Line {
    level: Level,
    message: String,
    fields: Map<String, Value>,
}

#[derive(Default)]
struct Lines(Mutex<Vec<Line>>);

impl Lines {
    fn all(&self) -> Vec<Line> {
        self.0.lock().unwrap().clone()
    }
    fn find(&self, message: &str) -> Option<Line> {
        self.all().into_iter().find(|line| line.message == message)
    }
    fn json(&self) -> String {
        self.all()
            .iter()
            .map(|line| format!("{}{}", line.message, Value::Object(line.fields.clone())))
            .collect()
    }
}

impl WorkerLog for Lines {
    fn log(&self, level: Level, message: &str, fields: Vec<(&'static str, Value)>) {
        self.0.lock().unwrap().push(Line {
            level,
            message: message.to_owned(),
            fields: fields
                .into_iter()
                .filter(|(_, value)| !value.is_null())
                .map(|(key, value)| (key.to_owned(), value))
                .collect(),
        });
    }
}

/// A worker's machine, by the operation ssh.sh is given.
struct Machine {
    answer: Answer,
    asked: Mutex<Vec<String>>,
    commands: Mutex<Vec<String>>,
    release: Mutex<Result<HostRelease, ReleaseProblem>>,
    fetched: Mutex<Vec<HostRelease>>,
    /// What was added to `known_hosts`, or why nothing can be.
    known: Mutex<Result<String, String>>,
}

fn operation_of(program: Program, args: &[String]) -> String {
    if program != Program::Ssh {
        return program.name().to_owned();
    }
    let last = args.last().map(String::as_str).unwrap_or("");
    last.strip_prefix("sh -s -- '")
        .and_then(|rest| rest.split('\'').next())
        .filter(|name| {
            !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
        })
        .unwrap_or("resolve")
        .to_owned()
}

impl WorkerSystem for Machine {
    fn run(&self, program: Program, args: &[String], options: RunOptions<'_>) -> Ran {
        let operation = operation_of(program, args);
        self.asked.lock().unwrap().push(operation.clone());
        self.commands
            .lock()
            .unwrap()
            .push(args.last().cloned().unwrap_or_default());
        (self.answer)(&operation, args, options)
    }
    fn release(&self, _arch: &str, _cancel: &Cancel) -> Result<HostRelease, ReleaseProblem> {
        self.release.lock().unwrap().clone()
    }
    fn fetch_archive(
        &self,
        release: &HostRelease,
        _to: &Path,
        _progress: &mut dyn FnMut(u64),
        _cancel: &Cancel,
    ) -> Result<(), String> {
        self.fetched.lock().unwrap().push(release.clone());
        Ok(())
    }
    fn read_file(&self, _path: &Path) -> Option<String> {
        None
    }
    fn append_file(&self, _path: &Path, text: &str) -> Result<(), String> {
        (self.known.lock().unwrap().as_mut())
            .map(|known| known.push_str(text))
            .map_err(|why| why.clone())
    }
    fn scratch(&self) -> Result<PathBuf, String> {
        Ok(PathBuf::from("/scratch"))
    }
    fn remove_scratch(&self, _path: &Path) {}
    fn user_home(&self) -> PathBuf {
        PathBuf::from("/home/me")
    }
}

fn ran(code: i32, stdout: &str, stderr: &str) -> Ran {
    Ran {
        code: Some(code),
        stdout: stdout.to_owned(),
        stderr: stderr.to_owned(),
        timed_out: false,
    }
}

fn event(step: &str, state: &str, more: Value) -> String {
    let mut map = json!({ "protocol": 1, "step": step, "state": state });
    if let (Some(map), Value::Object(more)) = (map.as_object_mut(), more) {
        map.extend(more);
    }
    map.to_string()
}

fn joined(events: &[String]) -> String {
    events.join("\n")
}

/// A machine that answers by the operation, with what each says as `answers`.
fn machine(answers: Vec<(&'static str, Ran)>) -> Arc<Machine> {
    let answers: HashMap<&'static str, Ran> = answers.into_iter().collect();
    with(Box::new(move |operation, _, _| {
        answers
            .get(operation)
            .cloned()
            .unwrap_or_else(|| ran(0, "", ""))
    }))
}

fn with(answer: Answer) -> Arc<Machine> {
    Arc::new(Machine {
        answer,
        asked: Mutex::default(),
        commands: Mutex::default(),
        release: Mutex::new(Err(ReleaseProblem::NoRelease)),
        fetched: Mutex::default(),
        known: Mutex::new(Ok(String::new())),
    })
}

fn release_of(version: &str, bytes: u64, base: Option<ReleaseFile>) -> HostRelease {
    HostRelease {
        envelope: vec![1],
        key: "KEY".to_owned(),
        version: version.to_owned(),
        api_version: 1,
        storage: "c".repeat(64),
        url: "https://x.test/a.tar.gz".to_owned(),
        sha256: "a".repeat(64),
        bytes,
        unpacked_bytes: 1,
        base,
    }
}

/// An interactive OpenSSH that is never started.
struct NoInteractive;

impl Interactive for NoInteractive {
    fn spawn(
        &self,
        _args: &[String],
        _on_stdout: Box<dyn FnMut(&str) + Send>,
        _on_stderr: Box<dyn FnMut(&str) + Send>,
        _on_exit: Box<dyn FnOnce(Option<i32>) + Send>,
    ) -> Result<Box<dyn Child>, String> {
        Err("not here".to_owned())
    }
}

type Told = Arc<Mutex<Vec<Option<WorkerSetup>>>>;
type Asks = Arc<Mutex<Vec<bool>>>;

struct Setups {
    workers: Workers,
    told: Told,
    lines: Arc<Lines>,
    asks: Asks,
}

fn ready(version: &str) -> WorkerRelease {
    WorkerRelease::Ready {
        version: version.to_owned(),
        base: "https://x.test".to_owned(),
    }
}

fn setups_with(
    machine: &Arc<Machine>,
    interactive: Arc<dyn Interactive>,
    said: Arc<dyn Fn(WorkerSignInEvent) + Send + Sync>,
    release: WorkerRelease,
) -> Setups {
    let told = Told::default();
    let lines = Arc::new(Lines::default());
    let asks = Asks::default();
    let (kept, asked_for, answer) = (told.clone(), asks.clone(), release);
    let workers = Workers::new(
        machine.clone(),
        interactive,
        Arc::new(move |setup| kept.lock().unwrap().push(setup.cloned())),
        said,
        lines.clone(),
        Arc::new(move |fresh, _| {
            asked_for.lock().unwrap().push(fresh);
            Ok(answer.clone())
        }),
    );
    Setups {
        workers,
        told,
        lines,
        asks,
    }
}

fn setups(machine: &Arc<Machine>, release: WorkerRelease) -> Setups {
    setups_with(machine, Arc::new(NoInteractive), Arc::new(|_| {}), release)
}

impl Setups {
    fn last(&self) -> Option<WorkerSetup> {
        self.told.lock().unwrap().last().cloned().flatten()
    }
    fn phase(&self) -> Option<WorkerPhase> {
        self.last().map(|setup| setup.phase)
    }
    fn start(&self) {
        self.workers
            .start(
                SshTarget {
                    target: "build@box".to_owned(),
                    ..SshTarget::default()
                },
                true,
                SetupWorkspace {
                    id: "ws_1".to_owned(),
                    name: "This Mac".to_owned(),
                },
            )
            .unwrap();
    }
}

fn wait_for(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !condition() {
        assert!(Instant::now() < deadline, "waited for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn grant() -> Value {
    json!({
        "workspaceId": format!("home_{}", "1".repeat(32)),
        "workerId": format!("wrk_{}", "7".repeat(32)),
        "authority": "CA",
        "certificate": "CERT",
    })
}

fn probe_ok() -> String {
    joined(&[
        event("reach", "done", json!({})),
        event(
            "look",
            "done",
            json!({ "arch": "x64", "freeKiB": 65_000_000, "linger": true }),
        ),
    ])
}

#[test]
fn stops_before_the_machine_is_touched_where_no_release_can_add_a_worker_and_says_why_in_main_log()
{
    let machine = machine(vec![]);
    let one = setups(
        &machine,
        WorkerRelease::None {
            newest: Some("0.1.0".to_owned()),
            why: "host-v0.1.0 publishes no althar-worker.sh".to_owned(),
        },
    );
    one.start();
    wait_for("failed", || one.phase() == Some(WorkerPhase::Failed));
    let setup = one.last().unwrap();
    assert_eq!(setup.at, 0);
    let problem = setup.problem.unwrap();
    assert_eq!(problem.code, "NoWorkerRelease");
    assert_eq!(problem.said.as_deref(), Some("0.1.0"));
    assert!(machine.asked.lock().unwrap().is_empty());
    let line = one
        .lines
        .find("Adding a worker: no release can add one")
        .unwrap();
    assert_eq!(line.level, Level::Error);
    assert_eq!(line.fields["newest"], "0.1.0");
    // Try again asks afresh.
    one.workers.act(WorkerSetupAction::Again).unwrap();
    wait_for("asked afresh", || {
        one.asks.lock().unwrap().last() == Some(&true)
    });
}

#[test]
fn keeps_what_ssh_said_where_a_step_failed_in_main_log_with_no_secret_in_it() {
    let stderr = [
        "debug1: Connecting to box [10.0.0.9] port 22.",
        "token althar-worker1.eyJob21lSWQiOiJob21lXzAxMjM0NTY3ODkwMTIzNDU2Nzg5MDEyIn0.c2ln and a grant eyJob21lSWQiOiJob21lXzAxMjM0NTY3ODkwMTIzNDU2Nzg5MDEyIn0",
        "ssh: connect to host box port 22: Connection refused",
    ]
    .join("\n");
    let machine = machine(vec![("probe", ran(255, "", &stderr))]);
    let one = setups(&machine, ready("0.2.0"));
    one.start();
    wait_for("failed", || one.phase() == Some(WorkerPhase::Failed));
    let setup = one.last().unwrap();
    assert_eq!(setup.at, 0);
    assert_eq!(setup.problem.unwrap().code, "Unreachable");
    let call = one.lines.find("Worker SSH call ended badly").unwrap();
    assert_eq!(call.fields["operation"], "probe");
    assert_eq!(call.fields["target"], "build@box");
    assert_eq!(call.fields["exit"], 255);
    assert!(
        call.fields["stderr"]
            .as_str()
            .unwrap()
            .contains("Connection refused")
    );
    let stopped = one.lines.find("Adding a worker stopped").unwrap();
    assert_eq!(stopped.fields["step"], "reach");
    assert_eq!(stopped.fields["code"], "Unreachable");
    let written = one.lines.json();
    assert!(!written.contains("eyJob21lSWQiOiJob21lXzAxMjM0NTY3ODkwMTIzNDU2Nzg5MDEyIn0"));
    assert!(written.contains("althar-worker1.…"));
}

#[test]
fn says_a_host_key_that_cant_be_kept_rather_than_going_on_for_ever() {
    let machine = machine(vec![
        ("probe", ran(255, "", "Host key verification failed.")),
        ("ssh-keyscan", ran(0, "box ssh-ed25519 QUJD\n", "")),
    ]);
    *machine.known.lock().unwrap() = Err("Permission denied".to_owned());
    let one = setups(&machine, ready("0.2.0"));
    one.start();
    wait_for("the key", || one.phase() == Some(WorkerPhase::Trust));
    one.workers.act(WorkerSetupAction::Trust).unwrap();
    wait_for("failed", || one.phase() == Some(WorkerPhase::Failed));
    let problem = one.last().unwrap().problem.unwrap();
    assert_eq!(problem.code, "KnownHostsUnwritable");
    assert!(problem.said.unwrap().contains("Permission denied"));

    // One that can be kept is added, and nothing there is written anew.
    *machine.known.lock().unwrap() = Ok(String::new());
    one.start();
    wait_for("the key", || one.phase() == Some(WorkerPhase::Trust));
    one.workers.act(WorkerSetupAction::Trust).unwrap();
    wait_for("kept", || {
        machine.known.lock().unwrap().as_deref() == Ok("box ssh-ed25519 QUJD\n")
    });
    one.workers.stop();
}

#[test]
fn logs_each_step_of_a_run_that_goes_through_and_nothing_of_the_grant_it_hands_the_worker() {
    let machine = machine(vec![
        (
            "probe",
            ran(
                0,
                &joined(&[
                    event("reach", "done", json!({})),
                    event(
                        "look",
                        "done",
                        json!({ "arch": "arm64", "freeKiB": 65_000_000, "linger": true }),
                    ),
                ]),
                "",
            ),
        ),
        (
            "worker-install",
            ran(
                0,
                &event("key", "done", json!({ "publicKey": "PUBLIC" })),
                "",
            ),
        ),
        (
            "worker-enroll",
            ran(0, &event("start", "done", json!({ "agents": [] })), ""),
        ),
    ]);
    *machine.release.lock().unwrap() = Ok(release_of("0.2.0", 1, None));
    let one = setups(&machine, ready("0.2.0"));
    one.start();
    wait_for("enroll", || one.phase() == Some(WorkerPhase::Enroll));
    one.workers
        .act(WorkerSetupAction::Enroll { grant: grant() })
        .unwrap();
    wait_for("done", || one.phase() == Some(WorkerPhase::Done));
    let steps: Vec<Value> = one
        .lines
        .all()
        .iter()
        .filter(|line| line.message == "Adding a worker: step")
        .map(|line| line.fields["step"].clone())
        .collect();
    assert_eq!(steps, ["look", "get", "enroll", "start", "done"]);
    assert!(
        one.lines
            .all()
            .iter()
            .any(|line| line.message == "Adding a worker: started")
    );
    assert!(!one.lines.all().iter().any(|line| line.level != Level::Info));
    let written = one.lines.json();
    assert!(!written.contains("CERT"));
    use base64::Engine as _;
    assert!(
        !written.contains(
            &base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(grant().to_string())
        )
    );
}

type OnStdout = Box<dyn FnMut(&str) + Send>;
type OnExit = Box<dyn FnOnce(Option<i32>) + Send>;
type Installs = Arc<Mutex<Vec<(Vec<String>, Duration)>>>;

/// A connection that ssh keeps open, as the sign-in's test has it: what it was given to say, and what was written to it.
struct Fake {
    stdout: Mutex<Option<OnStdout>>,
    exit: Mutex<Option<OnExit>>,
    written: Arc<Mutex<Vec<String>>>,
    killed: Arc<Mutex<u32>>,
}

struct FakeChild {
    written: Arc<Mutex<Vec<String>>>,
    killed: Arc<Mutex<u32>>,
}

impl Child for FakeChild {
    fn write(&self, line: &str) {
        self.written.lock().unwrap().push(line.to_owned());
    }
    fn kill(&self) {
        *self.killed.lock().unwrap() += 1;
    }
}

struct Held(Arc<Fake>);

impl Interactive for Held {
    fn spawn(
        &self,
        _args: &[String],
        on_stdout: Box<dyn FnMut(&str) + Send>,
        _on_stderr: Box<dyn FnMut(&str) + Send>,
        on_exit: Box<dyn FnOnce(Option<i32>) + Send>,
    ) -> Result<Box<dyn Child>, String> {
        *self.0.stdout.lock().unwrap() = Some(on_stdout);
        *self.0.exit.lock().unwrap() = Some(on_exit);
        Ok(Box::new(FakeChild {
            written: self.0.written.clone(),
            killed: self.0.killed.clone(),
        }))
    }
}

#[test]
fn logs_a_sign_ins_failure_with_its_words_and_its_other_steps_by_kind_only() {
    let machine = machine(vec![]);
    let child = Arc::new(Fake {
        stdout: Mutex::default(),
        exit: Mutex::default(),
        written: Arc::default(),
        killed: Arc::default(),
    });
    let said: Arc<Mutex<Vec<WorkerSignInEvent>>> = Arc::default();
    let heard = said.clone();
    let one = setups_with(
        &machine,
        Arc::new(Held(child.clone())),
        Arc::new(move |event| heard.lock().unwrap().push(event)),
        ready("0.2.0"),
    );
    one.workers.sign_in("build@box", "codex", "device").unwrap();
    let sign = |more: Value| {
        let mut line = json!({ "protocol": 1, "step": "sign-in" });
        line.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        format!("{line}\n")
    };
    let mut stdout = child.stdout.lock().unwrap().take().unwrap();
    stdout(&sign(
        json!({ "kind": "device", "code": "WXYZ-1234", "page": "https://x.test/device", "minutes": 15 }),
    ));
    stdout(&sign(
        json!({ "kind": "refused", "message": "Pasted ABCD-9876 was wrong" }),
    ));
    stdout(&sign(
        json!({ "kind": "failed", "message": "The provider stopped answering." }),
    ));
    assert_eq!(said.lock().unwrap().len(), 3);
    let failed = one.lines.find("Worker sign-in failed").unwrap();
    assert_eq!(failed.level, Level::Warn);
    assert_eq!(failed.fields["message"], "The provider stopped answering.");
    let written = one.lines.json();
    assert!(written.contains("\"kind\":\"device\""));
    assert!(!written.contains("WXYZ-1234"));
    assert!(!written.contains("ABCD-9876"));
    let exit = child.exit.lock().unwrap().take().unwrap();
    exit(Some(255));
    one.workers.stop();
}

#[test]
fn leaves_codes_grants_and_keys_out_of_what_it_logs_and_keeps_the_last_lines() {
    assert_eq!(
        for_the_log(&format!("a\n\nb {}==\nc", "A".repeat(64)), 2),
        "b …\nc"
    );
    assert_eq!(
        for_the_log("join althar-worker1.abc.def", 20),
        "join althar-worker1.…"
    );
}

#[test]
fn ends_with_the_workers_check_stays_at_it_where_its_sandbox_cant_start_and_says_when_sudo_couldnt_allow_it()
 {
    let fix = "sudo sh -c 'apparmor_parser -r /etc/apparmor.d/althar-worker-bwrap'";
    let blocked = event(
        "check",
        "done",
        json!({
            "sandbox": { "starts": false, "problem": "NoUserNamespaces", "fix": fix },
            "tools": [],
            "agents": [{ "id": "codex", "name": "Codex", "signedIn": false, "models": 0 }],
        }),
    );
    let machine = machine(vec![
        ("probe", ran(0, &probe_ok(), "")),
        (
            "worker-install",
            ran(
                0,
                &event("key", "done", json!({ "publicKey": "PUBLIC" })),
                "",
            ),
        ),
        (
            "worker-enroll",
            ran(
                0,
                &joined(&[
                    event("start", "done", json!({ "agents": [] })),
                    event("check", "started", json!({})),
                    blocked.clone(),
                ]),
                "",
            ),
        ),
        (
            "worker-sandbox",
            ran(
                1,
                &joined(&[
                    blocked,
                    event(
                        "sandbox",
                        "failed",
                        json!({ "code": "NeedsAdministrator", "message": "This login can’t use sudo without a password here." }),
                    ),
                ]),
                "",
            ),
        ),
    ]);
    *machine.release.lock().unwrap() = Ok(release_of("0.3.0", 1, None));
    let one = setups(&machine, ready("0.3.0"));
    one.start();
    wait_for("enroll", || one.phase() == Some(WorkerPhase::Enroll));
    one.workers
        .act(WorkerSetupAction::Enroll {
            grant: json!({ "workspaceId": format!("home_{}", "1".repeat(32)), "workerId": format!("wrk_{}", "7".repeat(32)) }),
        })
        .unwrap();
    wait_for("done", || one.phase() == Some(WorkerPhase::Done));
    // Added, at its check: what stops a task there, with the command that lets it.
    let setup = one.last().unwrap();
    assert_eq!(setup.at, 5);
    match setup.check.unwrap().sandbox {
        WorkerSandbox::Fails {
            problem, fix: said, ..
        } => {
            assert_eq!(problem, "NoUserNamespaces");
            assert_eq!(said.as_deref(), Some(fix));
        }
        other => panic!("{other:?}"),
    }
    one.workers.act(WorkerSetupAction::Sandbox).unwrap();
    wait_for("allowed", || {
        one.last()
            .and_then(|setup| setup.check)
            .is_some_and(|check| check.allowed == Some(SandboxAllowed::NeedsAdministrator))
    });
    let setup = one.last().unwrap();
    assert_eq!(setup.phase, WorkerPhase::Done);
    assert_eq!(setup.at, 5);
    assert_eq!(setup.checking, Some(false));
    assert!(
        machine
            .asked
            .lock()
            .unwrap()
            .contains(&"worker-sandbox".to_owned())
    );
}

/// Adding a worker from a release in parts, its first install answered as `first` says: what each install was asked, and its
/// deadline.
struct Parts {
    installs: Installs,
    told: Told,
    machine: Arc<Machine>,
}

fn adding_in_parts(first: Ran) -> Parts {
    let installs = Installs::default();
    let seen = installs.clone();
    let machine = with(Box::new(move |operation, args, options| match operation {
        "probe" => ran(0, &probe_ok(), ""),
        "worker-prepare-upload" => ran(
            0,
            &event(
                "get",
                "started",
                json!({ "uploadId": "abcdefgh", "uploadPath": "/u/archive.partial" }),
            ),
            "",
        ),
        "worker-install" => {
            let mut seen = seen.lock().unwrap();
            let words: Vec<String> = args
                .last()
                .map(|command| {
                    command
                        .split(' ')
                        .map(|one| one.trim_matches('\'').to_owned())
                        .collect()
                })
                .unwrap_or_default();
            seen.push((words[4..9].to_vec(), options.timeout));
            if seen.len() == 1 {
                first.clone()
            } else {
                ran(
                    0,
                    &event("key", "done", json!({ "publicKey": "PUBLIC" })),
                    "",
                )
            }
        }
        _ => ran(0, "", ""),
    }));
    *machine.release.lock().unwrap() = Ok(HostRelease {
        url: "https://x.test/whole.tar.gz".to_owned(),
        sha256: "a".repeat(64),
        bytes: 400_000_000,
        unpacked_bytes: 1_000_000_000,
        ..release_of(
            "0.3.1",
            400_000_000,
            Some(ReleaseFile {
                url: "https://x.test/base.tar.gz".to_owned(),
                sha256: "e".repeat(64),
                bytes: 60_000_000,
                unpacked_bytes: 200_000_000,
            }),
        )
    });
    let one = setups(&machine, ready("0.3.1"));
    one.start();
    wait_for("enroll or failed", || {
        matches!(one.phase(), Some(WorkerPhase::Enroll | WorkerPhase::Failed))
    });
    Parts {
        installs,
        told: one.told.clone(),
        machine,
    }
}

impl Parts {
    fn last(&self) -> WorkerSetup {
        self.told.lock().unwrap().last().cloned().flatten().unwrap()
    }
    fn operations(&self) -> Vec<String> {
        self.installs
            .lock()
            .unwrap()
            .iter()
            .map(|(args, _)| args[0].clone())
            .collect()
    }
}

#[test]
fn downloads_a_release_in_parts_on_the_machine_by_its_base_and_sends_the_whole_one_where_the_machine_cant_download()
 {
    let parts = adding_in_parts(ran(
        1,
        &event("get", "failed", json!({ "code": "CannotDownload" })),
        "",
    ));
    let installs = parts.installs.lock().unwrap().clone();
    // On the machine, the base, with the time it takes; sent from here, the whole release, which needs nothing more.
    assert_eq!(
        installs[0].0,
        [
            "download",
            &"e".repeat(64),
            "60000000",
            "200000000",
            "https://x.test/base.tar.gz"
        ]
    );
    assert_eq!(installs[0].1, transfer_time(60_000_000));
    assert!(transfer_time(400_000_000) > Duration::from_secs(60 * 60));
    assert_eq!(
        installs[1].0,
        [
            "upload",
            &"a".repeat(64),
            "400000000",
            "1000000000",
            "abcdefgh"
        ]
    );
    let fetched = parts.machine.fetched.lock().unwrap();
    assert_eq!(fetched[0].url, "https://x.test/whole.tar.gz");
    assert_eq!(fetched[0].sha256, "a".repeat(64));
}

#[test]
fn sends_the_whole_release_where_downloading_on_the_machine_outran_its_time_and_stops_at_get_where_a_part_wont_fit()
 {
    // Stopped at its deadline: OpenSSH exits 255 when stopped, as for a connection that failed; no word from the machine.
    let slow = adding_in_parts(Ran {
        code: Some(255),
        timed_out: true,
        ..Ran::default()
    });
    assert_eq!(slow.operations(), ["download", "upload"]);
    assert_eq!(slow.last().phase, WorkerPhase::Enroll);
    // A connection that failed is still that.
    let gone = adding_in_parts(ran(
        255,
        "",
        "ssh: connect to host box port 22: Connection refused",
    ));
    assert_eq!(gone.installs.lock().unwrap().len(), 1);
    assert_eq!(gone.last().phase, WorkerPhase::Failed);
    assert_eq!(gone.last().problem.unwrap().code, "Unreachable");
    let full = adding_in_parts(ran(
        1,
        &event("get", "failed", json!({ "code": "NotEnoughDisk" })),
        "",
    ));
    assert_eq!(full.installs.lock().unwrap().len(), 1);
    assert_eq!(full.last().phase, WorkerPhase::Failed);
    assert_eq!(full.last().at, 2);
    assert_eq!(full.last().problem.unwrap().code, "NotEnoughDisk");
}

#[test]
fn gives_an_agents_own_sign_in_as_the_line_that_runs_it_on_the_worker_over_its_ssh_address_its_port_where_it_has_one()
 {
    assert_eq!(
        terminal_line("althar@build-box", "opencode auth login --standalone"),
        "ssh -t althar@build-box 'opencode auth login --standalone'"
    );
    assert_eq!(
        terminal_line("me@10.0.0.9:2222", "copilot login --host 'x'"),
        "ssh -t -p 2222 me@10.0.0.9 'copilot login --host '\\''x'\\'''"
    );
}

#[test]
fn checks_a_workers_sign_ins_by_its_whole_check_so_one_signed_in_in_a_terminal_is_started_and_its_models_said_first_and_why_one_didnt_start()
 {
    let agents = json!([
        { "id": "junie", "name": "Junie", "signedIn": true, "started": true, "models": 3 },
        { "id": "qwen-code", "name": "Qwen Code", "signedIn": false, "started": false, "message": "It didn’t start.", "models": 0 },
    ]);
    let machine = machine(vec![(
        "worker-check",
        ran(
            0,
            &joined(&[
                event("check", "started", json!({})),
                event(
                    "check",
                    "done",
                    json!({ "sandbox": { "starts": true }, "agents": agents }),
                ),
            ]),
            "",
        ),
    )]);
    let one = setups(&machine, ready("0.2.0"));
    assert_eq!(
        one.workers.agents("build@box").unwrap(),
        vec![
            CheckedAgent {
                id: "junie".into(),
                name: "Junie".into(),
                signed_in: true,
                started: Some(true),
                message: None
            },
            CheckedAgent {
                id: "qwen-code".into(),
                name: "Qwen Code".into(),
                signed_in: false,
                started: Some(false),
                message: Some("It didn’t start.".into())
            },
        ]
    );
    let asked = machine.asked.lock().unwrap();
    assert!(asked.contains(&"worker-check".to_owned()));
    assert!(!asked.contains(&"worker-agents".to_owned()));
}

#[test]
fn says_a_workers_sandbox_for_check_again_as_soon_as_its_check_sees_it_while_its_agents_still_start_there()
 {
    let fix = "sudo sh -c 'apparmor_parser -r /etc/apparmor.d/althar-worker-bwrap'";
    // The check says its sandbox, then waits on an agent that hasn't started: the answer comes before the command ends.
    let (finish, finished) = mpsc::channel::<()>();
    let finished = Mutex::new(finished);
    let running = with(Box::new(move |_, _, mut options| {
        if let Some(line) = options.line.as_mut() {
            line(&event("check", "started", json!({})));
            line(&event(
                "sandbox",
                "seen",
                json!({ "sandbox": { "starts": true } }),
            ));
        }
        let _ = finished
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(10));
        ran(0, "", "")
    }));
    let one = setups(&running, ready("0.2.0"));
    assert_eq!(
        one.workers.check("build@box").unwrap(),
        Some(WorkerSandbox::Starts {
            starts: althar_client::elsewhere::model::True
        })
    );
    finish.send(()).unwrap();
    // A release from before it said its sandbox early: its check's end says it.
    let done = machine(vec![(
        "worker-check",
        ran(
            0,
            &joined(&[
                event("check", "started", json!({})),
                event(
                    "check",
                    "done",
                    json!({ "sandbox": { "starts": false, "problem": "NoUserNamespaces", "fix": fix }, "agents": [] }),
                ),
            ]),
            "",
        ),
    )]);
    assert_eq!(
        setups(&done, ready("0.2.0"))
            .workers
            .check("build@box")
            .unwrap(),
        Some(WorkerSandbox::Fails {
            starts: althar_client::elsewhere::model::False,
            problem: "NoUserNamespaces".to_owned(),
            fix: Some(fix.to_owned())
        })
    );
    // One that says nothing of its check: none where it ended well, a failure where it didn't.
    let older = machine(vec![(
        "worker-check",
        ran(0, &event("check", "started", json!({})), ""),
    )]);
    assert_eq!(
        setups(&older, ready("0.2.0"))
            .workers
            .check("build@box")
            .unwrap(),
        None
    );
    let broken = machine(vec![("worker-check", ran(1, "", ""))]);
    let one = setups(&broken, ready("0.2.0"));
    assert!(one.workers.check("build@box").is_err());
    let line = one
        .lines
        .find("A worker’s check said nothing of its sandbox")
        .unwrap();
    assert_eq!(line.level, Level::Warn);
}

fn event_of(value: Value) -> Event {
    Event(value.as_object().unwrap().clone())
}

#[test]
fn reads_what_a_worker_found_of_its_way_back_keeping_only_what_the_window_shows() {
    assert_eq!(
        reach_of(Some(&event_of(json!({
            "step": "reach",
            "state": "done",
            "tried": [
                { "address": "192.168.1.24:6770", "result": "no-answer" },
                { "address": "100.88.12.7:6770", "result": "sideways" },
                { "address": 42, "result": "answered" },
            ],
            "own": { "addresses": ["10.0.4.17", 7], "tailscale": true },
        })))),
        Some(WorkerReach {
            tried: vec![WorkerReachTried {
                address: "192.168.1.24:6770".to_owned(),
                result: WorkerReachResult::NoAnswer,
                detail: None
            }],
            own: althar_client::elsewhere::model::WorkerOwnNetwork {
                addresses: vec!["10.0.4.17".to_owned()],
                tailscale: true
            }
        })
    );
    assert_eq!(
        reach_of(Some(&event_of(json!({ "step": "reach", "state": "done" })))),
        None
    );
    assert_eq!(reach_of(None), None);
}

fn found() -> Value {
    json!({
        "tried": [{ "address": "192.168.1.24:6770", "result": "no-answer" }],
        "own": { "addresses": ["10.0.4.17"], "tailscale": false },
    })
}

fn found_reach() -> WorkerReachFound {
    WorkerReachFound::Reach {
        reach: serde_json::from_value(found()).unwrap(),
    }
}

#[test]
fn asks_a_worker_over_ssh_whether_it_reaches_its_workspace_what_it_found_that_an_older_one_cant_say_or_that_ssh_cant_reach_it()
 {
    let worker_id = format!("wrk_{}", "7".repeat(32));
    let reached = machine(vec![(
        "worker-reach",
        ran(0, &event("reach", "done", found()), ""),
    )]);
    let one = setups(&reached, ready("0.2.0"));
    assert_eq!(
        one.workers
            .reach("build@box", &worker_id, &["100.88.12.7:6770".to_owned()])
            .unwrap(),
        found_reach()
    );
    assert_eq!(*reached.asked.lock().unwrap(), ["worker-reach"]);
    // The worker it asks about, then the workspace's addresses now, go to the worker with it.
    assert_eq!(
        reached.commands.lock().unwrap().last().unwrap(),
        &format!("sh -s -- 'worker-reach' '{worker_id}' '100.88.12.7:6770'")
    );
    // Enrolled as another worker now: nothing there is this one's.
    let elsewhere = machine(vec![(
        "worker-reach",
        ran(
            1,
            &event(
                "reach",
                "failed",
                json!({ "code": "OtherEnrollment", "message": "Another worker." }),
            ),
            "",
        ),
    )]);
    assert_eq!(
        setups(&elsewhere, ready("0.2.0"))
            .workers
            .reach("build@box", &worker_id, &[])
            .unwrap(),
        WorkerReachFound::Elsewhere
    );
    let line = one.lines.find("A worker’s way back").unwrap();
    assert_eq!(line.fields["tried"], "192.168.1.24:6770 no-answer");
    // A release from before it had the command answers that it doesn't know it.
    let older = machine(vec![(
        "worker-reach",
        ran(
            64,
            &event(
                "worker",
                "failed",
                json!({ "code": "InvalidRequest", "message": "Unknown worker command." }),
            ),
            "",
        ),
    )]);
    assert_eq!(
        setups(&older, ready("0.2.0"))
            .workers
            .reach("build@box", &worker_id, &[])
            .unwrap(),
        WorkerReachFound::Unknown
    );
    let off = machine(vec![(
        "worker-reach",
        ran(
            255,
            "",
            "ssh: connect to host box port 22: Operation timed out",
        ),
    )]);
    assert_eq!(
        setups(&off, ready("0.2.0"))
            .workers
            .reach("build@box", &worker_id, &[])
            .unwrap(),
        WorkerReachFound::Off
    );
}

#[test]
fn asks_a_worker_it_added_that_hasnt_connected_whether_it_reaches_its_workspace_keeping_it_added() {
    let machine = machine(vec![
        ("probe", ran(0, &probe_ok(), "")),
        (
            "worker-install",
            ran(
                0,
                &event("key", "done", json!({ "publicKey": "PUBLIC" })),
                "",
            ),
        ),
        (
            "worker-enroll",
            ran(
                0,
                &joined(&[
                    event("start", "done", json!({ "agents": [] })),
                    event(
                        "check",
                        "done",
                        json!({ "sandbox": { "starts": true }, "agents": [] }),
                    ),
                ]),
                "",
            ),
        ),
        ("worker-reach", ran(0, &event("reach", "done", found()), "")),
    ]);
    *machine.release.lock().unwrap() = Ok(release_of("0.3.0", 1, None));
    let one = setups(&machine, ready("0.3.0"));
    // Asking before it is added does nothing.
    one.workers
        .act(WorkerSetupAction::Reach { addresses: None })
        .unwrap();
    one.start();
    wait_for("enroll", || one.phase() == Some(WorkerPhase::Enroll));
    one.workers
        .act(WorkerSetupAction::Reach { addresses: None })
        .unwrap();
    assert!(
        !machine
            .asked
            .lock()
            .unwrap()
            .contains(&"worker-reach".to_owned())
    );
    one.workers
        .act(WorkerSetupAction::Enroll {
            grant: json!({ "workspaceId": format!("home_{}", "1".repeat(32)), "workerId": format!("wrk_{}", "7".repeat(32)) }),
        })
        .unwrap();
    wait_for("done at 6", || {
        one.last()
            .is_some_and(|setup| setup.phase == WorkerPhase::Done && setup.at == 6)
    });
    one.workers
        .act(WorkerSetupAction::Reach { addresses: None })
        .unwrap();
    wait_for("its way back", || {
        one.last().is_some_and(|setup| {
            setup.phase == WorkerPhase::Done
                && setup.at == 6
                && setup.reaching == Some(false)
                && setup.reach == Some(found_reach())
        })
    });
    assert!(one.told.lock().unwrap().iter().any(|setup| {
        setup
            .as_ref()
            .is_some_and(|setup| setup.reaching == Some(true))
    }));
}
