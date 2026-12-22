//! One run of a setup, as `setup.ts`'s `drive` runs it: reach and look, make the user where it's root (once there's a
//! release to install, so nothing changes on a server Althar can't finish), then follow what the server has, or get it
//! there, and follow it. Everything a run changes is dropped once it's stopped or replaced: its [`Cancel`] is called off,
//! and what it set after that is let go.
//!
//! A run is one thread, started by [`Shared::drive`](super::Shared). A dropped connection is reconnected up to five
//! times, each after a longer wait; a server's key seen for the first time is the person's to trust; any other trouble
//! stops it with the code the window words.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_client::elsewhere::model::{
    HostKey, Progress, SETUP_STEPS, SetupFacts, SetupIdentity, SetupPhase, SetupTarget,
    WorkspaceSetup,
};
use althar_words::words;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::Value;

use super::steps::{Event, Fail, Step, events_of, host_of, index_of};
use super::system::SetupSystem;
use super::{PendingKey, Shared, locked};
use crate::workspaces::release::{HostRelease, ReleaseProblem};
use crate::workspaces::run::{Cancel, Ran};

/// How the setup stands on the server: none yet, its transfer, or the host's own setup and its state.
enum Status {
    None,
    Transfer(Vec<Event>),
    Host(String, Vec<Event>),
}

/// How a followed transfer ended.
#[derive(PartialEq)]
enum Watched {
    Staged,
    Ended,
}

/// What a look at the server found.
struct Looked {
    root: bool,
    stderr: String,
    arch: String,
}

/// One run of the setup.
pub struct Run {
    shared: Arc<Shared>,
    id: u64,
    pub(super) cancel: Cancel,
    drops: AtomicU32,
    /// Reached once in this run: a connection failing after that dropped, rather than never answered.
    reached: AtomicBool,
    turning_on: AtomicBool,
    /// The release to install, found and checked once a run: before anything changes on the server.
    found: Mutex<Option<HostRelease>>,
}

impl Run {
    pub fn new(shared: Arc<Shared>, id: u64, cancel: Cancel, turning_on: bool) -> Run {
        Run {
            shared,
            id,
            cancel,
            drops: AtomicU32::new(0),
            reached: AtomicBool::new(false),
            turning_on: AtomicBool::new(turning_on),
            found: Mutex::new(None),
        }
    }

    pub(super) fn system(&self) -> &Arc<dyn SetupSystem> {
        &self.shared.system
    }

    /// The setup as it stands.
    pub(super) fn setup(&self) -> WorkspaceSetup {
        self.shared
            .state()
            .setup
            .clone()
            .expect("a run goes on only while there's a setup")
    }

    pub(super) fn reached(&self) {
        self.reached.store(true, Ordering::SeqCst);
    }

    /// Whether the connection answered before: a failure now is a drop, not a server that never answered.
    pub(super) fn dropped_before(&self) -> bool {
        self.drops.load(Ordering::SeqCst) > 0 || self.reached.load(Ordering::SeqCst)
    }

    pub(super) fn check_cancel(&self) -> Step<()> {
        if self.cancel.is_cancelled() {
            Err(Fail::Aborted)
        } else {
            Ok(())
        }
    }

    /// Changes the setup and tells it, unless this run was stopped or replaced.
    pub(super) fn set(&self, change: impl FnOnce(&mut WorkspaceSetup)) {
        let mut state = self.shared.state();
        // Asked with the setup held, as it's called off with it held: what replaced it is never this run's to change.
        if self.cancel.is_cancelled() {
            return;
        }
        let Some(setup) = state.setup.as_mut() else {
            return;
        };
        change(setup);
        self.shared.changed(&mut state);
    }

    pub(super) fn say(&self, line: impl Into<String>) {
        let line = line.into();
        self.set(|setup| {
            setup.log.push(line);
            let extra = setup.log.len().saturating_sub(200);
            setup.log.drain(..extra);
        });
    }

    pub(super) fn advance(&self, step: usize) {
        if self
            .shared
            .state()
            .setup
            .as_ref()
            .is_some_and(|setup| step > setup.at)
        {
            self.set(|setup| {
                if step > setup.at {
                    setup.at = step;
                }
            });
        }
    }

    fn wait(&self, time: Duration) -> Step<()> {
        if self.system().wait(time, &self.cancel) {
            Ok(())
        } else {
            Err(Fail::Aborted)
        }
    }

    /// The run's thread: once through, again after a drop, until it ends or stops.
    pub fn go(self) {
        loop {
            let error = match self.once() {
                Ok(()) => return,
                Err(error) => error,
            };
            if self.cancel.is_cancelled() {
                return;
            }
            let setup = self.setup();
            let said = &words().main.app.setup;
            match error {
                // A distro that can't download it has this PC's: copied in at once, as nothing needs the person's word for it.
                Fail::Stopped(ref code, _)
                    if code == "CannotDownload" && setup.target.is_wsl() && !setup.upload =>
                {
                    self.say(said.wsl.no_download);
                    self.set(|setup| setup.upload = true);
                }
                Fail::Dropped if self.drops.load(Ordering::SeqCst) < 5 => {
                    let drops = self.drops.fetch_add(1, Ordering::SeqCst) + 1;
                    self.set(|setup| setup.phase = SetupPhase::Reconnecting);
                    self.say(match &setup.target {
                        SetupTarget::Wsl(wsl) => said.wsl.reconnecting(&wsl.distro),
                        SetupTarget::Ssh(ssh) => said.reconnecting(host_of(&ssh.target)),
                    });
                    if self
                        .wait(Duration::from_millis(2000 * u64::from(drops)))
                        .is_err()
                    {
                        return;
                    }
                    self.set(|setup| setup.phase = SetupPhase::Running);
                }
                Fail::Unknown(key) => {
                    {
                        let mut state = self.shared.state();
                        if self.cancel.is_cancelled() {
                            return;
                        }
                        state.pending_key = Some(PendingKey {
                            file: key.file.clone(),
                            line: key.line.clone(),
                            run: self.id,
                            cancel: self.cancel.clone(),
                        });
                    }
                    self.say(said.unknown_host(&key.host, &key.kind, &key.fingerprint));
                    self.set(|setup| {
                        setup.phase = SetupPhase::Trust;
                        setup.host_key = Some(HostKey {
                            host: key.host,
                            kind: key.kind,
                            fingerprint: key.fingerprint,
                        });
                    });
                    return;
                }
                Fail::Aborted => return,
                other => {
                    let (code, step) = match other {
                        Fail::Stopped(code, step) => (code, step),
                        Fail::Dropped => ("Dropped".to_owned(), 0),
                        _ => ("InstallFailed".to_owned(), 0),
                    };
                    self.set(|setup| {
                        setup.phase = SetupPhase::Failed;
                        setup.problem = Some(code);
                        setup.at = setup.at.max(step);
                    });
                    return;
                }
            }
        }
    }

    /// A server's bootstrap operation, or a distro's, with its events as they come and how it ended.
    fn bootstrap(
        &self,
        operation: &str,
        args: &[String],
        verbose: bool,
        timeout: Duration,
        event: Option<&mut (dyn FnMut(&Event) + Send)>,
    ) -> Step<(Ran, Vec<Event>)> {
        match self.setup().target {
            SetupTarget::Wsl(target) => {
                self.wsl_operation(&target, operation, args, timeout, event)
            }
            SetupTarget::Ssh(target) => {
                self.ssh_bootstrap(&target, operation, args, verbose, timeout, event)
            }
        }
    }

    fn failed_in(&self, events: &[Event]) -> Step<()> {
        match events.iter().find(|one| one.failed()) {
            Some(failed) => Err(Fail::stopped(
                failed.str("code").unwrap_or("InstallFailed"),
                index_of(failed.step()),
            )),
            None => Ok(()),
        }
    }

    /// Reach the server and look it over: what it is, and whether it can be a workspace.
    fn look(&self) -> Step<Looked> {
        let setup = self.setup();
        if let SetupTarget::Ssh(target) = &setup.target {
            let line = format!("$ ssh {}", target.target);
            if !setup.log.last().is_some_and(|last| last.starts_with(&line)) {
                self.say(line);
            }
        }
        let mut reach = |one: &Event| {
            if one.is("reach", "done") {
                self.advance(1);
            }
        };
        let (ran, events) = self.bootstrap(
            "probe",
            &["1".to_owned()],
            true,
            Duration::from_secs(60),
            Some(&mut reach),
        )?;
        self.advance(1);
        self.failed_in(&events)?;
        let Some(found) = events.iter().find(|one| one.is("look", "done")) else {
            return Err(Fail::stopped("Unreachable", 0));
        };
        self.reached();
        let facts = SetupFacts {
            arch: found.str("arch").unwrap_or("x64").to_owned(),
            free_kib: found.number("freeKiB").unwrap_or(0),
            git: found.flag("git"),
        };
        let action = found.0.get("action").and_then(Value::as_object);
        let linger = action
            .filter(|action| action.get("code").and_then(Value::as_str) == Some("LingerOff"))
            .and_then(|action| action.get("command").and_then(Value::as_str))
            .map(|command| format!("sudo {command}"));
        let said = words().main.app.setup.facts(
            &facts.arch,
            (facts.free_kib as f64 / 1_048_576.0).round(),
            facts.git,
        );
        let arch = facts.arch.clone();
        self.set(|setup| {
            setup.facts = Some(facts);
            if linger.is_some() {
                setup.linger = linger;
            }
        });
        self.say(said);
        Ok(Looked {
            root: found.flag("root"),
            stderr: ran.stderr,
            arch,
        })
    }

    /// How the setup stands on the server.
    fn status(&self) -> Step<Status> {
        let (ran, events) = self.bootstrap("status", &[], false, Duration::from_secs(30), None)?;
        // Not the host's status: the transfer's events, or nothing yet.
        if let Ok(Value::Object(value)) = serde_json::from_str::<Value>(ran.stdout.trim())
            && let Some(state) = value.get("state").and_then(Value::as_str)
            && let Some(listed) = value.get("events").and_then(Value::as_array)
        {
            return Ok(Status::Host(state.to_owned(), events_of(listed)));
        }
        if events
            .iter()
            .any(|one| one.str("code") == Some("SetupNotFound"))
        {
            return Ok(Status::None);
        }
        Ok(Status::Transfer(events))
    }

    fn release_for(&self, arch: &str) -> Step<HostRelease> {
        if let Some(found) = locked(&self.found).clone() {
            return Ok(found);
        }
        let release = match self.system().release(arch, &self.cancel) {
            Ok(release) => release,
            Err(problem) => {
                self.check_cancel()?;
                return Err(Fail::stopped(
                    match problem {
                        ReleaseProblem::NoRelease => "NoRelease",
                        ReleaseProblem::NeedsNewerApp => "NeedsNewerApp",
                        _ => "ReleaseRejected",
                    },
                    2,
                ));
            }
        };
        *locked(&self.found) = Some(release.clone());
        let version = release.version.clone();
        self.set(|setup| setup.version = Some(version));
        Ok(release)
    }

    /// One install of althar-host from the release, by `method`: it ends with the setup going on its own.
    fn install(&self, release: &HostRelease, method: &str, source: &str) -> Step<()> {
        let args = vec![
            method.to_owned(),
            release.sha256.clone(),
            release.bytes.to_string(),
            release.unpacked_bytes.to_string(),
            source.to_owned(),
            STANDARD.encode(&release.envelope),
            STANDARD.encode(release.key.as_bytes()),
        ];
        let mut detached = false;
        let mut event = |one: &Event| {
            if one.step() == "get"
                && let (Some(bytes), Some(total)) = (one.number("bytes"), one.number("totalBytes"))
            {
                self.set(|setup| setup.progress = Some(Progress { bytes, total }));
            }
            if one.is("get", "done") {
                self.say(words().main.app.setup.checked(&release.version));
                self.advance(3);
            }
            if one.is("setup", "started") && one.flag("detached") {
                detached = true;
            }
        };
        let (_, events) = self.bootstrap(
            "install",
            &args,
            false,
            Duration::from_secs(15 * 60),
            Some(&mut event),
        )?;
        let detached = detached
            || events
                .iter()
                .any(|one| one.is("setup", "started") && one.flag("detached"));
        self.failed_in(&events)?;
        if !detached {
            return Err(Fail::Dropped);
        }
        Ok(())
    }

    /// Get althar-host onto the server: downloaded there, or sent from here; it ends with the setup going on its own.
    fn get(&self, arch: &str) -> Step<()> {
        let said = &words().main.app.setup;
        self.advance(2);
        let release = self.release_for(arch)?;
        let total = release.bytes;
        self.set(|setup| setup.progress = Some(Progress { bytes: 0, total }));
        let signed = [
            release.sha256.clone(),
            release.bytes.to_string(),
            release.unpacked_bytes.to_string(),
        ];
        let setup = self.setup();
        let in_wsl = setup.target.is_wsl();
        if !setup.upload {
            self.say(if in_wsl {
                said.wsl.downloading(&release.version)
            } else {
                said.downloading(&release.version)
            });
            return self.install(&release, "download", &release.url);
        }
        self.say(if in_wsl {
            said.wsl.copying(&release.version)
        } else {
            said.sending(&release.version)
        });
        let (_, prepared) = self.bootstrap(
            "prepare-upload",
            &signed[1..],
            false,
            Duration::from_secs(60),
            None,
        )?;
        self.failed_in(&prepared)?;
        let started = prepared.iter().find(|one| one.is("get", "started"));
        let (Some(upload_id), Some(upload_path)) = (
            started.and_then(|one| one.str("uploadId")),
            started.and_then(|one| one.str("uploadPath")),
        ) else {
            return Err(Fail::stopped("CannotDownload", 2));
        };
        if upload_path.contains(['"', '\n']) {
            return Err(Fail::stopped("CannotDownload", 2));
        }
        // A folder of this attempt's own: nothing else's file is written through, and it goes however this ends.
        let scratch = self
            .system()
            .scratch()
            .map_err(|_| Fail::stopped("UploadFailed", 2))?;
        let sent = self.send(&release, &scratch, upload_id, upload_path);
        self.system().remove_scratch(&scratch);
        if sent? {
            return Ok(());
        }
        self.set(|setup| {
            setup.progress = Some(Progress {
                bytes: total,
                total,
            })
        });
        self.install(&release, "upload", upload_id)
    }

    /// The archive fetched here and put on the server: true where, in a distro, it was installed from there too.
    fn send(
        &self,
        release: &HostRelease,
        scratch: &Path,
        upload_id: &str,
        upload_path: &str,
    ) -> Step<bool> {
        let file = scratch.join("althar-host.tar.gz");
        let total = release.bytes;
        let mut progress = |bytes: u64| {
            self.set(|setup| {
                setup.progress = Some(Progress {
                    bytes: bytes.div_ceil(2),
                    total,
                })
            });
        };
        if self
            .system()
            .fetch_archive(release, &file, &mut progress, &self.cancel)
            .is_err()
        {
            self.check_cancel()?;
            return Err(Fail::stopped("UploadFailed", 2));
        }
        let file = file.to_string_lossy().into_owned();
        match self.setup().target {
            SetupTarget::Wsl(target) => {
                // Through /mnt, where the distro reaches this PC's disk: no transfer of its own to drop.
                let copied = self.wsl_copy(&target, &file, upload_path)?;
                if copied.code != Some(0) {
                    return Err(Fail::stopped("UploadFailed", 2));
                }
                self.set(|setup| {
                    setup.progress = Some(Progress {
                        bytes: total,
                        total,
                    })
                });
                self.install(release, "upload", upload_id)?;
                Ok(true)
            }
            SetupTarget::Ssh(target) => {
                let sent = self.sftp_put(&target, &file, upload_path);
                self.check_cancel()?;
                if sent.code != Some(0) {
                    return Err(Fail::Dropped);
                }
                Ok(false)
            }
        }
    }

    /// A transfer the server is running already, from a run the connection dropped under or another window's: followed by
    /// its journal until it's staged, it ends, or it stops moving (its process gone, so the lock is free again).
    fn watch(&self) -> Step<Watched> {
        let mut last = String::new();
        let mut still = 0;
        loop {
            let events = match self.status()? {
                Status::Host(..) => return Ok(Watched::Staged),
                Status::None => return Ok(Watched::Ended),
                Status::Transfer(events) => events,
            };
            // It failed there (couldn't download, didn't match): that's the setup's trouble, with its own way out.
            self.failed_in(&events)?;
            let moved = events
                .iter()
                .rev()
                .find(|one| one.step() == "get" && one.number("bytes").is_some());
            if let Some(moved) = moved
                && let (Some(bytes), Some(total)) =
                    (moved.number("bytes"), moved.number("totalBytes"))
            {
                self.set(|setup| setup.progress = Some(Progress { bytes, total }));
            }
            let seen = serde_json::to_string(
                &events
                    .last()
                    .map_or(Value::Null, |one| Value::Object(one.0.clone())),
            )
            .unwrap_or_default();
            if seen != last {
                last = seen;
                still = 0;
            } else {
                still += 1;
                if still > 40 {
                    return Ok(Watched::Ended);
                }
            }
            self.wait(Duration::from_millis(1500))?;
        }
    }

    /// Get it there, or follow the transfer that holds the server's lock, until it's staged.
    fn transfer(&self, arch: &str) -> Step<()> {
        let mut held = 0;
        loop {
            match self.get(arch) {
                Ok(()) => return Ok(()),
                Err(error) if !error.is_code("LockHeld") || held >= 3 => return Err(error),
                Err(_) => {}
            }
            self.say(words().main.app.setup.following_transfer);
            if self.watch()? == Watched::Staged {
                return Ok(());
            }
            held += 1;
        }
    }

    /// Follow the setup the server runs on its own, step by step, until the workspace answers.
    fn follow(&self) -> Step<()> {
        let said = &words().main.app.setup;
        self.advance(3);
        let mut told: Vec<String> = Vec::new();
        let mut resumed = false;
        let mut absent = 0;
        loop {
            match self.status()? {
                Status::None => return Err(Fail::stopped("SetupNotFound", self.setup().at)),
                Status::Transfer(events) => {
                    // Staged and then not: the transfer's own end, where it has one, else it never got going.
                    self.failed_in(&events)?;
                    absent += 1;
                    if absent > 20 {
                        return Err(Fail::stopped("SetupLaunchFailed", 3));
                    }
                }
                Status::Host(state, events) => {
                    for one in &events {
                        let key = format!("{}:{}", one.step(), one.state());
                        if one.state() != "done" || told.contains(&key) {
                            continue;
                        }
                        told.push(key);
                        if one.step() == "setup" {
                            // The bootstrap protocol's events say a workspace's id by its key from before, as a host of any
                            // release does.
                            self.say(said.new_workspace(&match one.str("homeId") {
                                Some(id) => format!("{}…", id.chars().take(13).collect::<String>()),
                                None => String::new(),
                            }));
                            self.advance(4);
                        }
                        if one.step() == "start" {
                            self.say("systemctl --user enable --now althar-host.service");
                            self.advance(5);
                        }
                    }
                    if state == "done" {
                        // The workspace it made, as it says: the one the window connects to must be it.
                        let identity = events.iter().find(|one| one.is("identity", "done"));
                        let (Some(workspace_id), Some(device)) = (
                            identity.and_then(|one| one.str("homeId")),
                            identity.and_then(|one| one.str("hostDeviceId")),
                        ) else {
                            return Err(Fail::stopped("IdentityMismatch", 5));
                        };
                        if let SetupTarget::Ssh(target) = self.setup().target {
                            self.system().claim(&target, workspace_id, &self.cancel);
                        }
                        self.say(said.status_ready(workspace_id));
                        let version = identity
                            .and_then(|one| one.str("version"))
                            .map(str::to_owned);
                        let made = SetupIdentity {
                            workspace_id: workspace_id.to_owned(),
                            host_device_id: device.to_owned(),
                        };
                        self.set(|setup| {
                            setup.phase = SetupPhase::Done;
                            setup.at = 5;
                            setup.identity = Some(made);
                            if version.is_some() {
                                setup.version = version;
                            }
                        });
                        return Ok(());
                    }
                    if state == "failed" {
                        let reversed: Vec<Event> = events.iter().rev().cloned().collect();
                        self.failed_in(&reversed)?;
                    }
                    if state == "interrupted" {
                        if resumed {
                            return Err(Fail::stopped("InstallFailed", self.setup().at));
                        }
                        resumed = true;
                        self.say(said.interrupted);
                        let (_, events) =
                            self.bootstrap("resume", &[], false, Duration::from_secs(60), None)?;
                        self.failed_in(&events)?;
                    }
                    if state == "absent" {
                        absent += 1;
                        if absent > 20 {
                            return Err(Fail::stopped("SetupLaunchFailed", 3));
                        }
                    }
                }
            }
            self.wait(Duration::from_millis(1500))?;
        }
    }

    /// Once through: reach and look, make the user where it's root, then follow what the server has, or get it there, and
    /// follow it.
    fn once(&self) -> Step<()> {
        if let SetupTarget::Wsl(target) = self.setup().target {
            if self.turning_on.load(Ordering::SeqCst) {
                self.turn_on_systemd(&target)?;
                self.turning_on.store(false, Ordering::SeqCst);
            }
            self.prepare(&target)?;
        }
        let looked = self.look()?;
        // In a distro, prepare gave the workspace a user of its own already.
        if looked.root && self.setup().target.is_wsl() {
            return Err(Fail::stopped("DedicatedUserRequired", 1));
        }
        if looked.root {
            self.release_for(&looked.arch)?;
            self.make_user(&looked.stderr)?;
            if self.look()?.root {
                return Err(Fail::stopped("DedicatedUserRequired", 1));
            }
        }
        if let Status::Host(state, _) = self.status()?
            && state != "absent"
        {
            self.advance(3);
            if state == "failed" {
                let at = self.setup().at;
                self.say(
                    words()
                        .main
                        .app
                        .setup
                        .trying_from(SETUP_STEPS.get(at).copied().unwrap_or("undefined")),
                );
                let (_, events) =
                    self.bootstrap("resume", &[], false, Duration::from_secs(60), None)?;
                self.failed_in(&events)?;
            }
            return self.follow();
        }
        // Not staged yet: a transfer still going there holds its lock, and is followed rather than started over.
        self.transfer(&looked.arch)?;
        self.follow()
    }
}
