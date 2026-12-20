//! The runtime's process as the app keeps it: started, heard, restarted, stopped. One thread watches it (`supervise`).
//! Each launch has a thread that reads the pipe and hands each frame to whose it is, one that writes to it, so the app's
//! threads never wait on the pipe, and one each for its stdout and stderr; each window's connection has one thread for
//! each way.

use std::collections::HashMap;
use std::io::{self, Read};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::Child;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::control::{FromRuntime, ToRuntime};
use super::frames::{decode, encode, read_channel, read_frame, write_channel, write_frame};
use super::launch::{find_bundle, find_node, spawn};
use super::log::RuntimeLog;
use super::restarts::{AfterExit, Exited, Restarts};
use super::{Role, RuntimeEvent, RuntimeOptions};

/// How long a runtime asked to stop has before it is killed: every session stopped and recorded takes a moment.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(20);
/// How often the watching thread looks at the process, between what it's told.
const LOOK: Duration = Duration::from_millis(250);
/// How long a window waits for a runtime to be running, as between a crash and its restart.
const CONNECT_WAIT: Duration = Duration::from_secs(30);
/// The control channel's number on the pipe.
const CONTROL: u32 = 0;

/// Althar's runtime, kept running by the app. Dropping it stops the runtime, as [`Runtime::shutdown`] does.
pub struct Runtime {
    shared: Arc<Shared>,
    commands: Sender<Command>,
    supervisor: Option<JoinHandle<Option<Stopped>>>,
}

/// How the last runtime stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stopped {
    /// Its exit code; none where a signal ended it.
    pub code: Option<i32>,
    /// It didn't stop within the grace given, and was killed.
    pub killed: bool,
}

/// What the app's threads and the runtime's share.
struct Shared {
    log: RuntimeLog,
    state: Mutex<State>,
    changed: Condvar,
}

struct State {
    /// The launch running, while one runs.
    current: Option<Arc<Launch>>,
    /// The app is quitting: no runtime starts again.
    quitting: bool,
    /// The runtime stopped on a store it can't serve.
    stopped: bool,
    /// The person asked to try a profile in use again.
    retrying: bool,
    /// No runtime will run again.
    over: bool,
}

/// One launch of the runtime, as the threads that speak to it share it.
struct Launch {
    number: u32,
    pid: u32,
    /// Frames on their way to the pipe: whose, and the body.
    tell: Sender<(u32, Vec<u8>)>,
    windows: Mutex<HashMap<u32, Window>>,
    /// The number the next window's connection takes; 0 is the control channel's.
    next: AtomicU32,
    /// The pipe has ended: no window opens on it.
    ended: AtomicBool,
}

/// A window's connection, as the pipe's reader reaches it.
struct Window {
    /// What the runtime sent it, on its way to the window's stream.
    deliver: Sender<Vec<u8>>,
    /// The shell's end of the window's stream, to end it by.
    end: UnixStream,
}

enum Command {
    /// Ask the running runtime to stop, and kill it after the grace.
    Shutdown,
    /// The pipe to a launch ended: its runtime is going, or was cut off.
    Ended(u32),
}

impl Runtime {
    /// Starts the runtime, and keeps it running: what happens to it comes to the receiver.
    pub fn start(options: RuntimeOptions) -> io::Result<(Runtime, Receiver<RuntimeEvent>)> {
        let node = find_node(options.node.as_deref())?;
        let bundle = find_bundle(options.bundle.as_deref())?;
        let shared = Arc::new(Shared {
            log: RuntimeLog::open(&options.logs)?,
            state: Mutex::new(State {
                current: None,
                quitting: false,
                stopped: false,
                retrying: false,
                over: false,
            }),
            changed: Condvar::new(),
        });
        let (commands, heard) = mpsc::channel();
        let (events, received) = mpsc::channel();
        let supervisor = {
            let shared = shared.clone();
            let own = commands.clone();
            std::thread::Builder::new()
                .name("althar-runtime".into())
                .spawn(move || {
                    supervise(&shared, &options, &node, &bundle, &heard, &own, &events)
                })?
        };
        Ok((
            Runtime {
                shared,
                commands,
                supervisor: Some(supervisor),
            },
            received,
        ))
    }

    /// Tells the running runtime something; nothing while none runs, as between a crash and its restart.
    pub fn post(&self, message: ToRuntime) {
        if let Some(launch) = self.shared.state().current.clone() {
            launch.post(&message);
        }
    }

    /// The running runtime's process, while one runs.
    pub fn pid(&self) -> Option<u32> {
        self.shared
            .state()
            .current
            .as_ref()
            .map(|launch| launch.pid)
    }

    /// Opens a window's connection to the API, on the running runtime. The stream carries the API's frames, from the
    /// server's ready, `[0]`, which comes once the runtime is ready; it ends as the runtime does, after which a window
    /// connects again.
    pub fn connect_window(&self) -> io::Result<UnixStream> {
        self.connect(Role::Window, CONNECT_WAIT)
    }

    /// Opens a connection as `role`, waiting at most `wait` for a runtime to be running.
    pub fn connect(&self, role: Role, wait: Duration) -> io::Result<UnixStream> {
        let by = Instant::now() + wait;
        let launch = {
            let mut state = self.shared.state();
            loop {
                if state.over {
                    return Err(io::Error::new(
                        io::ErrorKind::NotConnected,
                        "Althar's runtime isn't running",
                    ));
                }
                if let Some(launch) = state.current.as_ref() {
                    break launch.clone();
                }
                let left = by.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "Althar's runtime didn't start in time",
                    ));
                }
                state = self
                    .shared
                    .changed
                    .wait_timeout(state, left)
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .0;
            }
        };
        launch.open(role)
    }

    /// The person closed what had the profile open, and asks to try again: the runtime that found it held stops, and a
    /// new one starts.
    pub fn try_again(&self) {
        let mut state = self.shared.state();
        if !state.stopped || state.retrying {
            return;
        }
        state.retrying = true;
        drop(state);
        let _ = self.commands.send(Command::Shutdown);
    }

    /// Asks the runtime to stop every session, record it and exit, kills it if it hasn't after 20 seconds, and starts
    /// none again: how the last one stopped.
    pub fn shutdown(mut self) -> Option<Stopped> {
        self.stop()
    }

    fn stop(&mut self) -> Option<Stopped> {
        let supervisor = self.supervisor.take()?;
        self.shared.state().quitting = true;
        let _ = self.commands.send(Command::Shutdown);
        supervisor.join().ok().flatten()
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn say(&self, line: &str) {
        self.log.line(Some("shell"), line);
    }
}

impl Launch {
    fn windows(&self) -> MutexGuard<'_, HashMap<u32, Window>> {
        self.windows
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn post(&self, message: &ToRuntime) {
        if let Ok(body) = encode(&message.to_json()) {
            let _ = self.tell.send((CONTROL, body));
        }
    }

    /// Opens a connection on the pipe: the runtime hears `open-window` before any frame of it, as the pipe keeps order.
    /// The app gets one end of a stream of its own; the shell keeps the other, and a thread each way passes the frames.
    fn open(self: &Arc<Self>, role: Role) -> io::Result<UnixStream> {
        if self.ended.load(Ordering::Acquire) {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "Althar's runtime is stopping",
            ));
        }
        let c = self.next.fetch_add(1, Ordering::Relaxed);
        let (app, ours) = UnixStream::pair()?;
        let (deliver, delivered) = mpsc::channel::<Vec<u8>>();
        let mut writing = ours.try_clone()?;
        std::thread::Builder::new()
            .name(format!("althar-window-{c}-in"))
            .spawn(move || {
                for body in delivered {
                    if write_frame(&mut writing, &body).is_err() {
                        break;
                    }
                }
            })?;
        self.windows().insert(
            c,
            Window {
                deliver,
                end: ours.try_clone()?,
            },
        );
        self.post(&ToRuntime::OpenWindow { c, role });
        let launch = self.clone();
        let mut reading = ours;
        std::thread::Builder::new()
            .name(format!("althar-window-{c}-out"))
            .spawn(move || {
                while let Ok(Some(body)) = read_frame(&mut reading) {
                    if launch.tell.send((c, body)).is_err() {
                        break;
                    }
                }
                // The window closed its stream, or sent what no frame can carry: the runtime hears it's over.
                if launch.forget(c) {
                    launch.post(&ToRuntime::CloseWindow { c });
                }
            })?;
        Ok(app)
    }

    /// Ends a window's connection on the app's side: its stream ends, and both its threads with it. Whether it was open.
    fn forget(&self, c: u32) -> bool {
        let Some(window) = self.windows().remove(&c) else {
            return false;
        };
        let _ = window.end.shutdown(Shutdown::Both);
        true
    }

    /// The pipe is over: so is every window's connection on it.
    fn end(&self) {
        self.ended.store(true, Ordering::Release);
        for (_, window) in self.windows().drain() {
            let _ = window.end.shutdown(Shutdown::Both);
        }
    }
}

/// Starts the runtime, and again after each crash it may, until the app quits or it gives up: how the last one stopped.
fn supervise(
    shared: &Arc<Shared>,
    options: &RuntimeOptions,
    node: &Path,
    bundle: &Path,
    commands: &Receiver<Command>,
    own: &Sender<Command>,
    events: &Sender<RuntimeEvent>,
) -> Option<Stopped> {
    let mut restarts = Restarts::default();
    let mut number = 0;
    loop {
        if shared.state().quitting {
            return finish(shared, None);
        }
        number += 1;
        let (launch, mut child) = match start(shared, number, options, node, bundle, own, events) {
            Ok(started) => started,
            Err(error) => {
                shared.say(&format!("The runtime couldn't start: {error}"));
                let _ = events.send(RuntimeEvent::Exited {
                    launch: number,
                    code: None,
                    next: AfterExit::GiveUp,
                });
                return finish(shared, None);
            }
        };
        let stopped = watch(shared, &launch, &mut child, commands);
        launch.end();
        let exited = {
            let mut state = shared.state();
            state.current = None;
            Exited {
                quitting: state.quitting,
                stopped: state.stopped,
                retrying: state.retrying,
            }
        };
        let next = restarts.after(exited, Instant::now());
        shared.say(&format!(
            "The runtime exited: code={:?} killed={} next={next:?}",
            stopped.code, stopped.killed
        ));
        let _ = events.send(RuntimeEvent::Exited {
            launch: number,
            code: stopped.code,
            next,
        });
        if next != AfterExit::Restart {
            return finish(shared, Some(stopped));
        }
        let mut state = shared.state();
        state.retrying = false;
        state.stopped = false;
    }
}

/// No runtime runs again: whoever waits for one hears so.
fn finish(shared: &Shared, stopped: Option<Stopped>) -> Option<Stopped> {
    shared.state().over = true;
    shared.changed.notify_all();
    stopped
}

/// Starts one launch: the process, and the threads that hear and tell it.
fn start(
    shared: &Arc<Shared>,
    number: u32,
    options: &RuntimeOptions,
    node: &Path,
    bundle: &Path,
    own: &Sender<Command>,
    events: &Sender<RuntimeEvent>,
) -> io::Result<(Arc<Launch>, Child)> {
    let (ours, theirs) = UnixStream::pair()?;
    let mut child = spawn(options, node, bundle, theirs)?;
    for (stream, tag, name) in [
        (
            child
                .stdout
                .take()
                .map(|out| Box::new(out) as Box<dyn Read + Send>),
            None,
            "althar-runtime-stdout",
        ),
        (
            child
                .stderr
                .take()
                .map(|err| Box::new(err) as Box<dyn Read + Send>),
            Some("stderr"),
            "althar-runtime-stderr",
        ),
    ] {
        if let Some(stream) = stream {
            shared.log.keep(stream, tag, name)?;
        }
    }
    let (tell, outgoing) = mpsc::channel::<(u32, Vec<u8>)>();
    let mut writing = ours.try_clone()?;
    std::thread::Builder::new()
        .name("althar-runtime-tell".into())
        .spawn(move || {
            for (c, body) in outgoing {
                if write_channel(&mut writing, c, &body).is_err() {
                    break;
                }
            }
        })?;
    let launch = Arc::new(Launch {
        number,
        pid: child.id(),
        tell,
        windows: Mutex::new(HashMap::new()),
        next: AtomicU32::new(1),
        ended: AtomicBool::new(false),
    });
    {
        let shared = shared.clone();
        let launch = launch.clone();
        let events = events.clone();
        let own = own.clone();
        let mut reading = ours;
        std::thread::Builder::new()
            .name("althar-runtime-hear".into())
            .spawn(move || {
                loop {
                    match read_channel(&mut reading) {
                        Ok(Some((CONTROL, body))) => match decode(&body) {
                            Ok(message) => hear(&shared, &launch, message, &events),
                            Err(error) => {
                                cut(&shared, &reading, &error);
                                break;
                            }
                        },
                        // A window's frame goes on to it unread; one for a window that's gone goes nowhere.
                        Ok(Some((c, body))) => {
                            if let Some(window) = launch.windows().get(&c) {
                                let _ = window.deliver.send(body);
                            }
                        }
                        Ok(None) => break,
                        Err(error) => {
                            cut(&shared, &reading, &error);
                            break;
                        }
                    }
                }
                launch.end();
                let _ = own.send(Command::Ended(launch.number));
            })?;
    }
    shared.state().current = Some(launch.clone());
    shared.changed.notify_all();
    shared.say(&format!(
        "The runtime started: launch={number} pid={}",
        launch.pid
    ));
    let _ = events.send(RuntimeEvent::Started {
        launch: number,
        pid: launch.pid,
    });
    Ok((launch, child))
}

/// Out of step with the runtime: the pipe is cut, which the runtime hears as the app gone, and stops.
fn cut(shared: &Shared, pipe: &UnixStream, error: &io::Error) {
    shared.say(&format!("The pipe to the runtime broke: {error}"));
    let _ = pipe.shutdown(Shutdown::Both);
}

/// Waits for a launch to exit: asked to stop, it has the grace to; cut off from the app, it has the same, as it stops.
fn watch(
    shared: &Shared,
    launch: &Launch,
    child: &mut Child,
    commands: &Receiver<Command>,
) -> Stopped {
    let mut kill_at: Option<Instant> = None;
    let mut killed = false;
    loop {
        match commands.recv_timeout(LOOK) {
            Ok(Command::Shutdown) => {
                launch.post(&ToRuntime::Shutdown);
                kill_at.get_or_insert(Instant::now() + SHUTDOWN_GRACE);
            }
            Ok(Command::Ended(ended)) if ended == launch.number => {
                kill_at.get_or_insert(Instant::now() + SHUTDOWN_GRACE);
            }
            Ok(Command::Ended(_))
            | Err(RecvTimeoutError::Timeout)
            | Err(RecvTimeoutError::Disconnected) => {}
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                return Stopped {
                    code: status.code(),
                    killed,
                };
            }
            Ok(None) => {}
            Err(error) => shared.say(&format!("The runtime couldn't be waited on: {error}")),
        }
        if kill_at.is_some_and(|at| Instant::now() >= at) && !killed {
            shared.say(&format!(
                "The runtime didn't stop within {}s: killed",
                SHUTDOWN_GRACE.as_secs()
            ));
            let _ = child.kill();
            killed = true;
        }
    }
}

/// What the runtime said on the control channel: kept where the app's own state hangs on it, and handed to the app.
/// What the shell doesn't know goes in the log by its type alone, never its contents, which may hold a secret.
fn hear(
    shared: &Shared,
    launch: &Launch,
    message: serde_json::Value,
    events: &Sender<RuntimeEvent>,
) {
    let message = match FromRuntime::read(message) {
        Ok(message) => message,
        Err(kind) => {
            return shared.say(&format!(
                "The runtime said something the app doesn't know: type={kind}"
            ));
        }
    };
    match &message {
        FromRuntime::CloseWindow { c } => {
            launch.forget(*c);
        }
        said if said.stops_the_store() => shared.state().stopped = true,
        _ => {}
    }
    let _ = events.send(RuntimeEvent::Said(message));
}
