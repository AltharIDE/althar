//! A fake computer for a setup's tests, as the TS tests build theirs (`server` in `workspaceSetup.test.ts`, `distro` in
//! `wslSetup.test.ts`): each program answers as a server or a distro would, by what it is asked, and the fake keeps what
//! was asked, what was written and what was kept running, for the test to read.
//!
//! What is asked is told by its operation: for OpenSSH, the one `ssh.sh` is given (`probe`, `status`, `install`…), `resolve`
//! for `ssh -G`, or the program's own name (`ssh-keyscan`, `ssh-add`, `sftp`); for wsl.exe, the login, a script's
//! operation (as root or not), a copy, a restart. A list of answers is used up as it is asked, the last one standing.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use althar_client::elsewhere::model::{SetupPhase, WorkspaceSetup};
use althar_contract::API_VERSION;
use althar_contract::transport::ssh::SshTarget;
use regex::Regex;
use serde_json::{Map, Value, json};

use super::system::{Program, SetupSystem};
use super::{Setups, steps};
use crate::workspaces::release::{HostRelease, ReleaseProblem};
use crate::workspaces::run::{Cancel, Ran, RunOptions};

pub const HOME: &str = "home_22222222222222222222222222222222";
pub const DEVICE: &str = "dev_33333333333333333333333333333333";

/// What a program answers: given its arguments and how it was run.
pub type Answer = Arc<dyn Fn(&[String], &RunOptions<'_>) -> Ran + Send + Sync>;

/// A fixed answer.
pub fn said(code: i32, stdout: &str, stderr: &str) -> Answer {
    let ran = Ran {
        code: Some(code),
        stdout: stdout.to_owned(),
        stderr: stderr.to_owned(),
        timed_out: false,
    };
    Arc::new(move |_, _| ran.clone())
}

/// An answer that ends well, saying so.
pub fn ok(stdout: &str) -> Answer {
    said(0, stdout, "")
}

/// An answer that ends with this code.
pub fn failing(code: i32, stdout: &str) -> Answer {
    said(code, stdout, "")
}

/// An answer worked out as it is asked.
pub fn call(f: impl Fn(&[String], &RunOptions<'_>) -> Ran + Send + Sync + 'static) -> Answer {
    Arc::new(f)
}

pub fn ran(code: i32, stdout: &str, stderr: &str) -> Ran {
    Ran {
        code: Some(code),
        stdout: stdout.to_owned(),
        stderr: stderr.to_owned(),
        timed_out: false,
    }
}

/// One line of the bootstrap protocol.
pub fn event(step: &str, state: &str, more: Value) -> String {
    let mut map = Map::new();
    map.insert("protocol".into(), json!(1));
    map.insert("step".into(), json!(step));
    map.insert("state".into(), json!(state));
    if let Value::Object(more) = more {
        map.extend(more);
    }
    Value::Object(map).to_string()
}

/// What a probe prints of a server that can be a workspace, with `more` over what it says.
pub fn looked(more: Value) -> String {
    let mut found = json!({
        "os": "linux", "arch": "x64", "freeKiB": 22_020_096, "git": true,
        "login": "deploy", "root": false, "linger": true,
    });
    if let (Value::Object(found), Value::Object(more)) = (&mut found, more) {
        found.extend(more);
    }
    [
        event("reach", "started", json!({})),
        event("reach", "done", json!({})),
        event("look", "started", json!({})),
        event("look", "done", found),
    ]
    .join("\n")
}

/// What the host's own `status` prints.
pub fn host_status(state: &str, events: &[String]) -> String {
    let events: Vec<Value> = events
        .iter()
        .map(|one| serde_json::from_str(one).unwrap())
        .collect();
    json!({ "protocol": 1, "state": state, "events": events, "rawOutput": "" }).to_string()
}

/// The events of a setup that went through to its identity.
pub fn finished() -> Vec<String> {
    vec![
        event("setup", "started", json!({})),
        event("setup", "done", json!({ "homeId": HOME })),
        event("start", "started", json!({})),
        event("start", "done", json!({})),
        event("identity", "started", json!({})),
        event(
            "identity",
            "done",
            json!({ "homeId": HOME, "hostDeviceId": DEVICE, "version": "0.14.2", "apiVersion": API_VERSION }),
        ),
    ]
}

pub fn release() -> HostRelease {
    HostRelease {
        envelope: b"{\"format\":1}".to_vec(),
        key: "-----BEGIN PUBLIC KEY-----\nfixture\n-----END PUBLIC KEY-----\n".to_owned(),
        version: "0.14.2".to_owned(),
        url: "https://example.test/althar-host.tar.gz".to_owned(),
        sha256: "a".repeat(64),
        bytes: 40_000_000,
        unpacked_bytes: 120_000_000,
        api_version: API_VERSION,
        storage: "c".repeat(64),
        base: None,
    }
}

/// Something asked of the fake.
#[derive(Clone, Debug)]
pub struct Asked {
    pub program: String,
    pub args: Vec<String>,
    pub operation: String,
    pub input: Option<String>,
}

type AppendHook = Arc<dyn Fn(&Path, &str) -> Result<(), String> + Send + Sync>;
type ClaimHook = Arc<dyn Fn(&SshTarget, &str, &Cancel) + Send + Sync>;

/// The computer, as a test has it.
pub struct Fake {
    answers: Mutex<HashMap<String, Vec<Answer>>>,
    pub asked: Mutex<Vec<Asked>>,
    pub files: Mutex<HashMap<PathBuf, String>>,
    /// Each scratch folder made, and whether it was taken away.
    pub scratches: Mutex<Vec<(PathBuf, bool)>>,
    pub kept: Mutex<Vec<String>>,
    pub let_goes: Mutex<Vec<String>>,
    /// The release found; what a test of a missing one sets.
    pub release: Mutex<Result<HostRelease, ReleaseProblem>>,
    pub releases_asked: Mutex<Vec<String>>,
    /// What fetching the archive comes to, and where it was fetched to.
    pub fetch: Mutex<Result<(), String>>,
    pub fetched: Mutex<Vec<PathBuf>>,
    pub append_hook: Mutex<Option<AppendHook>>,
    pub claim_hook: Mutex<Option<ClaimHook>>,
    wsl: AtomicBool,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The operation the server is asked, as `ssh.sh` is given it.
fn ssh_operation(program: &str, args: &[String]) -> String {
    if program != "ssh" {
        return program.to_owned();
    }
    if args.first().map(String::as_str) == Some("-G") {
        return "resolve".to_owned();
    }
    let remote = args.last().map_or("", String::as_str);
    Regex::new(r"^sh -s -- '([a-z-]+)'")
        .unwrap()
        .captures(remote)
        .map_or_else(|| "unknown".to_owned(), |found| found[1].to_owned())
}

/// What wsl.exe is asked, by its arguments and what's piped to it.
fn wsl_operation(args: &[String], input: Option<&str>) -> String {
    if args.first().map(String::as_str) == Some("--terminate") {
        return "terminate".to_owned();
    }
    let command: Vec<&str> = args
        .iter()
        .skip_while(|one| *one != "--exec")
        .skip(1)
        .map(String::as_str)
        .collect();
    if command.get(1) == Some(&"-c") && command.get(2) == Some(&"id -un && id -u") {
        return "login".to_owned();
    }
    if command.get(1) == Some(&"-c") && command.get(2).is_some_and(|one| one.starts_with("cp --")) {
        return "copy".to_owned();
    }
    let operation = Regex::new(r"(?m)^set -- '([a-z-]+)'")
        .unwrap()
        .captures(input.unwrap_or(""))
        .map_or_else(|| "unknown".to_owned(), |found| found[1].to_owned());
    match args.iter().position(|one| one == "--user") {
        Some(at) if args.get(at + 1).map(String::as_str) == Some("root") => {
            format!("root {operation}")
        }
        _ => operation,
    }
}

impl Fake {
    /// A computer answering as given, by operation; `wsl` for one with wsl.exe.
    pub fn new(answers: Vec<(&str, Vec<Answer>)>, wsl: bool) -> Arc<Fake> {
        Arc::new(Fake {
            answers: Mutex::new(
                answers
                    .into_iter()
                    .map(|(key, list)| (key.to_owned(), list))
                    .collect(),
            ),
            asked: Mutex::default(),
            files: Mutex::default(),
            scratches: Mutex::default(),
            kept: Mutex::default(),
            let_goes: Mutex::default(),
            release: Mutex::new(Ok(release())),
            releases_asked: Mutex::default(),
            fetch: Mutex::new(Ok(())),
            fetched: Mutex::default(),
            append_hook: Mutex::default(),
            claim_hook: Mutex::default(),
            wsl: AtomicBool::new(wsl),
        })
    }

    /// The operations asked so far, in order.
    pub fn operations(&self) -> Vec<String> {
        locked(&self.asked)
            .iter()
            .map(|one| one.operation.clone())
            .collect()
    }

    /// What was asked by this operation.
    pub fn asked_of(&self, operation: &str) -> Vec<Asked> {
        locked(&self.asked)
            .iter()
            .filter(|one| one.operation == operation)
            .cloned()
            .collect()
    }

    pub fn file(&self, path: impl AsRef<Path>) -> Option<String> {
        locked(&self.files).get(path.as_ref()).cloned()
    }

    fn dispatch(
        &self,
        program: &str,
        args: &[String],
        mut options: RunOptions<'_>,
        operation: String,
    ) -> Ran {
        locked(&self.asked).push(Asked {
            program: program.to_owned(),
            args: args.to_vec(),
            operation: operation.clone(),
            input: options.input.clone(),
        });
        let answer = {
            let mut answers = locked(&self.answers);
            answers.get_mut(&operation).map(|list| {
                if list.len() > 1 {
                    list.remove(0)
                } else {
                    list[0].clone()
                }
            })
        };
        let Some(answer) = answer else {
            return ran(255, "", &format!("Nothing answers {operation}"));
        };
        let said = answer(args, &options);
        if let Some(line) = options.line.as_mut() {
            for one in said.stdout.split('\n') {
                line(one);
            }
        }
        said
    }
}

impl SetupSystem for Fake {
    fn run(&self, program: Program, args: &[String], options: RunOptions<'_>) -> Ran {
        let operation = ssh_operation(program.name(), args);
        self.dispatch(program.name(), args, options, operation)
    }

    fn release(&self, arch: &str, _: &Cancel) -> Result<HostRelease, ReleaseProblem> {
        locked(&self.releases_asked).push(arch.to_owned());
        locked(&self.release).clone()
    }

    fn fetch_archive(
        &self,
        release: &HostRelease,
        to: &Path,
        progress: &mut dyn FnMut(u64),
        _: &Cancel,
    ) -> Result<(), String> {
        locked(&self.fetched).push(to.to_path_buf());
        progress(release.bytes);
        locked(&self.fetch).clone()
    }

    fn read_file(&self, path: &Path) -> Option<String> {
        self.file(path)
    }

    fn write_file(&self, path: &Path, text: Option<&str>) -> Result<(), String> {
        match text {
            None => locked(&self.files).remove(path),
            Some(text) => locked(&self.files).insert(path.to_path_buf(), text.to_owned()),
        };
        Ok(())
    }

    fn append_file(&self, path: &Path, text: &str) -> Result<(), String> {
        let hook = locked(&self.append_hook).clone();
        if let Some(hook) = hook {
            hook(path, text)?;
        }
        locked(&self.files)
            .entry(path.to_path_buf())
            .or_default()
            .push_str(text);
        Ok(())
    }

    fn wait(&self, _: Duration, cancel: &Cancel) -> bool {
        !cancel.is_cancelled()
    }

    fn home(&self) -> PathBuf {
        PathBuf::from("/profile")
    }

    fn scratch(&self) -> Result<PathBuf, String> {
        let mut scratches = locked(&self.scratches);
        let path = PathBuf::from(format!("/scratch/{}", scratches.len()));
        scratches.push((path.clone(), false));
        Ok(path)
    }

    fn remove_scratch(&self, path: &Path) {
        for made in locked(&self.scratches).iter_mut() {
            if made.0 == path {
                made.1 = true;
            }
        }
    }

    fn has_wsl(&self) -> bool {
        self.wsl.load(Ordering::SeqCst)
    }

    fn wsl(&self, args: &[String], options: RunOptions<'_>) -> Ran {
        let operation = wsl_operation(args, options.input.as_deref());
        self.dispatch("wsl", args, options, operation)
    }

    fn keep(&self, distro: &str) {
        locked(&self.kept).push(distro.to_owned());
    }

    fn let_go(&self, distro: &str) {
        locked(&self.let_goes).push(distro.to_owned());
        locked(&self.asked).push(Asked {
            program: "wsl".to_owned(),
            args: Vec::new(),
            operation: "let go".to_owned(),
            input: None,
        });
    }

    fn claim(&self, target: &SshTarget, workspace_id: &str, cancel: &Cancel) {
        let hook = locked(&self.claim_hook).clone();
        if let Some(hook) = hook {
            hook(target, workspace_id, cancel);
        }
    }
}

/// What the setup told, in order, `None` for dismissed.
pub type Told = Arc<Mutex<Vec<Option<WorkspaceSetup>>>>;

/// The setups on a fake computer, and what they tell.
pub struct Harness {
    pub fake: Arc<Fake>,
    pub told: Told,
    pub setups: Setups,
}

impl Harness {
    pub fn new(fake: Arc<Fake>) -> Harness {
        let told = Told::default();
        let keep = Arc::clone(&told);
        let setups = Setups::new(fake.clone(), move |setup| {
            locked(&keep).push(setup.cloned());
        });
        Harness { fake, told, setups }
    }

    pub fn told(&self) -> Vec<Option<WorkspaceSetup>> {
        locked(&self.told).clone()
    }

    /// Waits until the setup is in this phase, and gives it.
    pub fn settled(&self, phase: SetupPhase) -> WorkspaceSetup {
        let mut now = None;
        wait_for(|| {
            now = self.setups.state();
            now.as_ref().is_some_and(|setup| setup.phase == phase)
        });
        now.unwrap()
    }
}

/// Waits until it holds, up to ten seconds.
pub fn wait_for(mut holds: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !holds() {
        assert!(Instant::now() < until, "it never came to hold");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A fingerprint, as OpenSSH writes one.
pub fn fingerprint(blob: &str) -> String {
    steps::fingerprint_of(blob)
}
