//! A worker, set up from the window (apps/host/src/setup/workerSetup.ts; ADR-103): a signed worker release, published beside the
//! workspace's. Nobody types any of this. The window's SSH setup runs it on the worker (`bootstrap/ssh.sh`'s `worker-`
//! operations), its services and the worker itself (apps/worker) run it, and a machine without SSH runs `join` with a one-time
//! code. Each prints JSON lines the window reads.
//!
//! - `install`, `enroll`, `join`, `reach` ([`setup`]): its release, its own key, what its workspace gave it, and its services.
//! - `agents`, `sign-in`, `prepare` ([`agents`], [`signing_in`]): the agents it runs, and their programs.
//! - `check`, `sandbox`, `programs` ([`check`]), and `tools` ([`tools`]).
//! - `update` ([`update`]): the release its workspace names as the worker connects on another.

mod agents;
pub mod check;
pub mod reach;
mod setup;
mod signing_in;
pub mod tools;
mod units;
mod update;

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use althar_agents::processes::Processes;
use althar_agents::registry::{Adapters, Registry, Sandbox};
use althar_agents::system::{Computer, Variables};
use althar_kit::background::Background;
use althar_kit::files::{private_directory, read_private, write_private};
use althar_kit::machine::spawner::{Command, Lanes, Spawner};
use althar_rt_place::agents::installs::{Installs, InstallsOptions};
use althar_web::Web;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Serialize;
use serde_json::Value;

use crate::config::error::HostError;
use check::{MOST_PROGRAMS, is_server_program};
use tools::{Platform, install_tools};

/// Why a command of a worker's didn't do what it was to.
#[derive(Debug)]
pub struct Failed {
    pub code: String,
    /// What the person reads.
    pub message: String,
    /// The step it failed at, where that isn't the command's own.
    step: Option<&'static str>,
}

impl Failed {
    pub(crate) fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            step: None,
        }
    }

    fn at(self, step: &'static str) -> Self {
        let step = Some(step);
        Self { step, ..self }
    }
}

impl From<HostError> for Failed {
    fn from(error: HostError) -> Self {
        Self::new(format!("{:?}", error.code), error.message)
    }
}

impl From<std::io::Error> for Failed {
    fn from(error: std::io::Error) -> Self {
        let code = match error.kind() {
            std::io::ErrorKind::NotFound => "ENOENT",
            std::io::ErrorKind::PermissionDenied => "EACCES",
            std::io::ErrorKind::AlreadyExists => "EEXIST",
            std::io::ErrorKind::StorageFull => "ENOSPC",
            _ => "Failed",
        };
        Self::new(code, error.to_string())
    }
}

/// Where a command says what it does, a line at a time.
#[derive(Clone)]
pub struct Out(Arc<dyn Fn(&str) + Send + Sync>);

impl Out {
    pub fn new(hears: impl Fn(&str) + Send + Sync + 'static) -> Self {
        Self(Arc::new(hears))
    }

    fn nowhere() -> Self {
        Self::new(|_| {})
    }

    fn say(&self, text: &str) {
        (self.0)(text);
    }

    fn line(&self, line: Line) {
        self.say(&(line.0 + "}\n"));
    }
}

/// A line of JSON the window reads: each field as it is given, in that order.
struct Line(String);

impl Line {
    fn step(step: &str) -> Self {
        Self(r#"{"protocol":1"#.to_owned()).with("step", step)
    }

    fn state(step: &str, state: &str) -> Self {
        Self::step(step).with("state", state)
    }

    fn with(mut self, name: &str, value: impl Serialize) -> Self {
        // Texts, numbers and lists of them: it always writes.
        let value = serde_json::to_string(&value).unwrap_or_default();
        self.0.push_str(&format!(",\"{name}\":{value}"));
        self
    }

    fn maybe(self, name: &str, value: Option<impl Serialize>) -> Self {
        match value {
            Some(value) => self.with(name, value),
            None => self,
        }
    }
}

/// A word as a shell takes it whole.
fn sh_quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// A folder of this account's alone where it isn't there yet; one that is there is left as it is.
fn made_folder(path: &Path) -> std::io::Result<()> {
    let mut made = std::fs::DirBuilder::new();
    made.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut made, 0o700);
    made.create(path)
}

/// A program this ran, over.
struct Ran {
    /// It ended well, in its time.
    ok: bool,
    stdout: String,
    stderr: String,
    /// Why it didn't, as Node says it.
    why: String,
    /// The system's code, where it didn't start.
    code: Option<String>,
}

/// What a worker's commands stand on: its folders, the release they run from, and this computer.
pub struct Worker {
    /// What it keeps: its key, its enrollment, its agents and what it found.
    folder: PathBuf,
    /// Its releases, `current` the one it runs.
    program: PathBuf,
    /// Its user's systemd units.
    units: PathBuf,
    /// The release this runs from.
    running: PathBuf,
    version: String,
    computer: Arc<Computer>,
    registry: Registry,
    web: Web,
    spawner: Arc<dyn Spawner>,
    background: Background,
    processes: Processes,
    out: Out,
}

impl Worker {
    /// This computer's worker, for a release of `version` that runs from `running`.
    pub fn here(running: PathBuf, version: String, web: Web, out: Out) -> Result<Self, Failed> {
        let computer = Arc::new(Computer::here());
        let under = |name: &str, usual: &[&str]| match computer.env.said(name) {
            Some(folder) => PathBuf::from(folder),
            None => [&computer.home]
                .into_iter()
                .map(String::as_str)
                .chain(usual.iter().copied())
                .collect(),
        };
        let data = under("XDG_DATA_HOME", &[".local", "share"]);
        let config = under("XDG_CONFIG_HOME", &[".config"]);
        let background = Background::new(althar_kit::clock::SystemClock::shared());
        Ok(Self {
            folder: data.join("althar-worker"),
            program: data.join("althar-worker-program"),
            units: config.join("systemd").join("user"),
            registry: registry(&computer, &running, None)?,
            processes: Processes::new(&background, computer.env.clone()),
            spawner: Arc::new(Lanes::new()),
            running,
            version,
            computer,
            web,
            background,
            out,
        })
    }

    fn registry(&self) -> &Registry {
        &self.registry
    }

    /// The release the worker runs, by the link that names it.
    fn current(&self) -> PathBuf {
        self.program.join("current")
    }

    /// The release it runs, where it really is; none where there is none yet.
    fn current_release(&self) -> Option<PathBuf> {
        std::fs::canonicalize(self.current()).ok()
    }

    /// The folders a worker's runs find programs in, as the worker puts them (apps/worker/src/agent_setup.rs), without those
    /// of tools installed for one run: what it ships for its agents' sandbox first, then the person's own folders, then the
    /// system's, and last its own Node.
    fn worker_path(&self, current: &Path) -> String {
        let home = Path::new(&self.computer.home);
        let mut folders = vec![self.folder.join("bin")];
        folders.extend([".local", ".bun", ".cargo"].map(|own| home.join(own).join("bin")));
        folders.extend(["/usr/local/bin", "/usr/bin", "/bin"].map(PathBuf::from));
        folders.push(current.join("node").join("bin"));
        let folders: Vec<_> = folders
            .iter()
            .map(|folder| folder.to_string_lossy())
            .collect();
        folders.join(":")
    }

    /// The programs of the agents a worker has: its own folder for what Althar downloads, and for the person's own, the
    /// worker's PATH and the usual places.
    fn installs(&self) -> Installs {
        let path = [("PATH", self.worker_path(&self.current()))];
        Installs::new(InstallsOptions {
            root: Some(self.folder.join("programs").to_string_lossy().into_owned()),
            dirs: Some(althar_agents::programs::installs::usual_dirs(
                &self.computer,
            )),
            computer: Arc::new(Computer {
                env: path.into_iter().collect(),
                ..(*self.computer).clone()
            }),
            on_device: None,
            downloads: Arc::new(self.web.clone()),
            spawner: self.spawner.clone(),
            clock: self.background.clock().clone(),
        })
    }

    /// A file of the worker's own, without the space around what it holds; none where there is none.
    fn kept(&self, name: &str, most: usize) -> Result<Option<String>, Failed> {
        let kept = read_private(&self.folder.join(name), most).map_err(HostError::from)?;
        Ok(kept.map(|kept| String::from_utf8_lossy(&kept).into_owned()))
    }

    /// Keeps a file of the worker's own, whole or not at all.
    fn keep(&self, name: &str, holds: &str) -> Result<(), Failed> {
        Ok(write_private(&self.folder.join(name), holds.as_bytes())?)
    }

    fn private(&self, path: &Path) -> Result<PathBuf, Failed> {
        Ok(private_directory(path).map_err(HostError::from)?)
    }

    /// Writes to whoever reads this command's errors.
    fn journal(&self, words: &str) {
        let _ = writeln!(std::io::stderr(), "{words}");
    }

    /// Runs a program to its end, or for `within` at most, in this process's environment, on `path` where it is given one.
    async fn ran(&self, program: &str, args: &[&str], path: Option<&str>, within: Duration) -> Ran {
        let mut command = Command::new(program).args(args);
        let env: Variables = match path {
            Some(path) => (self.computer.env.clone()).with(&[("PATH", path)].into_iter().collect()),
            None => self.computer.env.clone(),
        };
        command.env = (env.iter())
            .map(|(name, value)| (name.into(), value.into()))
            .collect();
        command.detached = true;
        let started = self.spawner.start(command);
        let ended = started.ended_within(|| tokio::time::sleep(within)).await;
        let said = format!("Command failed: {}", [&[program], args].concat().join(" "));
        let Some(ended) = ended else {
            return Ran {
                ok: false,
                stdout: String::new(),
                stderr: String::new(),
                why: said,
                code: None,
            };
        };
        let ok = ended.error.is_none() && ended.code == Some(0) && !ended.over;
        let (why, code) = match ended.error {
            Some(error) => (error.message, error.code),
            None => (format!("{said}\n{}", ended.stderr), None),
        };
        Ran {
            ok,
            stdout: ended.stdout,
            stderr: ended.stderr,
            why,
            code,
        }
    }

    /// `systemctl --user` with these arguments: what it printed.
    async fn systemctl(&self, args: &[&str]) -> Result<String, Failed> {
        let args = [&["--user"], args].concat();
        let ran = self
            .ran("systemctl", &args, None, Duration::from_secs(30))
            .await;
        match ran.ok {
            true => Ok(ran.stdout),
            false => Err(Failed::new(
                ran.code.unwrap_or_else(|| "Failed".to_owned()),
                ran.why,
            )),
        }
    }
}

/// The agents as a release has them: their adapters, on its Node; `starts`, whether their sandbox is known to.
pub(crate) fn registry(
    computer: &Computer,
    release: &Path,
    starts: Option<bool>,
) -> Result<Registry, Failed> {
    let node = release.join("node").join("bin").join("node");
    let adapters = Adapters::new(node.to_string_lossy(), release);
    let sandbox = starts.map_or_else(Sandbox::default, Sandbox::found);
    let registry = Registry::with_sandbox(computer.clone(), adapters, sandbox);
    registry.map_err(|error| Failed::new("Failed", error.to_string()))
}

/// What a command was given by a name, and all it was given.
struct Args<'a>(&'a [String]);

impl Args<'_> {
    fn flag(&self, name: &str) -> Option<&str> {
        let at = self.0.iter().position(|arg| arg == name)?;
        self.0.get(at + 1).map(String::as_str)
    }

    fn or_empty(&self, name: &str) -> &str {
        self.flag(name).unwrap_or_default()
    }
}

fn is_worker(id: &str) -> bool {
    althar_rt_reach::encoded::is_id(id, "wrk")
}

fn is_agent(id: &str) -> bool {
    let named = |byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-');
    (1..=48).contains(&id.len())
        && !id.starts_with(|first: char| !first.is_ascii_lowercase())
        && id.bytes().all(named)
}

fn invalid(words: &str) -> Failed {
    Failed::new("InvalidRequest", words)
}

impl Worker {
    /// What a command came to: what it ends with.
    async fn command(&self, command: &str, rest: &[String]) -> Result<u8, Failed> {
        let args = Args(rest);
        match command {
            "install" => self.install(args.or_empty("--program"))?,
            "enroll" => {
                let grant = URL_SAFE_NO_PAD.decode(args.or_empty("--grant").trim_end_matches('='));
                let grant = grant.map_err(|error| Failed::new("Failed", error.to_string()))?;
                let grant: Value = serde_json::from_slice(&grant)
                    .map_err(|error| Failed::new("Failed", error.to_string()))?;
                // The computer this was set up from, where that is the workspace: first, on the workspace's worker port.
                let first = match (args.or_empty("--first"), grant["port"].as_f64()) {
                    ("", _) | (_, None) => Vec::new(),
                    (host, Some(port)) if host.contains(':') => vec![format!("[{host}]:{port}")],
                    (host, Some(port)) => vec![format!("{host}:{port}")],
                };
                self.enroll(&grant, &first).await?;
            }
            "join" => {
                self.join(args.or_empty("--code"), args.or_empty("--name"))
                    .await?
            }
            "agents" => self.list_agents().await?,
            "sign-in" => {
                let by_device = args.flag("--way") == Some("device");
                self.sign_in(args.or_empty("--agent"), by_device).await?;
            }
            "update" => self.update().await?,
            "check" => {
                let wanted = match rest {
                    [flag, wanted @ ..] if flag == "--agents" => wanted,
                    _ => &[],
                };
                if wanted.len() > 32 || !wanted.iter().all(|id| is_agent(id)) {
                    let words = "The workspace asked for an invalid agent list.";
                    return Err(invalid(words).at("check"));
                }
                return Ok(u8::from(!self.check_wanted(wanted).await?));
            }
            "reach" => {
                let worker = args.flag("--worker");
                if worker.is_some_and(|worker| !is_worker(worker)) {
                    return Err(invalid("That isn’t a worker.").at("reach"));
                }
                // Each address after --add, whatever other flags come among them.
                let at = rest.iter().position(|arg| arg == "--add");
                let added = at.map_or(&[][..], |at| &rest[at + 1..]);
                let added = added.iter().filter(|one| !one.starts_with("--"));
                self.reach(&added.cloned().collect::<Vec<_>>(), worker)
                    .await?;
            }
            "prepare" => {
                self.prepare_agents(&[]).await?;
            }
            "version" => self.out.line(
                Line::state("version", "done")
                    .with("version", &self.version)
                    .with("arch", &self.computer.arch),
            ),
            "sandbox" => self.allow_sandbox().await?,
            "programs" => {
                if rest.len() > MOST_PROGRAMS || !rest.iter().all(|name| is_server_program(name)) {
                    let words = "The workspace asked for an invalid program.";
                    return Err(invalid(words).at("programs"));
                }
                let found = self.check_programs(rest).await?;
                let said: Vec<Value> = (found.iter())
                    .map(|one| serde_json::json!({ "found": one.path.is_some(), "name": one.name }))
                    .collect();
                self.out
                    .line(Line::state("programs", "done").with("found", said));
                // One that isn't there makes the worker look again sooner.
                return Ok(u8::from(found.iter().any(|one| one.path.is_none())));
            }
            "tools" => {
                let platform = Platform::of(&self.computer);
                let root = self.folder.join("tools");
                let done = install_tools(&root, rest, platform, &self.web, &self.out).await;
                // Plain lines, which the worker keeps as its setup's output.
                if let Err(error) = done {
                    self.out.say(&format!("{}\n", error.message));
                    return Ok(1);
                }
            }
            _ => {
                let line = Line::state("worker", "failed").with("code", "InvalidRequest");
                self.out
                    .line(line.with("message", "Unknown worker command."));
                return Ok(64);
            }
        }
        Ok(0)
    }
}

/// `worker …`: what a command ends with, having said why it failed. A code's `join` is run by the person in a terminal, who
/// reads its failure as a plain line too.
pub async fn run(worker: &Worker, args: &[String]) -> u8 {
    let (command, rest) = match args {
        [] => (None, args),
        [command, rest @ ..] => (Some(command.as_str()), rest),
    };
    match worker.command(command.unwrap_or_default(), rest).await {
        Ok(code) => code,
        Err(error) => {
            let step = error.step.or(command).unwrap_or("worker");
            let line = Line::state(step, "failed").with("code", &error.code);
            worker.out.line(line.with("message", &error.message));
            if command == Some("join") {
                worker.journal(&format!("\n{}", error.message));
            }
            1
        }
    }
}
