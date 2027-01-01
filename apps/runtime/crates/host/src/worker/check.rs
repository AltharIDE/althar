//! A worker's check of itself (apps/host/src/worker/workerCheck.ts), as its setup ends, after each sign-in, each time its
//! service starts and at the window's Check again: what its agents' sandbox needs shipped and linked where its runs find them,
//! whether bubblewrap starts a namespace there, and where it can't, why and the one command an administrator runs to let it;
//! the tools on its PATH; and each signed-in agent started once, as a run starts it, which says the models it offers. What it
//! finds is kept in `readiness`, which the worker sends the workspace with its hello and heartbeats (agent_readiness.rs).

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use althar_agents::programs::installs::is_executable;
use althar_kit::clock::{Clock as _, SystemClock};
use althar_kit::js;
use futures_util::future::join_all;
use regex::Regex;
use serde::Serialize;

use super::agents::WorkerAgent;
use super::tools::{Platform, Tool, any_tool};
use super::{Failed, Worker, sh_quoted};
use crate::config::private::on_disk;

/// Why a sandbox doesn't start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Problem {
    NoUserNamespaces,
    NoBubblewrap,
    NoSocat,
    Failed,
}

impl Problem {
    fn name(self) -> &'static str {
        match self {
            Self::NoUserNamespaces => "NoUserNamespaces",
            Self::NoBubblewrap => "NoBubblewrap",
            Self::NoSocat => "NoSocat",
            Self::Failed => "Failed",
        }
    }
}

/// Whether its agents' sandbox starts there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Sandbox {
    pub starts: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<Problem>,
    /// The one command an administrator runs to let it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Sandbox {
    fn fails(problem: Problem) -> Self {
        Self {
            starts: false,
            problem: Some(problem),
            fix: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FoundTool {
    pub name: &'static str,
    pub version: String,
}

/// An agent, as a check found it.
pub struct AgentCheck {
    pub id: String,
    pub name: String,
    pub signed_in: bool,
    /// Whether it started, or why not; none where it wasn't tried, as it isn't signed in.
    pub started: Option<Result<(), String>>,
    /// Its models, each by its id and its name.
    pub models: Vec<(String, String)>,
}

pub struct WorkerCheck {
    pub sandbox: Sandbox,
    pub tools: Vec<FoundTool>,
    pub agents: Vec<AgentCheck>,
}

/// The tools a project's files may ask for.
const TOOLS: [&str; 14] = [
    "git", "bun", "node", "npm", "pnpm", "yarn", "uv", "python3", "cargo", "go", "bundle", "ruby",
    "java", "make",
];

const APPARMOR_FILE: &str = "/etc/apparmor.d/althar-worker-bwrap";

/// What keeps a sandbox from starting.
enum Cause {
    AppArmor,
    Clone,
    Max,
}

/// The AppArmor rule newer Ubuntu needs before bubblewrap may make a user namespace: unconfined, with `userns`, for this
/// worker's own bubblewrap alone, at its program folder's releases. As ssh.sh's `sandbox_rule` writes it for a root login.
fn apparmor_rule(program: &str) -> [String; 6] {
    [
        "abi <abi/4.0>,".to_owned(),
        "include <tunables/global>".to_owned(),
        format!("profile althar-worker-bwrap {program}/bundle-*/**/bwrap flags=(unconfined) {{"),
        "  userns,".to_owned(),
        "  include if exists <local/althar-worker-bwrap>".to_owned(),
        "}".to_owned(),
    ]
}

/// What an administrator runs once to let the sandbox start, on one line; none where it can't be said safely.
fn sandbox_fix(cause: &Cause, program: &str) -> Option<String> {
    let (name, value) = match cause {
        Cause::AppArmor => {
            let is_safe = |byte| matches!(byte, b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'_' | b'/' | b'-');
            if !program.starts_with('/') || program.len() < 2 || !program.bytes().all(is_safe) {
                return None;
            }
            let lines = apparmor_rule(program).map(|line| format!("\"{line}\""));
            return Some(format!(
                "sudo sh -c 'printf \"%s\\n\" {} > {APPARMOR_FILE} && apparmor_parser -r {APPARMOR_FILE}'",
                lines.join(" ")
            ));
        }
        Cause::Clone => ("kernel.unprivileged_userns_clone", "1"),
        Cause::Max => ("user.max_user_namespaces", "15000"),
    };
    Some(format!(
        "sudo sh -c 'sysctl -w {name}={value} && printf \"%s\\n\" \"{name}={value}\" > /etc/sysctl.d/60-althar-worker-userns.conf'"
    ))
}

/// The first program by a name that may run, on a PATH.
fn on_path(path: &str, name: &str) -> Option<String> {
    path.split(':')
        .map(|folder| Path::new(folder).join(name).to_string_lossy().into_owned())
        .find(|program| is_executable(program))
}

/// What the kernel says of one of its switches.
fn switched(file: &str, to: &str) -> bool {
    fs::read_to_string(file).is_ok_and(|said| said.trim() == to)
}

fn cause() -> Option<Cause> {
    let apparmor = "/proc/sys/kernel/apparmor_restrict_unprivileged_userns";
    if switched(apparmor, "1") {
        Some(Cause::AppArmor)
    } else if switched("/proc/sys/kernel/unprivileged_userns_clone", "0") {
        Some(Cause::Clone)
    } else if switched("/proc/sys/user/max_user_namespaces", "0") {
        Some(Cause::Max)
    } else {
        None
    }
}

/// A value as one field of a line.
fn field(value: &str) -> String {
    js::trim(&value.replace(['\t', '\n', '\r'], " ")).to_owned()
}

fn sandbox_lines(sandbox: &Sandbox) -> String {
    let state = match sandbox.problem {
        Some(problem) if !sandbox.starts => format!("sandbox\tfails\t{}\n", problem.name()),
        _ => "sandbox\tstarts\n".to_owned(),
    };
    let fix = sandbox.fix.as_deref().filter(|_| !sandbox.starts);
    let fix = fix.map(|fix| format!("fix\t{}\n", field(fix)));
    state + &fix.unwrap_or_default()
}

/// The lines the worker reads (agent_readiness.rs) for the rest of what a check found.
fn rest_lines(tools: &[FoundTool], agents: &[AgentCheck]) -> String {
    let tools = tools
        .iter()
        .map(|tool| format!("tool\t{}\t{}\n", tool.name, field(&tool.version)));
    let models = agents.iter().flat_map(|agent| {
        (agent.models.iter())
            .map(|(id, name)| format!("model\t{}\t{}\t{}\n", agent.id, field(id), field(name)))
    });
    let started = agents.iter().filter_map(|agent| {
        Some(match agent.started.as_ref()? {
            Ok(()) => format!("agent\t{}\tstarts\n", agent.id),
            Err(why) => format!("agent\t{}\tfails\t{}\n", agent.id, field(why)),
        })
    });
    tools.chain(models).chain(started).collect()
}

/// What the file holds, by who writes it: its sandbox and the fix; the programs its workspace's MCP servers start; the rest.
#[derive(Default)]
struct Parts {
    /// When its sandbox was seen, in milliseconds; 0 where the file doesn't say.
    observed: i64,
    sandbox: String,
    programs: String,
    rest: String,
}

impl Parts {
    fn of(kept: &str) -> Self {
        let mut parts = Self::default();
        for line in kept.split('\n').filter(|line| !line.is_empty()) {
            if let Some(observed) = line.strip_prefix("observed\t") {
                let digits = observed.len() <= 16 && observed.bytes().all(|b| b.is_ascii_digit());
                if digits && parts.observed == 0 {
                    parts.observed = observed.parse().unwrap_or(0);
                }
                continue;
            }
            let part = match line.split_once('\t') {
                Some(("sandbox" | "fix", _)) => &mut parts.sandbox,
                Some(("program", _)) => &mut parts.programs,
                _ => &mut parts.rest,
            };
            part.push_str(line);
            part.push('\n');
        }
        parts
    }

    fn text(&self) -> String {
        let Self {
            observed,
            sandbox,
            programs,
            rest,
        } = self;
        format!("observed\t{observed}\n{sandbox}{rest}{programs}")
    }
}

/// What a check writes, over what the file holds: its sandbox as it saw it at `observed`, unless the file holds a newer
/// check's, which stands; and the rest where it has it. The newest sight of the sandbox wins, whichever check ends last.
fn published(kept: &str, sandbox: &str, observed: i64, rest: Option<&str>) -> String {
    let mut parts = Parts::of(kept);
    if parts.observed <= observed {
        parts.observed = observed;
        sandbox.clone_into(&mut parts.sandbox);
    }
    if let Some(rest) = rest {
        rest.clone_into(&mut parts.rest);
    }
    parts.text()
}

/// How long a lock may stand before it is taken for one a check left as it died.
const STALE: Duration = Duration::from_secs(30);

/// A file made only where there is none, held by one check at a time, of whichever process.
struct Lock(PathBuf);

impl Lock {
    fn held(path: PathBuf) -> io::Result<Self> {
        loop {
            let mut options = fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            match options.open(&path) {
                Ok(_) => return Ok(Self(path)),
                Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
                Err(_) => {}
            }
            let made = fs::metadata(&path).and_then(|found| found.modified());
            let age = made.ok().and_then(|made| made.elapsed().ok());
            if age.is_some_and(|age| age > STALE) {
                let _ = fs::remove_file(&path);
            } else {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Written beside and renamed over, so the worker never reads half of it.
fn write_at_once(path: &Path, text: &str, mode: u32) -> io::Result<()> {
    let mut next = path.as_os_str().to_owned();
    next.push(format!(".{}", std::process::id()));
    fs::write(&next, text)?;
    #[cfg(unix)]
    fs::set_permissions(&next, std::os::unix::fs::PermissionsExt::from_mode(mode))?;
    let _ = mode;
    fs::rename(&next, path)
}

/// Changes what the worker reads, holding its lock: a check beside it can't write between this one's read and its write.
async fn publish(
    folder: &Path,
    change: impl FnOnce(&str) -> String + Send + 'static,
) -> Result<(), Failed> {
    let file = folder.join("readiness");
    let written = on_disk(move || {
        let _held = Lock::held(folder_lock(&file))?;
        let kept = fs::read_to_string(&file).ok();
        let text = change(kept.as_deref().unwrap_or_default());
        if kept.as_ref() == Some(&text) {
            return Ok(());
        }
        write_at_once(&file, &text, 0o600)
    });
    Ok(written.await.map_err(|error: io::Error| error)?)
}

fn folder_lock(file: &Path) -> PathBuf {
    file.with_extension("lock")
}

/// Why an agent couldn't start, in a line: its own words where it gave some, short.
fn start_problem(said: &str) -> String {
    let line = said.split('\n').find(|line| !js::trim(line).is_empty());
    match line {
        None => "It couldn’t start.".to_owned(),
        Some(line) if line.encode_utf16().count() > 300 => {
            format!("{}…", js::slice(line, 0, 299))
        }
        Some(line) => line.to_owned(),
    }
}

impl Worker {
    /// Whether bubblewrap starts a namespace for this worker's runs: the first on their PATH, in a user unit as their agents
    /// run, with no new privileges. Where it doesn't, the kernel's own switches say why, and what lets it.
    async fn check_sandbox(&self, path: &str) -> Sandbox {
        let Some(bwrap) = on_path(path, "bwrap") else {
            return Sandbox::fails(Problem::NoBubblewrap);
        };
        if on_path(path, "socat").is_none() {
            return Sandbox::fails(Problem::NoSocat);
        }
        let unit = "/usr/bin/systemd-run";
        let tried = self.registry().bwrap_try().iter().map(String::as_str);
        let mut words: Vec<&str> = vec![&bwrap];
        if is_executable(unit) {
            let options = [
                "--user",
                "--quiet",
                "--wait",
                "--pipe",
                "--collect",
                "--property=NoNewPrivileges=yes",
                "--",
            ];
            words = [&[unit][..], &options, &[&bwrap]].concat();
        }
        words.extend(tried);
        let within = Duration::from_secs(20);
        if self.ran(words[0], &words[1..], Some(path), within).await.ok {
            return Sandbox {
                starts: true,
                problem: None,
                fix: None,
            };
        }
        let Some(cause) = cause() else {
            return Sandbox::fails(Problem::Failed);
        };
        Sandbox {
            fix: sandbox_fix(&cause, &self.program.to_string_lossy()),
            ..Sandbox::fails(Problem::NoUserNamespaces)
        }
    }

    /// Each of the checked tools on the PATH, with the version it says.
    async fn check_tools(&self, path: &str) -> Vec<FoundTool> {
        let version = Regex::new(r"[0-9]+\.[0-9]+(?:\.[0-9]+)?(?:[-+][0-9A-Za-z.]+)?").ok();
        let asked = TOOLS.map(async |name| {
            let program = on_path(path, name)?;
            let arg = match name {
                "go" => "version",
                "java" => "-version",
                _ => "--version",
            };
            let within = Duration::from_secs(5);
            let ran = self.ran(&program, &[arg], Some(path), within).await;
            let said = format!("{}\n{}", ran.stdout, ran.stderr);
            let version = version.as_ref().and_then(|version| version.find(&said));
            let version = version.map_or("unknown", |version| version.as_str());
            Some(FoundTool {
                name,
                version: version.to_owned(),
            })
        });
        join_all(asked).await.into_iter().flatten().collect()
    }

    /// The whole check: the sandbox, the tools, and each agent signed in, by `tried`, started once with the sandbox as it was
    /// found. Kept in `readiness`: the sandbox as soon as it is seen, which `seen` hears too, so a fix shows before the agents
    /// have started.
    pub(super) async fn check_worker(
        &self,
        agents: &[WorkerAgent],
        tried: &HashSet<String>,
        seen: impl FnOnce(&Sandbox),
    ) -> Result<WorkerCheck, Failed> {
        let path = self.worker_path(&self.current());
        let sandbox = self.check_sandbox(&path).await;
        let observed = SystemClock.now_millis();
        let lines = sandbox_lines(&sandbox);
        let first = lines.clone();
        publish(&self.folder, move |kept| {
            published(kept, &first, observed, None)
        })
        .await?;
        seen(&sandbox);
        let tools = self.check_tools(&path).await;
        let mut found = Vec::new();
        // One at a time: a small worker starts one agent's program at once, as it runs one task.
        for agent in agents {
            let id = agent.id().to_owned();
            let signed_in = tried.contains(&id);
            let started = match signed_in {
                true => Some(self.start_once(&id, &path, sandbox.starts).await),
                false => None,
            };
            let (started, models) = match started {
                None => (None, Vec::new()),
                Some(Ok(models)) => (Some(Ok(())), models),
                Some(Err(said)) => (Some(Err(start_problem(&said))), Vec::new()),
            };
            found.push(AgentCheck {
                id,
                name: agent.agent.name.clone(),
                signed_in,
                started,
                models,
            });
        }
        let rest = rest_lines(&tools, &found);
        publish(&self.folder, move |kept| {
            published(kept, &lines, observed, Some(&rest))
        })
        .await?;
        Ok(WorkerCheck {
            sandbox,
            tools,
            agents: found,
        })
    }
}

/// The most programs a worker is asked for, and says where it has.
pub const MOST_PROGRAMS: usize = 32;

/// Whether a program an MCP server starts is named as the workspace names one: a bare name, or an absolute path.
pub fn is_server_program(name: &str) -> bool {
    let units = name.encode_utf16().count();
    if let Some(rest) = name.strip_prefix('/') {
        let plain = |char: char| char >= ' ' && char != '\x7f';
        return !rest.is_empty() && units <= 1024 && rest.chars().all(plain);
    }
    let named =
        |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'+' | b'-');
    name.starts_with(|first: char| first.is_ascii_alphanumeric())
        && units <= 64
        && name.bytes().all(named)
}

/// The package runners a worker installs itself where one of its workspace's MCP servers starts one it lacks, by the tool each
/// comes with.
fn tool_of(runner: &str) -> Option<Tool> {
    match runner {
        "node" | "npm" | "npx" => Some(Tool::Node),
        "bun" | "bunx" => Some(Tool::Bun),
        "pnpm" | "pnpx" => Some(Tool::Pnpm),
        "uv" | "uvx" => Some(Tool::Uv),
        _ => None,
    }
}

/// Where a worker has a program its workspace's MCP servers start; none where it isn't there.
#[derive(Clone)]
pub struct ServerProgram {
    pub name: String,
    pub path: Option<String>,
}

fn program_lines(found: &[ServerProgram], kept: &str) -> String {
    let asked: HashSet<&str> = found.iter().map(|one| one.name.as_str()).collect();
    let lines = found.iter().map(|ServerProgram { name, path }| match path {
        None => format!("program\t{name}\tmissing\n"),
        Some(path) => format!("program\t{name}\tat\t{path}\n"),
    });
    // What was found before of programs not asked for now stays, after these: a workspace started again asks for those its
    // sessions start, a few at a time.
    let earlier = kept.lines().filter(|line| {
        let name = line.split('\t').nth(1).unwrap_or_default();
        !asked.contains(name)
    });
    let earlier = earlier.take(MOST_PROGRAMS.saturating_sub(found.len()));
    lines
        .chain(earlier.map(|line| format!("{line}\n")))
        .collect()
}

impl Worker {
    /// Installs the tool a package runner comes with, and writes a script of its own that puts that tool's folder first on its
    /// PATH, so it runs on the Node it came with: the script's path.
    async fn install_runner(&self, runner: &str, tool: Tool) -> Result<String, Failed> {
        let platform = Platform::of(&self.computer);
        let bin = any_tool(&self.folder.join("tools"), tool, platform, &self.web).await?;
        let program = bin.join(runner).to_string_lossy().into_owned();
        if !is_executable(&program) {
            let words = format!("{runner} isn’t in what was installed.");
            return Err(Failed::new("Failed", words));
        }
        let scripts = self.folder.join("programs");
        super::made_folder(&scripts)?;
        let script = scripts.join(runner);
        let (bin, program) = (sh_quoted(&bin.to_string_lossy()), sh_quoted(&program));
        let text = format!("#!/bin/sh\nPATH={bin}:\"$PATH\"\nexec {program} \"$@\"\n");
        write_at_once(&script, &text, 0o700)?;
        Ok(script.to_string_lossy().into_owned())
    }

    /// Where the worker has each program its workspace's MCP servers start, as the workspace asks with its heartbeats: an
    /// absolute path where it is there, else by its name on the runs' PATH. A package runner it lacks is installed into the
    /// worker's own folder, without root. Anything else it lacks is said as missing. Kept in `readiness`, which the whole check
    /// keeps.
    pub(super) async fn check_programs(
        &self,
        programs: &[String],
    ) -> Result<Vec<ServerProgram>, Failed> {
        let path = self.worker_path(&self.current());
        let mut found: Vec<ServerProgram> = Vec::new();
        for name in programs {
            if found.iter().any(|one| one.name == *name) || !is_server_program(name) {
                continue;
            }
            let runner = name.trim_end_matches('/').rsplit('/').next();
            let runner = runner.unwrap_or_default();
            let at = match name.starts_with('/') && is_executable(name) {
                true => Some(name.clone()),
                false => on_path(&path, runner),
            };
            let at = match (at, tool_of(runner)) {
                (None, Some(tool)) => match self.install_runner(runner, tool).await {
                    Ok(script) => Some(script),
                    Err(error) => {
                        let why = error.message;
                        self.journal(&format!("Couldn’t install {runner}: {why}"));
                        None
                    }
                },
                (at, _) => at,
            };
            found.push(ServerProgram {
                name: name.clone(),
                path: at,
            });
        }
        let said = found.clone();
        publish(&self.folder, move |kept| {
            let mut parts = Parts::of(kept);
            parts.programs = program_lines(&said, &parts.programs);
            parts.text()
        })
        .await?;
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_sight_of_the_sandbox_stands_and_what_others_wrote_stays() {
        let kept = "observed\t20\nsandbox\tstarts\ntool\tgit\t2.1\nprogram\tnpx\tat\t/x/npx\n";
        let older = published(
            kept,
            "sandbox\tfails\tFailed\n",
            10,
            Some("tool\tgit\t2.2\n"),
        );
        assert_eq!(
            older,
            "observed\t20\nsandbox\tstarts\ntool\tgit\t2.2\nprogram\tnpx\tat\t/x/npx\n"
        );
        let newer = published(kept, "sandbox\tfails\tFailed\nfix\tit\n", 30, None);
        assert_eq!(
            newer,
            "observed\t30\nsandbox\tfails\tFailed\nfix\tit\ntool\tgit\t2.1\nprogram\tnpx\tat\t/x/npx\n"
        );
        // A file from before checks said when.
        assert_eq!(
            published("sandbox\tstarts\n", "sandbox\tstarts\n", 5, None),
            "observed\t5\nsandbox\tstarts\n"
        );
    }

    #[test]
    fn a_program_asked_for_before_stays_beside_those_asked_for_now() {
        let found = [ServerProgram {
            name: "npx".to_owned(),
            path: None,
        }];
        let kept = "program\tnpx\tat\t/x/npx\nprogram\tuvx\tat\t/x/uvx\n";
        let lines = program_lines(&found, kept);
        assert_eq!(lines, "program\tnpx\tmissing\nprogram\tuvx\tat\t/x/uvx\n");
    }

    #[test]
    fn a_program_is_a_bare_name_or_an_absolute_path() {
        for name in ["npx", "python3.12", "/opt/a tool/run", "/é"] {
            assert!(is_server_program(name), "{name}");
        }
        for name in ["", "/", "./run", "-x", "a b", "/a\tb", "é", &"a".repeat(65)] {
            assert!(!is_server_program(name), "{name}");
        }
    }

    #[test]
    fn a_command_for_an_administrator_is_said_only_where_it_is_safe_to_copy() {
        let fix = sandbox_fix(
            &Cause::AppArmor,
            "/home/me/.local/share/althar-worker-program",
        );
        assert!(fix.unwrap().starts_with(
            "sudo sh -c 'printf \"%s\\n\" \"abi <abi/4.0>,\" \"include <tunables/global>\" \"profile althar-worker-bwrap /home/me"
        ));
        assert_eq!(sandbox_fix(&Cause::AppArmor, "/home/it's me/x"), None);
        assert_eq!(
            sandbox_fix(&Cause::Clone, "/x").unwrap(),
            "sudo sh -c 'sysctl -w kernel.unprivileged_userns_clone=1 && printf \"%s\\n\" \"kernel.unprivileged_userns_clone=1\" > /etc/sysctl.d/60-althar-worker-userns.conf'"
        );
    }

    #[test]
    fn a_lock_a_check_left_is_waited_for_and_gone_with_its_holder() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("readiness.lock");
        let held = Lock::held(path.clone()).unwrap();
        let other = std::thread::spawn({
            let path = path.clone();
            move || drop(Lock::held(path).unwrap())
        });
        std::thread::sleep(Duration::from_millis(50));
        assert!(!other.is_finished());
        drop(held);
        other.join().unwrap();
        assert!(!path.exists());
    }
}
