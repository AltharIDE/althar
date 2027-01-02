//! Setting a workspace up over SSH (apps/host/src/setup/sshSetup.ts), from a release whose signature was checked: as a service
//! of its own for the time it takes, so a connection that drops doesn't stop it, each step kept as it is done and never done
//! again. A desktop of any release reads what it says.

use std::path::{Path, PathBuf};
use std::time::Duration;

use althar_kit::clock::{Clock as _, SystemClock};
use althar_kit::files::{disk_of, private_directory, read_alone, write_private};
use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::config::configuration::configured_home;
use crate::config::error::{Code, HostError, Hosted};
use crate::config::options::{HostOptions, SetupMode};
use crate::config::private::read;
use crate::service::status::host_status;
use crate::updates::info::ReleaseInfo;
use crate::updates::lock::hold;
use crate::updates::release::{MAX_MANIFEST_BYTES, Release, ReleasePolicy, verify_release};
use crate::updates::setup::{Setup, configure_updates, read_release_key};
use crate::updates::store::ENTRY;

const UNIT: &str = "althar-host-setup.service";
/// The most that is kept of what its commands say.
const LOG: usize = 48 * 1024;
/// Under this, a step that failed is said to have had no room.
const NO_ROOM: u64 = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Step {
    Setup,
    Start,
    Identity,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Stands {
    Started,
    Done,
    Failed,
}

/// What a step came to, as its state keeps it and a desktop reads it: the workspace's id under the key it had first.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Event {
    protocol: u8,
    step: Step,
    state: Stands,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    code: Option<String>,
    #[serde(default, rename = "homeId", skip_serializing_if = "Option::is_none")]
    workspace_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    host_device_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    api_version: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    version: Option<String>,
}

impl Event {
    fn of(step: Step, state: Stands) -> Self {
        Self {
            protocol: 1,
            step,
            state,
            code: None,
            workspace_id: None,
            host_device_id: None,
            api_version: None,
            version: None,
        }
    }

    fn is(&self, step: Step, state: Stands) -> bool {
        self.step == step && self.state == state
    }
}

/// What it is set up with: the release's Node and entry, its signed manifest, and the key it is checked by.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Plan {
    node: String,
    entry: String,
    manifest: String,
    key: String,
}

#[derive(Serialize, Deserialize)]
struct State {
    protocol: u8,
    plan: Plan,
    events: Vec<Event>,
}

/// Why it stopped, by a code a desktop knows.
#[derive(Debug)]
struct Failure {
    code: &'static str,
    words: String,
}

fn failure(code: &'static str, words: impl Into<String>) -> Failure {
    Failure {
        code,
        words: words.into(),
    }
}

fn locked() -> Failure {
    failure(
        "LockHeld",
        "Another host setup is running. Check setup status before retrying.",
    )
}

fn invalid_release(detail: &str) -> Failure {
    failure(
        "SignatureMismatch",
        format!(
            "The portable release failed signature, expiration or platform verification. {detail}"
        ),
    )
}

fn unavailable() -> Failure {
    failure(
        "InstallFailed",
        "The host setup directory or checkpoint is unavailable.",
    )
}

fn folder(options: &HostOptions) -> PathBuf {
    PathBuf::from(format!("{}.setup-v1", options.update_root))
}

fn read_state(root: &Path) -> Option<Option<State>> {
    let Some(kept) = read(&root.join("setup.json"), 32 * 1024).ok()? else {
        return Some(None);
    };
    let state: State = serde_json::from_slice(&kept).ok()?;
    (state.protocol == 1).then_some(Some(state))
}

fn log_of(root: &Path) -> Vec<u8> {
    let kept = read(&root.join("setup.log"), LOG);
    kept.ok().flatten().unwrap_or_default()
}

/// Keeps the last of what its commands said.
fn log(root: &Path, said: &[u8]) {
    let all = [log_of(root), said.to_vec()].concat();
    let last = &all[all.len().saturating_sub(LOG)..];
    let _ = write_private(&root.join("setup.log"), last);
}

/// A command of the system's, over: whether it ended well in its time, and what it said.
#[derive(Default)]
struct Ran {
    ok: bool,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

/// Runs one of the system's commands.
async fn ran(program: &str, args: &[String], env: &[(String, String)], within: Duration) -> Ran {
    let command = tokio::process::Command::new(program)
        .args(args)
        .envs(env.iter().map(|(name, value)| (name, value)))
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    match tokio::time::timeout(within, command).await {
        Ok(Ok(ended)) => Ran {
            ok: ended.status.success(),
            stdout: ended.stdout,
            stderr: ended.stderr,
        },
        _ => Ran::default(),
    }
}

fn words(all: &[&str]) -> Vec<String> {
    all.iter().map(|word| (*word).to_owned()).collect()
}

async fn is_active() -> bool {
    let args = words(&["--user", "is-active", "--quiet", UNIT]);
    ran("systemctl", &args, &[], Duration::from_secs(5))
        .await
        .ok
}

/// Where a setup stands, as the window reads it.
pub async fn setup_status(options: &HostOptions) -> Hosted<Value> {
    let root = folder(options);
    let state = read_state(&root).ok_or_else(|| {
        HostError::new(
            Code::UpdateFailed,
            "The managed host operation failed. Inspect its update status and journal; its existing data and key are retained.",
        )
    })?;
    let Some(State { events, .. }) = state else {
        let state = if is_active().await {
            "queued"
        } else {
            "absent"
        };
        return Ok(json!({ "protocol": 1, "state": state, "events": [], "rawOutput": "" }));
    };
    let last = events.last();
    let state = if last.is_some_and(|last| last.is(Step::Identity, Stands::Done)) {
        "done"
    } else if is_active().await {
        "running"
    } else if last.is_some_and(|last| last.state == Stands::Failed) {
        "failed"
    } else {
        "interrupted"
    };
    let said = String::from_utf8_lossy(&log_of(&root)).into_owned();
    Ok(json!({ "protocol": 1, "state": state, "events": events, "rawOutput": said }))
}

/// What a setup is carried out by, which the program that serves the workspace has.
pub struct Host<'a> {
    /// The release this runs from.
    pub running: &'a Path,
    pub info: &'a ReleaseInfo,
    /// The `PATH` its agents are found on.
    pub path: &'a str,
    /// Says a line to whoever ran it.
    pub say: &'a (dyn Fn(&str) + Sync),
}

impl Host<'_> {
    fn say(&self, value: &impl Serialize) {
        (self.say)(&serde_json::to_string(value).unwrap_or_default());
    }

    /// That the release this runs from is the one the manifest names, signed by the pinned key.
    fn verify(&self, plan: &Plan) -> Result<Release, Failure> {
        let kept = read_alone(Path::new(&plan.manifest), MAX_MANIFEST_BYTES);
        let kept = kept.map_err(|error| match HostError::from(error).code {
            Code::UnsafePermissions => {
                invalid_release("The manifest is not an owner-only, regular file.")
            }
            _ => invalid_release(
                "The manifest did not authenticate under the pinned key and freshness policy.",
            ),
        })?;
        let kept = kept.ok_or_else(|| invalid_release("The signed manifest is missing."))?;
        let key = read_release_key(Path::new(&plan.key))
            .map_err(|_| invalid_release("The pinned public key could not be read securely."))?;
        let policy = ReleasePolicy {
            keys: &[key],
            arch: self.info.arch,
            now: SystemClock.now_millis(),
            installed_version: "0.0.0",
            minimum_sequence: 0,
        };
        let release = verify_release(&kept, &policy).map_err(|_| {
            invalid_release(
                "The manifest did not authenticate under the pinned key and freshness policy.",
            )
        })?;
        if release.manifest.info() != *self.info {
            return Err(invalid_release(
                "The executable metadata does not match the signed manifest.",
            ));
        }
        Ok(release)
    }

    /// Starts the setup as a service of its own, which holds its lock.
    async fn launch(&self, options: &HostOptions, plan: &Plan) -> Result<(), Failure> {
        let shown = words(&["--user", "show-environment"]);
        if !ran("systemctl", &shown, &[], Duration::from_secs(5))
            .await
            .ok
        {
            return Err(failure(
                "NoUserManager",
                "Could not reach the systemd user manager in this login session.",
            ));
        }
        if is_active().await {
            return Err(locked());
        }
        let mut args = words(&["--user", "--quiet", "--collect"]);
        args.push(format!("--unit={UNIT}"));
        args.extend(words(&[
            "--property=Type=exec",
            "--property=RuntimeMaxSec=15min",
            "--property=UMask=0077",
            "--setenv=ALTHAR_HOST_SETUP_UNIT=1",
        ]));
        args.push(format!("--setenv=PATH={}", self.path));
        for name in [
            "HOME",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_RUNTIME_DIR",
            "DBUS_SESSION_BUS_ADDRESS",
            "ALTHAR_HOST_PROFILE",
        ] {
            if let Ok(value) = std::env::var(name) {
                args.push(format!("--setenv={name}={value}"));
            }
        }
        let lock = folder(options).join("lock");
        args.extend(words(&[
            "--",
            "/usr/bin/flock",
            "--nonblock",
            "--no-fork",
            "--conflict-exit-code",
            "75",
            &lock.to_string_lossy(),
            &plan.node,
            &plan.entry,
            "setup",
            "--run-setup",
            "--installation",
            &options.update_root,
            "--profile",
            &options.profile,
            "--key-file",
            &options.key_file,
        ]));
        if options.worktrees_explicit {
            args.extend(words(&["--worktrees", &options.worktrees]));
        }
        args.extend(words(&[
            "--manifest",
            &plan.manifest,
            "--release-key",
            &plan.key,
            "--json",
        ]));
        if ran("systemd-run", &args, &[], Duration::from_secs(10))
            .await
            .ok
        {
            return Ok(());
        }
        if is_active().await {
            return Err(locked());
        }
        Err(failure(
            "SetupLaunchFailed",
            "The systemd user manager could not launch host setup.",
        ))
    }
}

/// The setup under way: what it is made with, and each step kept as it is done.
struct Running<'a> {
    host: &'a Host<'a>,
    options: &'a HostOptions,
    root: PathBuf,
    state: State,
}

/// Why a step stopped: a code of its own, or what was said of it.
enum Stopped {
    Coded(Failure),
    Said(String),
}

impl From<HostError> for Stopped {
    fn from(error: HostError) -> Self {
        Self::Said(error.message.into_owned())
    }
}

/// Runs one of the system's commands for a setup, and keeps what it said.
fn logged(
    root: PathBuf,
    program: &'static str,
    args: Vec<String>,
    env: Vec<(String, String)>,
) -> BoxFuture<'static, Hosted<()>> {
    Box::pin(async move {
        let ran = ran(program, &args, &env, Duration::from_secs(125)).await;
        log(&root, &[&ran.stdout[..], &ran.stderr].concat());
        ran.ok.then_some(()).ok_or_else(|| {
            // As Node words it, with what it wrote of why.
            let why = String::from_utf8_lossy(&ran.stderr);
            let words = format!("Command failed: {program} {}\n{why}", args.join(" "));
            HostError::new(Code::ServiceUnavailable, words)
        })
    })
}

impl Running<'_> {
    fn is_done(&self, step: Step) -> bool {
        self.state
            .events
            .iter()
            .any(|event| event.is(step, Stands::Done))
    }

    fn report(&mut self, event: Event) -> Hosted<()> {
        self.state.events.push(event.clone());
        let kept = serde_json::to_vec(&self.state).map_err(|_| HostError::storage())?;
        write_private(&self.root.join("setup.json"), &kept)?;
        self.host.say(&event);
        Ok(())
    }

    async fn step(
        &mut self,
        step: Step,
        initialize: impl AsyncFnOnce() -> Result<String, String>,
    ) -> Result<(), Stopped> {
        self.report(Event::of(step, Stands::Started))?;
        let mut done = Event::of(step, Stands::Done);
        let root = self.root.clone();
        let run = move |program, args, env| logged(root.clone(), program, args, env);
        match step {
            Step::Setup => {
                let signed = self.host.verify(&self.state.plan).map_err(Stopped::Coded)?;
                done.workspace_id = Some(initialize().await.map_err(Stopped::Said)?);
                let options = HostOptions {
                    start: false,
                    ..configured_home(self.options, false).await?
                };
                let setup = Setup {
                    running: self.host.running,
                    info: self.host.info,
                    signed: Some(&signed),
                    path: self.host.path,
                    run: &run,
                    asks: &run,
                };
                configure_updates(&options, &setup).await?;
            }
            Step::Start => {
                // Its unit says itself when it is ready, so this waits until it is.
                let name = format!("{}.service", self.options.service_name);
                let args = words(&["--user", "enable", "--now", &name]);
                run("systemctl", args, Vec::new()).await?;
            }
            Step::Identity => {
                let status = host_status(&self.options.profile, true, None).await?;
                let mut events = self.state.events.iter();
                let made = events.find(|event| event.is(Step::Setup, Stands::Done));
                let made = made.and_then(|made| made.workspace_id.as_ref());
                if made != Some(&status.workspace_id) {
                    return Err(Stopped::Coded(failure(
                        "IdentityMismatch",
                        "The running service does not match the initialized workspace.",
                    )));
                }
                done.workspace_id = Some(status.workspace_id);
                done.host_device_id = Some(status.host_device_id);
                done.api_version = Some(status.api_version);
                done.version = Some(status.version);
            }
        }
        Ok(self.report(done)?)
    }

    fn stopped(&mut self, step: Step, why: Stopped) -> Failure {
        let (code, said) = match why {
            Stopped::Coded(failure) => (failure.code, failure.words),
            Stopped::Said(said) => {
                let room = disk_of(&self.root).map_or(u64::MAX, |disk| disk.free);
                let code = match step {
                    _ if room < NO_ROOM => "NotEnoughDisk",
                    Step::Setup => "InstallFailed",
                    Step::Start | Step::Identity => "ServiceFailedToStart",
                };
                (code, said)
            }
        };
        log(&self.root, format!("{said}\n").as_bytes());
        let event = Event {
            code: Some(code.to_owned()),
            ..Event::of(step, Stands::Failed)
        };
        let _ = self.report(event);
        failure(
            code,
            "Host setup stopped. Read setup status and the user service journal before resuming.",
        )
    }
}

fn of_environment(name: &str) -> String {
    std::env::var(name).unwrap_or_default()
}

/// The account this runs as is this computer's administrator's.
#[cfg(unix)]
fn is_root() -> bool {
    rustix::process::getuid().is_root()
}

#[cfg(not(unix))]
fn is_root() -> bool {
    false
}

async fn set_up(
    options: &HostOptions,
    host: &Host<'_>,
    initialize: impl AsyncFnOnce() -> Result<String, String>,
) -> Result<(), Failure> {
    if is_root() {
        return Err(failure(
            "DedicatedUserRequired",
            "Set up the workspace in its dedicated account.",
        ));
    }
    let root = private_directory(&folder(options)).map_err(|_| unavailable())?;
    let state = read_state(&root).ok_or_else(unavailable)?;
    let last = state.as_ref().and_then(|state| state.events.last());
    if let Some(done) = last.filter(|last| last.is(Step::Identity, Stands::Done)) {
        host.say(done);
        return Ok(());
    }
    let asked = options.setup.as_ref();
    let manifest = asked.and_then(|asked| asked.manifest.clone());
    let given = manifest.clone().zip(options.release_keys.first().cloned());
    let (plan, events) = match state {
        Some(State { plan, events, .. }) => (Some(plan), events),
        None => (None, Vec::new()),
    };
    let node = host.running.join("node").join("bin").join("node");
    let given = given.map(|(manifest, key)| Plan {
        node: node.to_string_lossy().into_owned(),
        entry: host.running.join(ENTRY).to_string_lossy().into_owned(),
        manifest,
        key,
    });
    let plan = given.or(plan).ok_or_else(|| {
        failure(
            "SetupNotFound",
            "Start setup with a verified release first.",
        )
    })?;
    if asked.is_some_and(|asked| asked.mode == SetupMode::Run) {
        // What systemd gives each start of a service.
        if of_environment("ALTHAR_HOST_SETUP_UNIT") != "1"
            || of_environment("INVOCATION_ID").is_empty()
        {
            return Err(failure(
                "InvalidRequest",
                "Use setup or setup --resume to start the locked installer.",
            ));
        }
        if !hold(&root.join("lock"), false).map_err(|_| unavailable())? {
            return Err(locked());
        }
        let events = events
            .into_iter()
            .filter(|event| event.state == Stands::Done);
        let mut running = Running {
            host,
            options,
            root,
            state: State {
                protocol: 1,
                plan,
                events: events.collect(),
            },
        };
        let mut initialize = Some(initialize);
        for step in [Step::Setup, Step::Start, Step::Identity] {
            if running.is_done(step) {
                continue;
            }
            let first = async || match initialize.take() {
                Some(initialize) => initialize().await,
                None => Err("The workspace was already initialized.".to_owned()),
            };
            let done = running.step(step, first).await;
            done.map_err(|why| running.stopped(step, why))?;
        }
        return Ok(());
    }
    if manifest.is_some() {
        host.verify(&plan)?;
    }
    host.launch(options, &plan).await?;
    host.say(&json!({ "protocol": 1, "step": "setup", "state": "started", "detached": true }));
    Ok(())
}

/// Sets a workspace up, or goes on with it: in this process where it is the service that does, else by starting that.
/// `initialize` makes the workspace, and gives its id or why it couldn't.
pub async fn setup_workspace(
    options: &HostOptions,
    host: &Host<'_>,
    initialize: impl AsyncFnOnce() -> Result<String, String>,
) -> Hosted<()> {
    let done = set_up(options, host, initialize).await;
    done.map_err(|Failure { code, words }| {
        host.say(&json!({ "protocol": 1, "step": "setup", "state": "failed", "code": code }));
        HostError::invalid(words)
    })
}
