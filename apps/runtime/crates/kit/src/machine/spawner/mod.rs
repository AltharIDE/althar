//! Where the runtime starts its own short commands, git's above all (kit/machine/spawner.ts): on threads of their own,
//! never one that answers the person. Starting a process holds the thread that starts it until the child has started,
//! which on a busy computer takes 5 to 30 ms each, and a board read alone starts a dozen; here a spawner thread waits
//! instead, and then reads what the command prints until it ends.
//!
//! At most a few run at once in each lane, as many as half the computer's cores, from 2 to 8 (`at_once`): what agents'
//! builds leave of the computer goes to the window's reads rather than to a crowd of git processes. The plan's three
//! lanes are four queues, as the TypeScript's are:
//!
//! - **foreground**, the person's (`first`): a window's call, with places of its own, so it never waits behind the
//!   background's;
//! - **background**, everything else of the computer's own;
//! - **remote** (`network`), a command that reaches a remote, as a fetch or a push does, and waits on the network for
//!   up to minutes, not on the computer: in places of its own, so however many are under way a read of the computer's
//!   own still starts at once, and itself split in two the same way, the person's and the background's.
//!
//! What each command printed comes back whole, up to `max` bytes of the two outputs together; past that it is stopped
//! and says so (`over`). Stopped, a command started in a session of its own is stopped with its whole group, as git
//! with the ssh it started; one still waiting never starts. Once stopped, a command's end is its root's: what its
//! descendants still hold of its output is let go once the root has exited, and the root's own exit code is kept.

use std::collections::VecDeque;
use std::ffi::{OsStr, OsString};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};

use tokio::sync::oneshot;

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod unforked;
#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix as platform;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as platform;

/// How much a command may print, both outputs together, where its caller says no other limit: 8 MiB, as the process
/// listing reads at most (processTree.ts's `PS_MOST`).
pub const DEFAULT_MAX: usize = 8 * 1024 * 1024;

/// How many commands run at once in each lane: half the computer's cores, from 2 to 8.
pub fn at_once() -> usize {
    static AT_ONCE: OnceLock<usize> = OnceLock::new();
    *AT_ONCE.get_or_init(|| {
        let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        (cores / 2).clamp(2, 8)
    })
}

/// Whether git's arguments reach a remote: a fetch, a push, a clone, `ls-remote`, or a remote's or submodule's update.
/// What comes before the command's name, as `-c name=value` or `-C folder`, is passed over.
pub fn reaches_remote<S: AsRef<OsStr>>(args: &[S]) -> bool {
    let text = |at: usize| args.get(at).and_then(|arg| arg.as_ref().to_str());
    let mut at = 0;
    while at < args.len() && args[at].as_ref().as_encoded_bytes().starts_with(b"-") {
        let valued = matches!(
            text(at),
            Some("-c" | "-C" | "--git-dir" | "--work-tree" | "--namespace")
        );
        at += if valued { 2 } else { 1 };
    }
    matches!(
        (text(at), text(at + 1)),
        (
            Some("fetch" | "push" | "pull" | "clone" | "ls-remote" | "fetch-pack" | "send-pack"),
            _
        ) | (Some("remote"), Some("update" | "show" | "prune"))
            | (Some("submodule"), Some("update"))
    )
}

/// A command to start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    /// The program: a path, or a name looked for on the `PATH` it is given.
    pub command: OsString,
    pub args: Vec<OsString>,
    /// Where it runs; the runtime's own folder where none is said.
    pub cwd: Option<PathBuf>,
    /// Its whole environment, exactly as given: nothing of the runtime's is passed on that isn't here.
    pub env: Vec<(OsString, OsString)>,
    /// In a group of its own, stopped with it: on Unix a session it leads, on Windows a Job Object that holds all it
    /// starts.
    pub detached: bool,
    /// What it reads; its input is closed at once where there is none.
    pub input: Option<Vec<u8>>,
    /// How many bytes it may print, both outputs together, before it is stopped.
    pub max: usize,
    /// The person's: it never waits behind the background's.
    pub first: bool,
    /// It reaches a remote, as a fetch or a push does: it runs in the network's lane, never holding the computer's.
    pub network: bool,
    /// What it prints is bytes, such as a picture, not text: it comes back as base64, every byte as it was.
    pub base64: bool,
}

impl Command {
    /// A command with no arguments, an empty environment, its output capped at `DEFAULT_MAX`, in the background.
    pub fn new(command: impl Into<OsString>) -> Self {
        Self {
            command: command.into(),
            args: Vec::new(),
            cwd: None,
            env: Vec::new(),
            detached: false,
            input: None,
            max: DEFAULT_MAX,
            first: false,
            network: false,
            base64: false,
        }
    }

    /// The command with these arguments after its own.
    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    /// The command with the runtime's own environment, as `process.env` passes it on.
    pub fn with_env_of_this_process(mut self) -> Self {
        self.env = std::env::vars_os().collect();
        self
    }
}

/// Why a command couldn't run, as Node says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartError {
    /// `spawn git ENOENT`.
    pub message: String,
    /// `ENOENT` for a command not found; none where Node would name it otherwise.
    pub code: Option<String>,
}

/// How a command ended: its exit code or signal, or the error it couldn't start with, and what it printed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ended {
    /// Its root's exit code; none where a signal ended it. On Windows the whole 32 bits, as Node gives them.
    pub code: Option<i64>,
    /// The signal that ended its root (`SIGTERM`); on Windows, `SIGTERM` where Althar killed it, as Node says.
    pub signal: Option<String>,
    pub error: Option<StartError>,
    pub stdout: String,
    pub stderr: String,
    /// It printed more than `max` bytes, and was stopped.
    pub over: bool,
}

impl Ended {
    /// A command stopped before it started: as if asked to stop, with nothing printed.
    fn never_started() -> Self {
        Self {
            code: None,
            signal: Some("SIGTERM".to_owned()),
            error: None,
            stdout: String::new(),
            stderr: String::new(),
            over: false,
        }
    }

    /// A command whose runner went before it answered.
    fn runner_stopped(why: &str) -> Self {
        Self {
            code: None,
            signal: None,
            error: Some(StartError {
                message: why.to_owned(),
                code: None,
            }),
            stdout: String::new(),
            stderr: String::new(),
            over: false,
        }
    }

    /// A command that couldn't start, with Node's words for why.
    fn failed(command: &OsStr, error: &std::io::Error) -> Self {
        Self {
            code: None,
            signal: None,
            error: Some(StartError::of(command, error)),
            stdout: String::new(),
            stderr: String::new(),
            over: false,
        }
    }
}

impl StartError {
    /// Why a command couldn't start, in Node's words.
    pub fn of(command: &OsStr, error: &std::io::Error) -> Self {
        // A program Rust itself didn't find on Windows' path comes with no code of the system's.
        let missing = error.kind() == std::io::ErrorKind::NotFound;
        let code = match error.raw_os_error() {
            Some(raw) => platform::error_name(raw),
            None => missing.then_some("ENOENT"),
        };
        let name = command.to_string_lossy();
        let message = match code {
            Some(code) => format!("spawn {name} {code}"),
            None => format!("spawn {name}: {error}"),
        };
        Self {
            message,
            code: code.map(str::to_owned),
        }
    }
}

/// How a process ended, by its status, as Node says it: its exit code, or the signal that ended it.
pub fn exit_of(status: std::process::ExitStatus) -> (Option<i64>, Option<String>) {
    platform::exit_of(status)
}

/// A command started: its end, and a way to stop it. It is stopped as whoever waits for its end goes, but where it is left to
/// run (`left`).
pub struct Started {
    ended: oneshot::Receiver<Ended>,
    /// Told as it leaves its lane to run, where it waits in one.
    begun: Option<oneshot::Receiver<()>>,
    held: Held,
}

/// Stops a command nobody waits for any more.
struct Held {
    stopper: Stopper,
    over: bool,
}

impl Drop for Held {
    fn drop(&mut self) {
        if !self.over {
            self.stopper.stop();
        }
    }
}

impl Started {
    /// A start from its parts, for a spawner of a test's own: the end it will answer, and what stops it.
    pub fn new(ended: oneshot::Receiver<Ended>, stop: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            ended,
            begun: None,
            held: Held {
                stopper: Stopper(Arc::new(stop)),
                over: false,
            },
        }
    }

    /// The same command, left to run though nobody waits for it: a program of the person's own that it opens.
    pub fn left(mut self) -> Self {
        self.held.over = true;
        self
    }

    /// Stops it, with its group where it has one of its own; one still waiting to start never starts.
    pub fn stop(&self) {
        self.held.stopper.stop();
    }

    /// What stops it, to hold apart from its end.
    pub fn stopper(&self) -> Stopper {
        self.held.stopper.clone()
    }

    /// Its end: its exit code or signal, or the error it couldn't start with, and what it printed.
    pub async fn ended(mut self) -> Ended {
        let ended = (&mut self.ended).await;
        self.held.over = true;
        ended.unwrap_or_else(|_| Ended::runner_stopped("Althar’s command runner stopped."))
    }

    /// Over once it runs, or ended without: what waits its turn in a lane hasn't begun.
    pub async fn begun(&mut self) {
        if let Some(begun) = self.begun.take() {
            let _ = begun.await;
        }
    }

    /// Its end, unless `time` is up first, a wait made as it begins: it is stopped then, and there is none.
    pub async fn ended_within<T: Future<Output = ()>>(
        mut self,
        time: impl FnOnce() -> T,
    ) -> Option<Ended> {
        self.begun().await;
        tokio::select! {
            biased;
            ended = self.ended() => Some(ended),
            () = time() => None,
        }
    }
}

/// What stops a command started.
#[derive(Clone)]
pub struct Stopper(Arc<dyn Fn() + Send + Sync>);

impl Stopper {
    /// Stops the command, as `Started::stop` does.
    pub fn stop(&self) {
        (self.0)();
    }
}

/// Where commands start: the runtime's lanes, or a test's own.
pub trait Spawner: Send + Sync + 'static {
    /// Starts a command in its lane, at once where the lane has room, else once it has.
    fn start(&self, command: Command) -> Started;
}

/// The runtime's spawner: its lanes, each with a thread for each command it runs.
#[derive(Clone)]
pub struct Lanes {
    inner: Arc<Inner>,
}

impl Default for Lanes {
    fn default() -> Self {
        Self::new()
    }
}

impl Lanes {
    /// Lanes that each run `at_once()` commands at once.
    pub fn new() -> Self {
        Self::with_room(at_once())
    }

    /// Lanes that each run `room` commands at once, at least one.
    pub fn with_room(room: usize) -> Self {
        Self {
            inner: Arc::new(Inner {
                room: room.max(1),
                queues: Mutex::new(Queues::default()),
            }),
        }
    }
}

impl Spawner for Lanes {
    fn start(&self, command: Command) -> Started {
        let (tell, ended) = oneshot::channel();
        let (begins, begun) = oneshot::channel();
        let control = Arc::new(Control::default());
        let lane = Lane::of(&command);
        let (id, start_thread) = {
            let mut queues = self.inner.lock();
            queues.made += 1;
            let id = queues.made;
            let room = self.inner.room;
            let one = &mut queues.lanes[lane as usize];
            one.waiting.push_back(Job {
                id,
                command,
                answer: tell,
                begins,
                control: control.clone(),
            });
            let start_thread = one.running < room;
            if start_thread {
                one.running += 1;
            }
            (id, start_thread)
        };
        if start_thread {
            let inner = self.inner.clone();
            let started = std::thread::Builder::new()
                .name(lane.thread_name().to_owned())
                .spawn(move || run_lane(&inner, lane));
            if let Err(error) = started {
                // No thread to run it on: the lane gives back the place, and this command says why.
                let mut queues = self.inner.lock();
                let one = &mut queues.lanes[lane as usize];
                one.running -= 1;
                if let Some(at) = one.waiting.iter().position(|job| job.id == id)
                    && let Some(job) = one.waiting.remove(at)
                {
                    let _ = job.answer.send(Ended::runner_stopped(&format!(
                        "Althar couldn’t start a thread to run the command on: {error}"
                    )));
                }
            }
        }
        let lanes = Arc::downgrade(&self.inner);
        Started {
            begun: Some(begun),
            ..Started::new(ended, move || stop(&lanes, lane, id, &control))
        }
    }
}

/// Stops a command: one still waiting leaves its queue and answers as stopped; one started is stopped by its runner.
fn stop(lanes: &Weak<Inner>, lane: Lane, id: u64, control: &Control) {
    if let Some(inner) = lanes.upgrade() {
        let mut queues = inner.lock();
        let waiting = &mut queues.lanes[lane as usize].waiting;
        if let Some(at) = waiting.iter().position(|job| job.id == id)
            && let Some(job) = waiting.remove(at)
        {
            drop(queues);
            let _ = job.answer.send(Ended::never_started());
            return;
        }
    }
    control.stop();
}

/// Takes the commands waiting in a lane, one after another, until none waits: a thread of the lane's.
fn run_lane(inner: &Inner, lane: Lane) {
    loop {
        let job = {
            let mut queues = inner.lock();
            let one = &mut queues.lanes[lane as usize];
            match one.waiting.pop_front() {
                Some(job) => job,
                None => {
                    one.running -= 1;
                    return;
                }
            }
        };
        let ended = if job.control.stopped() {
            // Stopped between leaving its queue and starting: it never starts.
            Ended::never_started()
        } else {
            let _ = job.begins.send(());
            catch_unwind(AssertUnwindSafe(|| {
                platform::run(&job.command, &job.control)
            }))
            .unwrap_or_else(|_| Ended::runner_stopped("Althar’s command runner stopped."))
        };
        job.control.release();
        let _ = job.answer.send(ended);
    }
}

/// The four queues, by who waits on a command and what it waits on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lane {
    /// The person's, on the computer.
    Foreground = 0,
    /// The background's, on the computer.
    Background = 1,
    /// The person's, on the network.
    RemoteFirst = 2,
    /// The background's, on the network.
    RemoteRest = 3,
}

impl Lane {
    fn of(command: &Command) -> Self {
        match (command.network, command.first) {
            (false, true) => Self::Foreground,
            (false, false) => Self::Background,
            (true, true) => Self::RemoteFirst,
            (true, false) => Self::RemoteRest,
        }
    }

    fn thread_name(self) -> &'static str {
        match self {
            Self::Foreground => "althar-spawner-foreground",
            Self::Background => "althar-spawner-background",
            Self::RemoteFirst => "althar-spawner-remote-first",
            Self::RemoteRest => "althar-spawner-remote",
        }
    }
}

struct Inner {
    room: usize,
    queues: Mutex<Queues>,
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, Queues> {
        self.queues
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[derive(Default)]
struct Queues {
    lanes: [LaneQueue; 4],
    made: u64,
}

#[derive(Default)]
struct LaneQueue {
    waiting: VecDeque<Job>,
    /// The lane's threads: each runs one command at a time.
    running: usize,
}

struct Job {
    id: u64,
    command: Command,
    answer: oneshot::Sender<Ended>,
    /// Told as it leaves its lane to run.
    begins: oneshot::Sender<()>,
    control: Arc<Control>,
}

/// A command's stop, between whoever stops it and the thread running it.
#[derive(Default)]
struct Control {
    state: Mutex<ControlState>,
}

#[derive(Default)]
struct ControlState {
    /// It was asked to stop, or printed more than it may.
    stopped: bool,
    /// Its process, once it runs, and until its runner is done with it: what a stop reaches.
    target: Option<platform::Target>,
}

impl Control {
    fn lock(&self) -> MutexGuard<'_, ControlState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn stopped(&self) -> bool {
        self.lock().stopped
    }

    /// Stops the command: its process, where it runs, is signalled and its runner woken.
    fn stop(&self) {
        let mut state = self.lock();
        state.stopped = true;
        if let Some(target) = state.target.as_mut() {
            target.stop();
        }
    }

    /// Its runner is done with its process, before letting it go: nothing reaches it any more.
    fn release(&self) {
        self.lock().target = None;
    }

    /// Gives the runner's process to stops: one asked for already is made now.
    fn run(&self, target: platform::Target) {
        let mut state = self.lock();
        let stopped = state.stopped;
        let target = state.target.insert(target);
        if stopped {
            target.stop();
        }
    }
}

/// Which output a chunk came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Output {
    Stdout,
    Stderr,
}

/// What a command printed, kept up to its `max`.
struct Collected {
    max: usize,
    size: usize,
    over: bool,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

impl Collected {
    fn new(max: usize) -> Self {
        Self {
            max,
            size: 0,
            over: false,
            stdout: Vec::new(),
            stderr: Vec::new(),
        }
    }

    /// Keeps a chunk it printed, as the TypeScript counts: every chunk counts, and one that takes the two outputs past
    /// `max` is left out with everything after it. True where this one took it over.
    fn take(&mut self, output: Output, chunk: &[u8]) -> bool {
        self.size = self.size.saturating_add(chunk.len());
        if self.size > self.max {
            let first = !self.over;
            self.over = true;
            return first;
        }
        match output {
            Output::Stdout => self.stdout.extend_from_slice(chunk),
            Output::Stderr => self.stderr.extend_from_slice(chunk),
        }
        false
    }

    /// How it ended, with what it printed: stdout as text, or as base64 where it is bytes; stderr as text.
    fn ended(self, code: Option<i64>, signal: Option<String>, base64: bool) -> Ended {
        Ended {
            code,
            signal,
            error: None,
            stdout: if base64 {
                base64_of(&self.stdout)
            } else {
                String::from_utf8_lossy(&self.stdout).into_owned()
            },
            stderr: String::from_utf8_lossy(&self.stderr).into_owned(),
            over: self.over,
        }
    }
}

/// Bytes as standard base64, padded, as Node's `toString('base64')` writes them.
fn base64_of(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let letter = |n: u32| char::from(LETTERS[(n & 63) as usize]);
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let byte = |at: usize| u32::from(chunk.get(at).copied().unwrap_or(0));
        let n = (byte(0) << 16) | (byte(1) << 8) | byte(2);
        out.push(letter(n >> 18));
        out.push(letter(n >> 12));
        out.push(if chunk.len() > 1 { letter(n >> 6) } else { '=' });
        out.push(if chunk.len() > 2 { letter(n) } else { '=' });
    }
    out
}

/// How long one read takes at most of a command's output.
const CHUNK: usize = 64 * 1024;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reaches_a_remote_as_a_fetch_a_push_a_clone_or_an_update_of_a_remote_does_past_the_options_before_its_name()
     {
        for args in [
            &["fetch", "--quiet", "origin"][..],
            &["-c", "credential.helper=", "push", "origin", "HEAD"],
            &["-C", "/somewhere", "ls-remote", "--heads", "origin"],
            &["clone", "https://example.test/one.git"],
            &["remote", "update"],
            &["submodule", "update", "--init"],
        ] {
            assert!(reaches_remote(args), "{args:?}");
        }
        for args in [
            &["status"][..],
            &["-c", "core.quotePath=false", "diff", "--name-only"],
            &["remote", "-v"],
            &["cat-file", "--batch-check"],
            &[],
            &["--no-pager"],
        ] {
            assert!(!reaches_remote(args), "{args:?}");
        }
    }

    #[test]
    fn runs_half_the_cores_at_once_from_two_to_eight() {
        assert!((2..=8).contains(&at_once()));
    }

    #[test]
    fn writes_bytes_as_node_writes_base64() {
        assert_eq!(base64_of(b""), "");
        assert_eq!(base64_of(b"f"), "Zg==");
        assert_eq!(base64_of(b"fo"), "Zm8=");
        assert_eq!(base64_of(b"foo"), "Zm9v");
        assert_eq!(base64_of(b"foob"), "Zm9vYg==");
        assert_eq!(base64_of(&[0, 255, 254, 253]), "AP/+/Q==");
    }

    #[test]
    fn keeps_what_was_printed_up_to_its_max_and_leaves_out_the_chunk_that_takes_it_over_and_all_after()
     {
        let mut collected = Collected::new(10);
        assert!(!collected.take(Output::Stdout, b"12345"));
        assert!(!collected.take(Output::Stderr, b"abcde"));
        assert!(collected.take(Output::Stdout, b"x"));
        assert!(!collected.take(Output::Stdout, b"y"));
        let ended = collected.ended(Some(0), None, false);
        assert_eq!(
            (ended.stdout.as_str(), ended.stderr.as_str(), ended.over),
            ("12345", "abcde", true)
        );
    }

    #[test]
    fn says_a_command_that_could_not_start_as_node_does() {
        // ENOENT on Unix, ERROR_FILE_NOT_FOUND on Windows.
        let missing = std::io::Error::from_raw_os_error(2);
        let ended = Ended::failed(OsStr::new("no-such-command-althar"), &missing);
        let error = ended.error.expect("an error");
        assert_eq!(error.message, "spawn no-such-command-althar ENOENT");
        assert_eq!(error.code.as_deref(), Some("ENOENT"));
    }
}
