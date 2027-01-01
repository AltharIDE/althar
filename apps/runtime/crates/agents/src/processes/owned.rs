//! An agent process Althar owns (`process.ts`; docs/architecture/02). Stopping it reaches every process it started, in
//! stages: asked where the platform can ask, a grace period, then killed, and anything still alive after that is said.
//! It is never found by name or by a pid that may have been reused: what holds it is the only way in, and its pid isn't
//! given back to the system before its tree has been stopped.
//!
//! No path leaves it running: let go of without being stopped, by a failure, a panic or work cut short, its whole tree
//! is killed at once; and where its launch asks (`stop_with_owner`), its group is killed when Althar itself is.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::Duration;

use althar_kit::background::{Background, Scope, Work};
use althar_kit::js::Decoder;
#[cfg(target_os = "linux")]
use althar_kit::machine::groups::cgroups::{ResourceGroup, ResourceGroups};
use althar_kit::machine::groups::{Reach as _, StopReport, Tree, TreeOptions, TreeSignal};
use althar_kit::machine::spawner::{StartError, exit_of};
use tokio::io::AsyncReadExt as _;
use tokio::process::{ChildStderr, ChildStdin, ChildStdout};
use tokio::sync::watch;

use super::environment::{child_environment, environment_digest, sha256, started_with};
use super::removal::clean_up;
use crate::failures::AgentStartFailed;
use crate::registry::{LaunchSpec, StartsIn};
use crate::system::Variables;

/// How a process went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProcessExit {
    /// Its exit code; none where a signal ended it.
    pub code: Option<i64>,
    /// The signal that ended it.
    pub signal: Option<String>,
    /// Why it went, in words to show, where Althar knows better than its exit says: its worker came back without it, say.
    pub reason: Option<String>,
}

/// Which way a chunk of the protocol went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// From Althar to the agent.
    ToAgent,
    /// From the agent to Althar.
    FromAgent,
}

/// One chunk of the raw protocol, numbered in the order it crossed, in either direction.
#[derive(Clone, PartialEq, Eq)]
pub struct CapturedFrame {
    /// Its number, from 1.
    pub sequence: u64,
    /// Which way it went.
    pub direction: Direction,
    /// What it is.
    pub bytes: Vec<u8>,
}

/// Called with every chunk of the raw protocol (docs/architecture/07).
pub type Capture = Arc<dyn Fn(CapturedFrame) + Send + Sync>;

/// Called with everything the process writes to stderr, as it comes and with its pid, for the app's log of agents; and
/// once more, with nothing and true, as its stderr ends.
pub type Told = Arc<dyn Fn(&str, u32, bool) + Send + Sync>;

/// How a process is started.
#[derive(Clone, Default)]
pub struct SpawnOptions {
    /// What hears its stderr.
    pub stderr: Option<Told>,
    /// On Unix, ties its group to a pipe that closes if Althar dies.
    pub stop_with_owner: bool,
    /// Agents' work, below what the person waits on, so Althar's window, and every other app, answers while agents build
    /// and test. What the process starts takes it from it.
    pub background: bool,
    /// Gives it all of the environment Althar runs in, as the person's own terminal would, and these over its own: a
    /// sign-in, in an account's home. It starts where the device has it, not in the folder.
    pub in_full: Option<Variables>,
}

/// How much of what a process wrote to its stderr is kept, for diagnostics.
const STDERR_KEPT: usize = 8_192;

/// How long a stopped process is given to be reaped.
const REAPED: Duration = Duration::from_secs(2);

/// Waits, in the command's own group, for Althar's end of descriptor 3 to close, then kills the group, even if the
/// command itself has already exited. The command keeps its pid and its own three descriptors.
#[cfg(unix)]
const WATCH_OWNER: &str = r#"
(
  IFS= read -r _ <&3
  kill -KILL "-$$"
) </dev/null >/dev/null 2>&1 &
exec "$@" 3<&-
"#;

/// Where the runtime starts the processes it owns.
#[derive(Clone)]
pub struct Processes {
    background: Background,
    parent: Arc<Variables>,
    owners: Arc<Owners>,
    /// Agents run below what the person waits on.
    agents_behind: bool,
    #[cfg(target_os = "linux")]
    groups: ResourceGroups,
}

/// One scheduling identity for every command of a worker, apart from those of an earlier runtime.
struct Owners {
    instance: String,
    anonymous: Mutex<u64>,
}

impl Owners {
    fn of(&self, env: &Variables) -> String {
        let worker = env.get("ALTHAR_WORKER").or_else(|| env.get("ALTHAR_WORK"));
        let worker = worker.map(str::to_owned).unwrap_or_else(|| {
            let mut made = self
                .anonymous
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            *made += 1;
            format!("anonymous-{made}")
        });
        let mut name = sha256(&format!("{}:{worker}", self.instance));
        name.truncate(32);
        name
    }
}

impl Processes {
    /// Processes whose environment comes of `parent`, the one Althar runs in.
    pub fn new(background: &Background, parent: Variables) -> Self {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos());
        Self {
            background: background.clone(),
            parent: Arc::new(parent),
            owners: Arc::new(Owners {
                instance: format!("{}-{now}", std::process::id()),
                anonymous: Mutex::new(0),
            }),
            agents_behind: true,
            #[cfg(target_os = "linux")]
            groups: ResourceGroups::default(),
        }
    }

    /// The same, whose agents run at Althar's own priority: a test's stand-ins, which play for agents that answer, however
    /// busy it makes the computer.
    pub fn with_agents_in_front(self) -> Self {
        Self {
            agents_behind: false,
            ..self
        }
    }

    /// Whether agents run in the background.
    pub(crate) fn agents_behind(&self) -> bool {
        self.agents_behind
    }

    /// The registry its work runs in.
    pub fn background(&self) -> &Background {
        &self.background
    }

    /// The environment Althar runs in, which theirs come of.
    pub(crate) fn parent(&self) -> &Variables {
        &self.parent
    }

    /// Starts a command in a folder. Cut short, it leaves nothing running.
    pub async fn spawn(
        &self,
        spec: &LaunchSpec,
        cwd: &Path,
        options: SpawnOptions,
    ) -> Result<Owned, AgentStartFailed> {
        let named = spec.command.clone();
        let failed = move |reason: String| AgentStartFailed {
            command: named.clone(),
            reason,
        };
        let (all, spec, cwd) = (self.clone(), spec.clone(), cwd.to_owned());
        let told = options.stderr.clone();
        let start = move || all.start(&spec, &cwd, &options);
        // A start holds its thread until the child has started, and it looks at files and the system's groups.
        let started = match tokio::task::spawn_blocking(start).await {
            Ok(started) => started?,
            Err(stopped) => return Err(failed(stopped.to_string())),
        };
        let Started {
            held,
            stdio: (stdin, stdout, stderr),
            exited,
            os_started_at,
            environment_digest,
        } = started;
        let not_read = |error: std::io::Error| failed(error.to_string());
        let stdio = (
            ChildStdin::from_std(stdin).map_err(&not_read)?,
            ChildStdout::from_std(stdout).map_err(&not_read)?,
        );
        let stderr = ChildStderr::from_std(stderr).map_err(&not_read)?;
        let pid = held.tree.pid();
        let tail = StderrTail::default();
        let scope = Scope::new();
        let reading = read_stderr(stderr, pid, tail.clone(), told);
        // Read as long as the process runs: a loop between rounds, so nothing that waits for work to settle waits for it.
        let reading = (self.background).run("an agent's stderr", &scope, |_| reading);
        Ok(Owned {
            pid,
            os_started_at,
            environment_digest,
            stdio: Some(stdio),
            tail,
            exited,
            held,
            stderr: Some(StderrReading {
                reading,
                _scope: scope,
            }),
        })
    }

    /// Starts it, on a thread that may wait.
    fn start(
        &self,
        spec: &LaunchSpec,
        cwd: &Path,
        options: &SpawnOptions,
    ) -> Result<Started, AgentStartFailed> {
        let temp = private_temp(spec).map_err(|error| AgentStartFailed {
            command: spec.command.clone(),
            reason: error.to_string(),
        })?;
        let mut given = match options.in_full {
            Some(_) => Variables::clone(&self.parent).with(&spec.env),
            None => child_environment(spec, &self.parent),
        };
        if let Some(temp) = &temp {
            for name in ["TMPDIR", "TEMP", "TMP"] {
                given.set(name, temp.0.to_string_lossy());
            }
        }
        if let Some(over) = &options.in_full {
            given = given.with(over);
        }
        // A command that lives out on the device (a Flatpak's host) is run there, with what this put together; what it
        // runs may inherit more of Althar's environment, as reaching the device needs.
        let out = spec.on_device.as_ref().map(|out| {
            let named = options.in_full.is_none();
            out.at(&StartsIn {
                cwd: named.then(|| cwd.to_string_lossy().into_owned()),
                env: given.clone(),
            })
        });
        let launched = out.as_ref().unwrap_or(spec);
        let env = match &out {
            Some(out) if options.in_full.is_none() => child_environment(out, &self.parent),
            _ => given,
        };
        let failed = |error: &std::io::Error| AgentStartFailed {
            command: launched.command.clone(),
            reason: StartError::of(launched.command.as_ref(), error).message,
        };

        let mut tree = TreeOptions {
            background: options.background,
            owner: options.background.then(|| self.owners.of(&env)),
            cgroup: None,
        };
        #[cfg(target_os = "linux")]
        let group = tree
            .owner
            .as_deref()
            .and_then(|owner| self.groups.acquire(owner));
        #[cfg(target_os = "linux")]
        {
            tree.cgroup = group.as_ref().map(|group| group.path().to_owned());
        }
        #[cfg(not(target_os = "linux"))]
        {
            tree.cgroup = None;
        }

        let (mut command, watch) =
            watched(launched, options.stop_with_owner).map_err(|error| failed(&error))?;
        command
            .current_dir(cwd)
            .env_clear()
            .envs(started_with(&env, &self.parent).iter())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let (mut child, tree) = Tree::spawn(&mut command, &tree).map_err(|error| failed(&error))?;
        drop(command);
        let stdio = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let (exited, reaped) = waited(child, &tree).map_err(|error| failed(&error))?;
        let held = Held {
            tree,
            stopped: false,
            exited: exited.clone(),
            reap: Some(reaped),
            _watch: watch,
            #[cfg(target_os = "linux")]
            group,
            temp,
        };
        let (Some(stdin), Some(stdout), Some(stderr)) = stdio else {
            return Err(failed(&std::io::ErrorKind::BrokenPipe.into()));
        };
        Ok(Started {
            stdio: (stdin, stdout, stderr),
            os_started_at: held.tree.started_at(),
            held,
            exited,
            environment_digest: environment_digest(&env),
        })
    }
}

/// A process started, before its stdio is read.
struct Started {
    held: Held,
    stdio: (
        std::process::ChildStdin,
        std::process::ChildStdout,
        std::process::ChildStderr,
    ),
    exited: Exited,
    os_started_at: Option<String>,
    environment_digest: String,
}

/// What Althar holds of the pipe that ties a command to it.
#[cfg(unix)]
type Watch = Option<std::io::PipeWriter>;
#[cfg(not(unix))]
type Watch = ();

/// The command, tied to Althar where it is asked to be. A Windows job goes with Althar as it is.
#[cfg(unix)]
fn watched(spec: &LaunchSpec, stop_with_owner: bool) -> std::io::Result<(Command, Watch)> {
    if !stop_with_owner {
        let mut command = Command::new(&spec.command);
        command.args(&spec.args);
        return Ok((command, None));
    }
    // The shell would answer for a command that isn't there: it is looked for first, as a start would.
    if spec.command.contains('/') {
        std::fs::metadata(&spec.command)?;
    }
    let (theirs, ours) = std::io::pipe()?;
    let mut command = Command::new("/bin/sh");
    command
        .args(["-c", WATCH_OWNER, "althar-run", &spec.command])
        .args(&spec.args);
    althar_kit::machine::groups::hand_over(&mut command, theirs.into());
    Ok((command, Some(ours)))
}

#[cfg(windows)]
fn watched(spec: &LaunchSpec, _stop_with_owner: bool) -> std::io::Result<(Command, Watch)> {
    use std::os::windows::process::CommandExt as _;

    let mut command = Command::new(&spec.command);
    if spec.verbatim {
        // Joined as they are, as Node's own `shell: true` runs cmd.exe.
        for arg in &spec.args {
            command.raw_arg(arg);
        }
    } else {
        command.args(&spec.args);
    }
    Ok((command, ()))
}

/// A process's own temporary folder, removed once nothing of it runs.
struct Temp(PathBuf);

/// A temporary folder of a process's own, as its launch asks (`private_temp`).
fn private_temp(spec: &LaunchSpec) -> std::io::Result<Option<Temp>> {
    if !spec.private_temp {
        return Ok(None);
    }
    let made = tempfile::Builder::new().prefix("althar-agent-").tempdir()?;
    Ok(Some(Temp(made.keep())))
}

impl Drop for Temp {
    fn drop(&mut self) {
        clean_up(&self.0, "a process's own temporary folder");
    }
}

/// Waits for a process on a thread of its own: what says it has exited, and what has it reaped once its tree is
/// stopped, so its pid, which is its group's, isn't another's before then.
fn waited(mut child: Child, tree: &Tree) -> std::io::Result<(Exited, mpsc::Sender<()>)> {
    let (told, exited) = watch::channel(None);
    let (reap, reaped) = mpsc::channel::<()>();
    let named = std::thread::Builder::new()
        .name("althar-agent-wait".to_owned())
        .stack_size(128 * 1024);
    let waiting = move || {
        let seen = seen_exit(&mut child);
        if let Some(exit) = seen {
            told.send_replace(Some(Gone {
                exit,
                reaped: false,
            }));
            // Over once its tree is stopped, or what holds it has gone.
            let _ = reaped.recv();
        }
        let status = child.wait().ok().map(exit_of).unwrap_or_default();
        told.send_modify(|gone| match gone {
            Some(gone) => gone.reaped = true,
            None => {
                let (code, signal) = status;
                let exit = ProcessExit {
                    code,
                    signal,
                    reason: None,
                };
                *gone = Some(Gone { exit, reaped: true });
            }
        });
    };
    if let Err(error) = named.spawn(waiting) {
        tree.signal(TreeSignal::Kill);
        return Err(error);
    }
    Ok((Exited(exited), reap))
}

/// Waits for a process to exit without reaping it; none where the system can't say so.
#[cfg(unix)]
fn seen_exit(child: &mut Child) -> Option<ProcessExit> {
    use rustix::process::{Pid, WaitId, WaitIdOptions, waitid};

    // Its input is the connection's to close: the thread holds none of it.
    let pid = Pid::from_raw(i32::try_from(child.id()).ok()?)?;
    let seen = loop {
        match waitid(
            WaitId::Pid(pid),
            WaitIdOptions::EXITED | WaitIdOptions::NOWAIT,
        ) {
            Err(rustix::io::Errno::INTR) => {}
            seen => break seen.ok()??,
        }
    };
    let status = match (seen.exit_status(), seen.terminating_signal()) {
        (Some(code), _) => code << 8,
        (None, Some(signal)) => signal,
        (None, None) => return None,
    };
    let status = std::os::unix::process::ExitStatusExt::from_raw(status);
    let (code, signal) = exit_of(status);
    Some(ProcessExit {
        code,
        signal,
        reason: None,
    })
}

/// Windows keeps a pid while a handle to its process is held, as the child holds one.
#[cfg(windows)]
fn seen_exit(_child: &mut Child) -> Option<ProcessExit> {
    None
}

#[derive(Clone, Debug)]
struct Gone {
    exit: ProcessExit,
    /// Whether the system has given its pid back.
    reaped: bool,
}

/// Whether a process has exited, and how.
#[derive(Clone, Debug)]
pub struct Exited(watch::Receiver<Option<Gone>>);

impl Exited {
    /// How it went, once it has.
    pub async fn wait(&self) -> ProcessExit {
        let mut heard = self.0.clone();
        let gone = heard.wait_for(Option::is_some).await;
        // Its thread went without a word: gone, and nothing known of how.
        gone.ok()
            .and_then(|gone| gone.as_ref().map(|gone| gone.exit.clone()))
            .unwrap_or_default()
    }

    /// How it went, where it has.
    pub fn now(&self) -> Option<ProcessExit> {
        self.0.borrow().as_ref().map(|gone| gone.exit.clone())
    }

    async fn reaped(&self) {
        let mut heard = self.0.clone();
        let _ = heard
            .wait_for(|gone| gone.as_ref().is_some_and(|gone| gone.reaped))
            .await;
    }
}

/// The last few kilobytes a process wrote to its stderr. One printed says how much, never what.
#[derive(Clone, Default)]
pub struct StderrTail(Arc<Mutex<String>>);

impl StderrTail {
    /// What it wrote last.
    pub fn text(&self) -> String {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn add(&self, text: &str) {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        kept.push_str(text);
        // `slice(-STDERR_KEPT)`, in UTF-16 units; a character it would halve is dropped.
        let mut over = kept.encode_utf16().count().saturating_sub(STDERR_KEPT);
        let mut from = 0;
        for character in kept.chars() {
            if over == 0 {
                break;
            }
            over = over.saturating_sub(character.len_utf16());
            from += character.len_utf8();
        }
        kept.drain(..from);
    }
}

/// Reads a process's stderr until it ends, keeping its last and handing on all of it.
async fn read_stderr(mut from: ChildStderr, pid: u32, tail: StderrTail, told: Option<Told>) {
    let mut buffer = vec![0; 16 * 1024];
    let mut decoder = Decoder::default();
    while let Ok(count @ 1..) = from.read(&mut buffer).await {
        let text = decoder.read(&buffer[..count]);
        tail.add(&text);
        if let Some(told) = &told {
            told(&text, pid, false);
        }
    }
    // Its stderr over: what it said last, with no newline after it, can go now.
    if let Some(told) = &told {
        told("", pid, true);
    }
}

/// A process Althar started and all it starts. Dropped before it is stopped, it is killed.
pub struct Owned {
    /// The pid it was started as.
    pub pid: u32,
    /// The system's record of when it started, to tell it from a later process given the same pid.
    pub os_started_at: Option<String>,
    /// A digest of the environment it started with.
    pub environment_digest: String,
    stdio: Option<(ChildStdin, ChildStdout)>,
    tail: StderrTail,
    exited: Exited,
    held: Held,
    stderr: Option<StderrReading>,
}

/// Its stderr as it is read, until it ends or this is let go of.
pub struct StderrReading {
    reading: Work<()>,
    /// Where it is read.
    _scope: Scope,
}

impl StderrReading {
    /// Over once its stderr has ended, all of it read, or once `within` has gone by: something it started that left its
    /// tree can hold it open.
    pub async fn over(self, within: Duration) {
        let _ = tokio::time::timeout(within, self.reading.join()).await;
    }
}

impl Owned {
    /// Its input and its output, once.
    pub fn take_stdio(&mut self) -> Option<(ChildStdin, ChildStdout)> {
        self.stdio.take()
    }

    /// How it goes, to hold apart from it.
    pub fn exited(&self) -> Exited {
        self.exited.clone()
    }

    /// Its stderr as it is read, to hold apart from it: without this it is read no further once it is stopped.
    pub fn take_stderr(&mut self) -> Option<StderrReading> {
        self.stderr.take()
    }

    /// The last it wrote to its stderr, to hold apart from it.
    pub fn stderr_tail(&self) -> StderrTail {
        self.tail.clone()
    }

    /// Its own temporary folder, where its launch asked for one.
    pub fn temp(&self) -> Option<&Path> {
        self.held.temp.as_ref().map(|temp| temp.0.as_path())
    }

    /// Stops it and all it started, and says how that went once the system has given its pid back. Cut short, what is
    /// left is killed.
    pub async fn stop(mut self, grace: Duration) -> StopReport {
        drop(self.stdio.take());
        let report = self.held.tree.stop(grace).await;
        self.held.stopped = true;
        self.held.reap = None;
        let _ = tokio::time::timeout(REAPED, self.exited.reaped()).await;
        if report.survivors
            && let Some(temp) = self.held.temp.take()
        {
            // Something of it may still use its folder: left there.
            std::mem::forget(temp);
        }
        let held = self.held;
        // Letting go of its scheduling group, which can still hold a child that left its process group, and of its
        // folder waits on the system.
        let _ = tokio::task::spawn_blocking(move || drop(held)).await;
        report
    }
}

/// What a process is held by.
struct Held {
    tree: Tree,
    stopped: bool,
    exited: Exited,
    /// Dropped, it has the process reaped.
    reap: Option<mpsc::Sender<()>>,
    /// Closed with it: what is left of a tied command's group goes.
    _watch: Watch,
    #[cfg(target_os = "linux")]
    group: Option<ResourceGroup>,
    temp: Option<Temp>,
}

impl Drop for Held {
    fn drop(&mut self) {
        if self.stopped {
            return;
        }
        // Let go of without being stopped: nothing waits for it, so nothing is asked.
        self.tree.signal(TreeSignal::Kill);
        self.reap = None;
        let temp = self.temp.take();
        #[cfg(target_os = "linux")]
        let group = self.group.take();
        let exited = self.exited.clone();
        // What waits on the system waits on a thread of its own; where none starts, it is done here.
        let rest = move || {
            let until = std::time::Instant::now() + REAPED;
            while exited.now().is_none() && std::time::Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
            }
            #[cfg(target_os = "linux")]
            drop(group);
            drop(temp);
        };
        let _ = std::thread::Builder::new()
            .name("althar-agent-gone".to_owned())
            .spawn(rest);
    }
}
