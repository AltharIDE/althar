//! A workspace updated from its window, over the SSH it's reached by or through wsl.exe for a distro's, as Electron's
//! `apps/desktop/src/main/workspaces/update.ts` does it: the workspace's own managed update, run by the launcher and
//! profile its connection runs, after asking what it changes (its `release-info` against the newest release's signed
//! manifest), one at a time for each workspace, a 0.1.0 workspace's download asked again twice at most, and the
//! person's window made its owner once an SSH workspace is updated.
//!
//! Not as in the TS: running a program, finding the newest release and the claim are ports given in (`run`, `latest`,
//! `claim`), and everything here blocks on the thread that asks, never the window's. A second ask for a workspace being
//! updated waits on the first's result (a condition variable, where the TS shares a promise), and a lookup of the newest
//! release is kept ten minutes as it is there; `latest` is given its deadline (20 seconds) where the TS makes a signal of
//! it. A failure is the `String` of its words, where the TS throws an `Error`. A workspace reached over HTTPS isn't
//! updatable from here (the TS's type leaves it out), and says it can't be reached. The log lines are literals, as in the
//! TS. Skipped from the TS's tests: the last group of `workspaceUpdate.test.ts` (`newestHostVersion` and
//! `releaseMakesProjects`, which test release.ts and the shared model), and `updateRowsEdges.test.ts` and
//! `updateStopped.test.tsx`, which test the window's React rows and view.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::time::{Duration, Instant};

use althar_client::elsewhere::model::{
    RemoteWorkspace, UpdateChange, WorkspaceUpdateCheck, WorkspaceUpdated, newer,
};
use althar_contract::API_VERSION;
use althar_contract::transport::ssh::{
    SshTarget, process_environment, ssh_release_info_arguments, ssh_update_arguments,
};
use althar_contract::transport::wsl::{
    WslTarget, wsl_environment, wsl_release_info_arguments, wsl_update_arguments,
};
use althar_words::words;
use regex::Regex;
use serde_json::{Map, Value};

use super::release::HostRelease;
use super::run::{Cancel, Ran, RunOptions};

/// As long as the workspace's own updater waits for a result, and a little more.
const LONGEST: Duration = Duration::from_secs(16 * 60);
/// A 0.1.0 workspace's updater tries a download once, and a flaky network there fails it often: the window asks again,
/// twice at most. Later updaters try again themselves.
const TRIES: u32 = 3;
/// How long the newest release's manifest is kept: asked of GitHub a few minutes apart at most.
const KEPT: Duration = Duration::from_secs(10 * 60);
/// How long asking for the newest release may take.
const LOOK: Duration = Duration::from_secs(20);

/// Runs a program by its path.
pub type Run<'a> = &'a (dyn Fn(&Path, &[String], RunOptions<'_>) -> Ran + Sync);
/// The newest host release for an architecture (`x64` or `arm64`), authenticated under the pinned keys (release.rs's
/// `find_release`), given how long it may take.
pub type Latest<'a> = &'a (dyn Fn(&str, &Cancel, Duration) -> Result<HostRelease, String> + Sync);

/// The exit code as the TS reads it: none where the deadline stopped it.
fn code_of(ran: &Ran) -> Option<i32> {
    if ran.timed_out { None } else { ran.code }
}

fn first_units(text: &str, units: usize) -> String {
    let all: Vec<u16> = text.encode_utf16().collect();
    String::from_utf16_lossy(&all[..all.len().min(units)])
}

fn last_units(text: &str, units: usize) -> String {
    let all: Vec<u16> = text.encode_utf16().collect();
    String::from_utf16_lossy(&all[all.len().saturating_sub(units)..])
}

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("a pattern of this module")
}

static SIGN_IN: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"(?i)Permission denied|Authentication failed|no supported authentication methods")
});
static DNS: LazyLock<Regex> = LazyLock::new(|| pattern(r"DNS didn’t answer for (\S+)\."));
static CONNECT: LazyLock<Regex> = LazyLock::new(|| pattern(r"Couldn’t connect to (\S+)\."));
static SLOW: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(\S+) took too long to answer\."));
static LIMITING: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"^(\S+) is limiting requests from this computer\."));
static STATUS: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"^(\S+) answered with HTTP ([0-9]{3})\."));
static FORMAT: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"changes the API or stored-data format|moves the (?:home|workspace)’s data to a new format",
    )
});
static TOO_OLD: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"serves API version [0-9]+, and this (?:home|workspace) serves"));

/// What the workspace said last, other than SSH's own chatter: why it stopped.
fn last_words(text: &str) -> Option<String> {
    text.split('\n')
        .map(str::trim)
        .rfind(|line| {
            !line.is_empty()
                && !line.starts_with("debug")
                && !line.starts_with("Warning: Permanently")
        })
        .map(|line| first_units(line, 300))
}

/// The updater's result, its last line of JSON.
fn result_in(stdout: &str) -> Option<Map<String, Value>> {
    stdout
        .split('\n')
        .rev()
        .find_map(|line| match serde_json::from_str(line) {
            Ok(Value::Object(map)) => Some(map),
            _ => None,
        })
}

/// The updater's first sentence: what went wrong, without what it adds after.
fn first_sentence(text: &str) -> &str {
    let mut chars = text.char_indices().peekable();
    while let Some((at, one)) = chars.next() {
        if matches!(one, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
            break;
        }
        if matches!(one, '.' | '!' | '?')
            && chars.peek().is_none_or(|(_, next)| next.is_whitespace())
        {
            return &text[..at + one.len_utf8()];
        }
    }
    text
}

/// Why the workspace's updater stopped, as the window says it in a line: each of the updater's own lines
/// (apps/host/src/updates), worded for the window, with what failed where the updater says it, and otherwise its first
/// sentence. A 0.1.0 workspace says only that the download didn't complete.
pub fn problem_of(said: &str, name: &str) -> String {
    let say = &words().main.app.workspace_update;
    let host = |regex: &Regex| regex.captures(said).map(|found| found[1].to_owned());
    if let Some(lookup) = host(&DNS) {
        return say.dns(name, &lookup);
    }
    if let Some(connect) = host(&CONNECT) {
        return say.no_connection(name, &connect);
    }
    if let Some(slow) = host(&SLOW) {
        return say.slow(&slow, name);
    }
    if let Some(limiting) = host(&LIMITING) {
        return say.limiting(&limiting, name);
    }
    if let Some(status) = STATUS.captures(said) {
        return say.http_status(&status[1], name, &status[2]);
    }
    if said.contains("could not be downloaded completely") {
        return say.not_downloaded(name);
    }
    if said.contains("No authenticated host release is available") {
        return say.no_update(name);
    }
    if said.contains("does not match its authenticated digest") {
        return say.damaged(name);
    }
    // Refused for a new data format: only where the window couldn't look at the release first, so it didn't ask. The words
    // are the release it runs now, which may be one from before workspaces were called so, and says home.
    if FORMAT.is_match(said) {
        return say.new_format(name);
    }
    if TOO_OLD.is_match(said) {
        return say.app_too_old(name);
    }
    first_sentence(said).to_owned()
}

/// What an update that ran said, as the window words it; the line where it didn't update.
pub fn updated_from(ran: &Ran, name: &str) -> Result<WorkspaceUpdated, String> {
    let say = &words().main.app.workspace_update;
    match code_of(ran) {
        Some(0) => {
            let result = result_in(&ran.stdout);
            let state = result
                .as_ref()
                .and_then(|result| result.get("state"))
                .and_then(Value::as_str);
            let version = result
                .as_ref()
                .and_then(|result| result.get("version"))
                .and_then(Value::as_str);
            match state {
                Some("applied") => Ok(WorkspaceUpdated::Applied {
                    version: version.map(str::to_owned),
                }),
                Some("current") => Err(say.no_newer(name)),
                _ => Err(say.not_applied(name)),
            }
        }
        Some(255) => Err(if SIGN_IN.is_match(&ran.stderr) {
            say.no_sign_in(name)
        } else {
            say.unreachable(name)
        }),
        None => Err(say.too_long(name)),
        Some(_) => Err(match last_words(&ran.stderr) {
            None => say.failed(name),
            Some(said) => problem_of(&said, name),
        }),
    }
}

/// What the workspace says it runs (`release-info --json`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub version: String,
    pub api_version: i64,
    pub storage: String,
    /// `x64` or `arm64`.
    pub arch: String,
}

fn installed_in(stdout: &str) -> Option<Installed> {
    let info = result_in(stdout)?;
    let arch = info
        .get("arch")?
        .as_str()
        .filter(|arch| matches!(*arch, "x64" | "arm64"))?;
    Some(Installed {
        version: info.get("version")?.as_str()?.to_owned(),
        api_version: info.get("apiVersion")?.as_i64()?,
        storage: info.get("storage")?.as_str()?.to_owned(),
        arch: arch.to_owned(),
    })
}

/// What updating from what the workspace runs to the newest release changes: nothing where it's no newer; an API this app
/// doesn't speak; or, where its API or storage format differs from the workspace's (the updater's own `compatible`), its
/// data.
pub fn change_of(
    installed: &Installed,
    newest: &HostRelease,
    api_version: i64,
) -> WorkspaceUpdateCheck {
    let check = |change| WorkspaceUpdateCheck {
        from: installed.version.clone(),
        to: newest.version.clone(),
        change,
    };
    if !newer(&newest.version, &installed.version) {
        return check(UpdateChange::None);
    }
    if newest.api_version != api_version {
        return check(UpdateChange::Api);
    }
    check(
        if newest.api_version != installed.api_version || newest.storage != installed.storage {
            UpdateChange::Data
        } else {
            UpdateChange::None
        },
    )
}

/// Why the window doesn't update a workspace to a release of another API, and what to do.
pub fn api_line(check: &WorkspaceUpdateCheck, newest: i64, name: &str, api_version: i64) -> String {
    let say = &words().main.app.workspace_update;
    if newest > api_version {
        say.release_needs_newer_app(&check.to, name)
    } else {
        say.release_too_old(&check.to, name)
    }
}

/// Why the workspace couldn't be asked what it runs, as the window says it in a line.
fn unasked(ran: &Ran, name: &str) -> String {
    let say = &words().main.app.workspace_update;
    if code_of(ran) == Some(255) {
        return if SIGN_IN.is_match(&ran.stderr) {
            say.no_sign_in(name)
        } else {
            say.unreachable(name)
        };
    }
    say.version_unsaid(name)
}

fn download_failed(ran: &Ran) -> bool {
    matches!(code_of(ran), Some(code) if code != 0 && code != 255)
        && ran.stderr.contains("could not be downloaded completely")
}

/// How a workspace is reached to update it: its program, arguments and environment.
enum Reach {
    Ssh(SshTarget),
    Wsl(WslTarget),
}

struct Way {
    program: PathBuf,
    reach: Reach,
    environment: Option<HashMap<String, String>>,
}

impl Way {
    fn info(&self) -> Result<Vec<String>, String> {
        match &self.reach {
            Reach::Ssh(target) => ssh_release_info_arguments(target),
            Reach::Wsl(target) => wsl_release_info_arguments(target),
        }
        .map_err(|error| error.message)
    }

    fn update(&self, allow: bool) -> Result<Vec<String>, String> {
        match &self.reach {
            Reach::Ssh(target) => ssh_update_arguments(target, allow),
            Reach::Wsl(target) => wsl_update_arguments(target, allow),
        }
        .map_err(|error| error.message)
    }

    fn options(&self, cancel: &Cancel, timeout: Duration) -> RunOptions<'static> {
        let mut options = RunOptions::new(cancel.clone(), timeout);
        options.environment = self.environment.clone();
        options
    }
}

/// An update under way: what it came to, once it did.
#[derive(Default)]
struct Flight {
    result: Mutex<Option<Result<WorkspaceUpdated, String>>>,
    done: Condvar,
}

/// Makes the person's window the owner of a workspace it updated over SSH.
type Claim<'a> = &'a (dyn Fn(&RemoteWorkspace, &Cancel) + Sync);
/// The newest release, and when it was found.
type Newest = (Instant, HostRelease);

pub struct WorkspaceUpdates<'a> {
    run: Run<'a>,
    /// The ssh the window's own connection runs (`ssh_program`), so the update reaches the workspace as it does.
    program: PathBuf,
    /// wsl.exe, for a workspace in a distro: none off Windows.
    wsl: Option<PathBuf>,
    latest: Latest<'a>,
    cancel: Cancel,
    /// The app's log: what the workspace's updater said, in full, where it didn't update.
    log: Option<&'a (dyn Fn(&str) + Sync)>,
    /// Makes the person's window the owner of a workspace it updated over SSH, where it isn't yet (owner.rs): its service
    /// stops once more for it, and the window reconnects as the person. It never fails.
    claim: Option<Claim<'a>>,
    /// The API version this app speaks.
    api_version: i64,
    running: Mutex<HashMap<String, Arc<Flight>>>,
    newest: Mutex<HashMap<String, Newest>>,
}

impl<'a> WorkspaceUpdates<'a> {
    pub fn new(run: Run<'a>, program: PathBuf, latest: Latest<'a>, cancel: Cancel) -> Self {
        WorkspaceUpdates {
            run,
            program,
            wsl: None,
            latest,
            cancel,
            log: None,
            claim: None,
            api_version: API_VERSION,
            running: Mutex::default(),
            newest: Mutex::default(),
        }
    }

    pub fn wsl(mut self, program: PathBuf) -> Self {
        self.wsl = Some(program);
        self
    }

    pub fn log(mut self, log: &'a (dyn Fn(&str) + Sync)) -> Self {
        self.log = Some(log);
        self
    }

    pub fn claim(mut self, claim: &'a (dyn Fn(&RemoteWorkspace, &Cancel) + Sync)) -> Self {
        self.claim = Some(claim);
        self
    }

    pub fn api_version(mut self, api_version: i64) -> Self {
        self.api_version = api_version;
        self
    }

    fn say(&self, line: &str) {
        if let Some(log) = self.log {
            log(line);
        }
    }

    /// The newest release for an architecture, kept a few minutes; a failed look isn't kept: the next asks again.
    fn newest_for(&self, arch: &str) -> Result<HostRelease, String> {
        let mut kept = self
            .newest
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((at, release)) = kept.get(arch)
            && at.elapsed() < KEPT
        {
            return Ok(release.clone());
        }
        let release = (self.latest)(arch, &self.cancel, LOOK)?;
        kept.insert(arch.to_owned(), (Instant::now(), release.clone()));
        Ok(release)
    }

    fn through(&self, workspace: &RemoteWorkspace) -> Result<Way, String> {
        if let Some(ssh) = workspace.ssh() {
            return Ok(Way {
                program: self.program.clone(),
                reach: Reach::Ssh(ssh.clone()),
                environment: None,
            });
        }
        let unreachable = || {
            words()
                .main
                .app
                .workspace_update
                .unreachable(&workspace.name)
        };
        match (workspace.wsl(), &self.wsl) {
            (Some(target), Some(wsl)) => Ok(Way {
                program: wsl.clone(),
                reach: Reach::Wsl(target.clone()),
                environment: Some(wsl_environment(&process_environment())),
            }),
            (Some(_), None) => Err(unreachable()),
            (None, _) => Err(words().main.app.workspace_connections.only_ssh.to_owned()),
        }
    }

    /// What updating the workspace changes, with the newest release's API version, for saying why where it's another.
    fn look(&self, workspace: &RemoteWorkspace) -> Result<(WorkspaceUpdateCheck, i64), String> {
        let way = self.through(workspace)?;
        let ran = (self.run)(
            &way.program,
            &way.info()?,
            way.options(&self.cancel, Duration::from_secs(60)),
        );
        let installed = if code_of(&ran) == Some(0) {
            installed_in(&ran.stdout)
        } else {
            None
        };
        let Some(installed) = installed else {
            return Err(unasked(&ran, &workspace.name));
        };
        let release = self.newest_for(&installed.arch)?;
        Ok((
            change_of(&installed, &release, self.api_version),
            release.api_version,
        ))
    }

    pub fn check(&self, workspace: &RemoteWorkspace) -> Result<WorkspaceUpdateCheck, String> {
        self.look(workspace).map(|(check, _)| check)
    }

    fn attempt(
        &self,
        workspace: &RemoteWorkspace,
        way: &Way,
        args: &[String],
    ) -> Result<WorkspaceUpdated, String> {
        let mut tried = 1;
        loop {
            let ran = (self.run)(&way.program, args, way.options(&self.cancel, LONGEST));
            if code_of(&ran) != Some(0) {
                self.say(&format!(
                    "Updating {} stopped (exit {}): {}",
                    workspace.name,
                    code_of(&ran).map_or("timed out".to_owned(), |code| code.to_string()),
                    last_units(ran.stderr.trim(), 2_000)
                ));
            }
            if download_failed(&ran) && tried < TRIES && !self.cancel.is_cancelled() {
                tried += 1;
                continue;
            }
            return updated_from(&ran, &workspace.name);
        }
    }

    fn one(
        &self,
        workspace: &RemoteWorkspace,
        way: &Way,
        accept: Option<&str>,
    ) -> Result<WorkspaceUpdated, String> {
        // Where it can't be looked at first, the update goes as it would, and the workspace's updater refuses a new format itself.
        let looked = match self.look(workspace) {
            Ok(looked) => Some(looked),
            Err(error) => {
                self.say(&format!(
                    "What updating {} changes couldn’t be found out: {error}",
                    workspace.name
                ));
                None
            }
        };
        let check = looked.as_ref().map(|(check, _)| check);
        if let Some((check, api)) = &looked
            && check.change == UpdateChange::Api
        {
            return Err(api_line(check, *api, &workspace.name, self.api_version));
        }
        if let Some(check) = check
            && check.change == UpdateChange::Data
            && accept != Some(check.to.as_str())
        {
            return Ok(WorkspaceUpdated::Confirm {
                check: check.clone(),
            });
        }
        let allow = check.is_some_and(|check| check.change == UpdateChange::Data);
        let updated = self.attempt(workspace, way, &way.update(allow)?)?;
        if matches!(updated, WorkspaceUpdated::Applied { .. })
            && workspace.ssh().is_some()
            && let Some(claim) = self.claim
        {
            claim(workspace, &self.cancel);
        }
        Ok(updated)
    }

    /// Updates the workspace, one at a time for each: a second ask, from another thread, waits on the same one.
    pub fn update(
        &self,
        workspace: &RemoteWorkspace,
        accept: Option<&str>,
    ) -> Result<WorkspaceUpdated, String> {
        let flight = {
            let mut running = self
                .running
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(under) = running.get(&workspace.workspace_id) {
                let under = under.clone();
                drop(running);
                let mut result = under
                    .result
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                while result.is_none() {
                    result = under
                        .done
                        .wait(result)
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                }
                return result.clone().expect("a result");
            }
            let way = self.through(workspace)?;
            let flight = Arc::new(Flight::default());
            running.insert(workspace.workspace_id.clone(), flight.clone());
            (flight, way)
        };
        let (flight, way) = flight;
        let result = self.one(workspace, &way, accept);
        self.running
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&workspace.workspace_id);
        *flight
            .result
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(result.clone());
        flight.done.notify_all();
        result
    }
}
