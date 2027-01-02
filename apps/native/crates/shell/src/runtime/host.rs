//! The runtime's process as the app keeps it: started, heard, restarted, stopped. One thread watches it (`supervise`).
//! Each launch has a thread that reads the pipe and hands each frame to whose it is, one that writes to it, so the app's
//! threads never wait on the pipe, and one each for its stdout and stderr; each window's connection has one thread for
//! each way.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io;
use std::mem::discriminant;
use std::net::Shutdown;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender, TrySendError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::control::{Ask, FromRuntime, Said, ToRuntime};
use super::fetching::Fetching;
use super::frames::{
    decode, encode, kind_in, read_channel, read_frame, write_channel, write_frame,
};
use super::launch::{
    self, Pipe, Process, bundle_of, find_node, find_program, launching, leaves_no_core,
};
use super::log::RuntimeLog;
use super::proxy;
use super::restarts::{AfterExit, Exited, Restarts};
use super::stream::{self, Stream};
use super::{Role, RuntimeEvent, RuntimeOptions};
use crate::resources;

/// How long a runtime asked to stop has before it is killed: every session stopped and recorded takes a moment.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(20);
/// How often the watching thread looks at the process, between what it's told.
const LOOK: Duration = Duration::from_millis(250);
/// How long a runtime that has exited is still heard, for what it said last: its pipe ends with it, unless what it started
/// has it too.
const LAST_WORDS: Duration = Duration::from_secs(2);
/// How long a window waits for a runtime to be running, as between a crash and its restart.
const CONNECT_WAIT: Duration = Duration::from_secs(30);
/// The control channel's number on the pipe.
const CONTROL: u32 = 0;
/// How much of what the runtime sent a window may wait for the window to read it, in frames and in bytes: past either,
/// the window isn't reading, and its connection is closed, as channels.ts closes one that holds too much, rather than
/// the app keeping all the runtime says. The bytes are a write buffer's, as the runtime's own sockets have
/// (`MAX_WRITE_BUFFER`): room for the largest frame and then some.
const MOST_HELD: usize = 4096;
const MOST_HELD_BYTES: usize = 128 * 1024 * 1024;

/// Althar's runtime, kept running by the app. Dropping it stops the runtime, as [`Runtime::shutdown`] does; so does
/// [`Runtime::stop`], from wherever it is shared, so a window still connecting never keeps the app from quitting.
pub struct Runtime {
    shared: Arc<Shared>,
    commands: Sender<Command>,
    /// What watches the runtime, until it is stopped: whoever stops it first waits for it, and any other after.
    supervisor: Mutex<Option<JoinHandle<Option<Stopped>>>>,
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
    /// What happens to the runtime, for the app.
    events: Sender<RuntimeEvent>,
    state: Mutex<State>,
    changed: Condvar,
}

struct State {
    /// The launch running, while one runs: one that is stopping or has ended stays here until it exits.
    current: Option<Arc<Launch>>,
    /// The last of each message the app said of how things stand, in the order each was first said: what each launch
    /// hears as it starts.
    told: Vec<ToRuntime>,
    /// The app is quitting: no runtime starts again.
    quitting: bool,
    /// The runtime stopped on a store it can't serve.
    stopped: bool,
    /// The person asked to try a profile in use again.
    retrying: bool,
    /// No runtime will run again.
    over: bool,
    /// Until when a profile in use is taken to be so by the runtime of an Althar that crashed or was killed, which is still
    /// stopping: none where there is none.
    left_until: Option<Instant>,
}

/// One launch of the runtime, as the threads that speak to it share it.
struct Launch {
    number: u32,
    pid: u32,
    /// Frames on their way to the pipe: whose, and the body.
    tell: Sender<(u32, Vec<u8>)>,
    open: Mutex<Open>,
    /// What it asks of code hosts and trackers, which the app's client does for it.
    fetching: Fetching,
}

/// What a launch has open, under one lock, so a window or an ask is either taken before the launch ends, and ended with
/// it, or refused.
struct Open {
    /// The pipe has ended: no window opens on it, and nothing waits for it to answer.
    ended: bool,
    /// It was asked to stop: no window opens on it, though it answers what it was asked.
    stopping: bool,
    windows: HashMap<u32, Window>,
    /// The number the next window's connection takes: from 1, as 0 is the control channel's, and never one used before
    /// on this pipe; none once every number has been.
    next: Option<u32>,
    /// What the app asked that the runtime hasn't answered yet, by request: answered as gone if it ends first.
    asks: HashMap<String, Ask>,
}

/// A window's connection, as the pipe's reader reaches it.
struct Window {
    /// What the runtime sent it, on its way to the window's stream.
    deliver: SyncSender<Vec<u8>>,
    /// The bytes of it not yet written to the stream.
    held: Arc<AtomicUsize>,
    /// The shell's end of the window's stream, to end it by.
    end: Stream,
}

enum Command {
    /// Ask the running runtime to stop, and kill it after the grace.
    Shutdown,
    /// The pipe to a launch ended: its runtime is going, or was cut off.
    Ended(u32),
}

fn not_running() -> io::Error {
    io::Error::new(
        io::ErrorKind::NotConnected,
        "Althar's runtime isn't running",
    )
}

impl Runtime {
    /// Starts the runtime, and keeps it running: what happens to it comes to the receiver. `options` makes what each
    /// launch is started with, read again for each, as Electron's main reads the language, the folder for tasks and the
    /// account's flag again each time it starts one.
    pub fn start(
        mut options: impl FnMut() -> RuntimeOptions + Send + 'static,
    ) -> io::Result<(Runtime, Receiver<RuntimeEvent>)> {
        let first = options();
        // Found at once, so an app with no Node or no bundle hears so from here, not from the first launch.
        find_node(first.node.as_deref())?;
        let program = find_program(first.program.as_deref());
        bundle_of(program.as_deref(), first.bundle.as_deref())?;
        let (events, received) = mpsc::channel();
        let shared = Arc::new(Shared {
            log: RuntimeLog::open(&first.logs, resources::folder().is_none())?,
            events,
            state: Mutex::new(State {
                current: None,
                told: Vec::new(),
                quitting: false,
                stopped: false,
                retrying: false,
                over: false,
                left_until: None,
            }),
            changed: Condvar::new(),
        });
        leaves_no_core();
        let (commands, heard) = mpsc::channel();
        let supervisor = {
            let shared = shared.clone();
            let own = commands.clone();
            let mut first = Some(first);
            let mut each = move || first.take().unwrap_or_else(&mut options);
            std::thread::Builder::new()
                .name("althar-runtime".into())
                .spawn(move || supervise(&shared, &mut each, &heard, &own))?
        };
        Ok((
            Runtime {
                shared,
                commands,
                supervisor: Mutex::new(Some(supervisor)),
            },
            received,
        ))
    }

    /// Tells the runtime something: whether the runtime hears it, now or as the next one starts.
    ///
    /// What says how things stand ([`ToRuntime::is_state`]) is kept, the last of each, and each runtime that starts
    /// hears it, as between a crash and the restart: so it's always heard. An ask with no runtime to answer it, or one
    /// that ends before it does, is answered as gone, as Electron's main answers it ([`RuntimeEvent::Said`]); anything
    /// else said with none running goes unheard, and the log says so.
    pub fn post(&self, message: ToRuntime) -> bool {
        let mut state = self.shared.state();
        if message.is_state() {
            // Under the lock a launch is begun under (`begin`): each launch hears it once, from here or as it starts.
            if let Some(launch) = &state.current {
                launch.say(&message.to_json());
            }
            let kind = discriminant(&message);
            match state
                .told
                .iter_mut()
                .find(|told| discriminant(&**told) == kind)
            {
                Some(told) => *told = message,
                None => state.told.push(message),
            }
            return true;
        }
        let launch = state.current.clone();
        drop(state);
        let heard = launch.is_some_and(|launch| launch.post(&message));
        if !heard {
            match message.ask() {
                Some((request_id, ask)) => {
                    let _ = self
                        .shared
                        .events
                        .send(RuntimeEvent::Said(ask.gone(request_id.to_owned())));
                }
                None => self.shared.say(&format!(
                    "The app said something with no runtime to hear it: type={}",
                    message.kind()
                )),
            }
        }
        heard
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
    pub fn connect_window(&self) -> io::Result<Stream> {
        self.connect(Role::Window, CONNECT_WAIT)
    }

    /// Opens a connection as `role`, waiting at most `wait` for a runtime to be running: one that is stopping, or whose
    /// pipe has ended, is as none, and the next is waited for.
    pub fn connect(&self, role: Role, wait: Duration) -> io::Result<Stream> {
        let by = Instant::now() + wait;
        let mut state = self.shared.state();
        loop {
            if state.over {
                return Err(not_running());
            }
            if let Some(launch) = state.current.clone() {
                drop(state);
                if let Some(stream) = launch.connect(role)? {
                    return Ok(stream);
                }
                state = self.shared.state();
                // A launch after it has started already: tried at once.
                if !state
                    .current
                    .as_ref()
                    .is_some_and(|current| Arc::ptr_eq(current, &launch))
                {
                    continue;
                }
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
    pub fn shutdown(self) -> Option<Stopped> {
        self.stop()
    }

    /// Stops it as [`Runtime::shutdown`] does, wherever it is shared: a window waiting to connect, or for the
    /// runtime's ready, is let go as it stops. Asked again meanwhile, it waits for the first to finish; after, it does
    /// nothing.
    pub fn stop(&self) -> Option<Stopped> {
        let mut supervisor = self
            .supervisor
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let watching = supervisor.take()?;
        self.shared.state().quitting = true;
        let _ = self.commands.send(Command::Shutdown);
        let stopped = watching.join().ok().flatten();
        self.shared.log.flush(Duration::from_secs(1));
        stopped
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

    /// Makes `launch` the running one, after telling it what the app last said of how things stand: under the lock
    /// [`Runtime::post`] takes, so it hears each of those once, and before anything the app says after.
    fn begin(&self, launch: &Arc<Launch>) {
        let mut state = self.state();
        for told in &state.told {
            launch.say(&told.to_json());
        }
        state.current = Some(launch.clone());
        drop(state);
        self.changed.notify_all();
    }
}

impl Launch {
    fn new(number: u32, pid: u32, tell: Sender<(u32, Vec<u8>)>) -> Launch {
        let says = tell.clone();
        Launch {
            fetching: Fetching::new(move |said| {
                encode(said).is_ok_and(|body| says.send((CONTROL, body)).is_ok())
            }),
            number,
            pid,
            tell,
            open: Mutex::new(Open {
                ended: false,
                stopping: false,
                windows: HashMap::new(),
                next: Some(1),
                asks: HashMap::new(),
            }),
        }
    }

    fn open(&self) -> MutexGuard<'_, Open> {
        self.open
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Puts a message on the control channel: whether it went.
    fn say(&self, message: &Value) -> bool {
        encode(message).is_ok_and(|body| self.tell.send((CONTROL, body)).is_ok())
    }

    /// Tells it what the app says, keeping an ask until it is answered: false where its pipe has ended, and it hears
    /// nothing more.
    fn post(&self, message: &ToRuntime) -> bool {
        let Ok(body) = encode(&message.to_json()) else {
            return false;
        };
        let mut open = self.open();
        if open.ended || self.tell.send((CONTROL, body)).is_err() {
            return false;
        }
        if let Some((request_id, ask)) = message.ask() {
            open.asks.insert(request_id.to_owned(), ask);
        }
        true
    }

    /// The runtime answered an ask of the app's.
    fn answered(&self, request_id: &str) {
        self.open().asks.remove(request_id);
    }

    /// Opens a connection on the pipe: the runtime hears `open-window` before any frame of it, as the pipe keeps order.
    /// The app gets one end of a stream of its own; the shell keeps the other, and a thread each way passes the frames.
    /// None where the launch is stopping or has ended.
    fn connect(self: &Arc<Self>, role: Role) -> io::Result<Option<Stream>> {
        let (app, ours) = stream::pair()?;
        let (deliver, delivered) = mpsc::sync_channel::<Vec<u8>>(MOST_HELD);
        let held = Arc::new(AtomicUsize::new(0));
        let c = {
            let mut open = self.open();
            if open.ended || open.stopping {
                return Ok(None);
            }
            let c = open.next.ok_or_else(|| {
                io::Error::other("every connection's number on the runtime's pipe has been used")
            })?;
            open.next = c.checked_add(1);
            open.windows.insert(
                c,
                Window {
                    deliver,
                    held: held.clone(),
                    end: ours.try_clone()?,
                },
            );
            // Said under the lock, so it comes before anything of the window's, its `close-window` too.
            self.say(&Said::OpenWindow { c, role }.to_json());
            c
        };
        if let Err(error) = self.pass(c, ours, delivered, held) {
            if self.forget(c) {
                self.say(&Said::CloseWindow { c }.to_json());
            }
            return Err(error);
        }
        Ok(Some(app))
    }

    /// Starts the threads that pass a window's frames: what the runtime sent it to its stream, and what it sends to the
    /// pipe, until its stream ends.
    fn pass(
        self: &Arc<Self>,
        c: u32,
        ours: Stream,
        delivered: Receiver<Vec<u8>>,
        held: Arc<AtomicUsize>,
    ) -> io::Result<()> {
        let mut writing = ours.try_clone()?;
        std::thread::Builder::new()
            .name(format!("althar-window-{c}-in"))
            .spawn(move || {
                for body in delivered {
                    let length = body.len();
                    let written = write_frame(&mut writing, &body);
                    held.fetch_sub(length, Ordering::AcqRel);
                    if written.is_err() {
                        break;
                    }
                }
            })?;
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
                    launch.say(&Said::CloseWindow { c }.to_json());
                }
            })?;
        Ok(())
    }

    /// Hands what the runtime sent a window on to it; one that holds too much already isn't reading, and its connection
    /// is closed.
    fn deliver(&self, shared: &Shared, c: u32, body: Vec<u8>) {
        let handed = match self.open().windows.get(&c) {
            Some(window) => window.hand(body),
            // A window that's gone: its frame goes nowhere.
            None => return,
        };
        if !handed && self.forget(c) {
            shared.say(&format!(
                "A window's connection held more than it read, so it was closed: c={c}"
            ));
            self.say(&Said::CloseWindow { c }.to_json());
        }
    }

    /// Ends a window's connection on the app's side: its stream ends, and both its threads with it. Whether it was open.
    fn forget(&self, c: u32) -> bool {
        let Some(window) = self.open().windows.remove(&c) else {
            return false;
        };
        let _ = stream::end(&window.end);
        true
    }

    /// It was asked to stop: no window opens on it again.
    fn stopping(&self) {
        self.open().stopping = true;
    }

    /// The pipe is over: so is every window's connection on it, and every ask it didn't answer is answered as gone.
    fn end(&self, shared: &Shared) {
        let (windows, asks) = {
            let mut open = self.open();
            open.ended = true;
            (
                std::mem::take(&mut open.windows),
                std::mem::take(&mut open.asks),
            )
        };
        self.fetching.end();
        for window in windows.into_values() {
            let _ = stream::end(&window.end);
        }
        for (request_id, ask) in asks {
            let _ = shared.events.send(RuntimeEvent::Said(ask.gone(request_id)));
        }
    }
}

impl Window {
    /// Passes a frame on to the window's stream: false where it holds too much of what it was sent already.
    fn hand(&self, body: Vec<u8>) -> bool {
        let length = body.len();
        if self.held.fetch_add(length, Ordering::AcqRel) + length > MOST_HELD_BYTES {
            self.held.fetch_sub(length, Ordering::AcqRel);
            return false;
        }
        match self.deliver.try_send(body) {
            Ok(()) => true,
            Err(error) => {
                self.held.fetch_sub(length, Ordering::AcqRel);
                // A stream that ended is no reason to close it: its reading thread says so to the runtime already.
                matches!(error, TrySendError::Disconnected(_))
            }
        }
    }
}

/// Starts the runtime, and again after each crash it may, until the app quits or it gives up: how the last one stopped.
fn supervise(
    shared: &Arc<Shared>,
    options: &mut dyn FnMut() -> RuntimeOptions,
    commands: &Receiver<Command>,
    own: &Sender<Command>,
) -> Option<Stopped> {
    // The end-to-end tests' stand-in for a runtime that never runs (Electron's `noRuntime`): the window's failure screen.
    if cfg!(feature = "test-hooks") && std::env::var("ALTHAR_NO_RUNTIME").is_ok_and(|on| on == "1")
    {
        return finish(shared, None);
    }
    let mut restarts = Restarts::default();
    let mut number = 0;
    loop {
        // What was asked of the launch before is no word to the next.
        while commands.try_recv().is_ok() {}
        if shared.state().quitting {
            return finish(shared, None);
        }
        number += 1;
        let (launch, mut process) = match start(shared, number, &options(), own) {
            Ok(started) => started,
            Err(error) => {
                shared.say(&format!("The runtime couldn't start: {error}"));
                let _ = shared.events.send(RuntimeEvent::Exited {
                    launch: number,
                    code: None,
                    next: AfterExit::GiveUp,
                });
                return finish(shared, None);
            }
        };
        let stopped = watch(shared, &launch, &mut process, commands);
        launch.end(shared);
        let exited = {
            let mut state = shared.state();
            state.current = None;
            Exited {
                quitting: state.quitting,
                stopped: state.stopped,
                retrying: state.retrying,
            }
        };
        shared.changed.notify_all();
        let next = restarts.after(exited, Instant::now());
        shared.say(&format!(
            "The runtime exited: code={:?} killed={} next={next:?}",
            stopped.code, stopped.killed
        ));
        let _ = shared.events.send(RuntimeEvent::Exited {
            launch: number,
            code: stopped.code,
            next,
        });
        if next != AfterExit::Restart && (exited.quitting || !exited.stopped) {
            return finish(shared, Some(stopped));
        }
        // One that stopped on its store and has gone by itself leaves the person's Try again to start another.
        if next != AfterExit::Restart && !tries_again(shared, commands) {
            return finish(shared, Some(stopped));
        }
        if shared.state().left_until.is_some() {
            std::thread::sleep(LOOK);
        }
        let mut state = shared.state();
        state.retrying = false;
        state.stopped = false;
    }
}

/// Waits for the person to try again: false where the app quits instead.
fn tries_again(shared: &Shared, commands: &Receiver<Command>) -> bool {
    // Either asks for a stop, though nothing runs.
    while let Ok(asked) = commands.recv() {
        if matches!(asked, Command::Shutdown) {
            return !shared.state().quitting;
        }
    }
    false
}

/// The file the runtime's process is named in, beside the store it has open: a launch after a crash reads whose it was.
const PROCESS: &str = "runtime.pid";

/// Whether a process runs.
fn runs(process: u32) -> bool {
    #[cfg(unix)]
    {
        // SAFETY: signal 0 sends nothing: it only asks whether the process is there.
        libc::pid_t::try_from(process)
            .is_ok_and(|process| process > 1 && unsafe { libc::kill(process, 0) } == 0)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, WAIT_TIMEOUT};
        use windows_sys::Win32::System::Threading::{
            OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
        };
        // SAFETY: the handle is this call's own, asked once and closed.
        unsafe {
            let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, process);
            if process.is_null() {
                return false;
            }
            let running = WaitForSingleObject(process, 0) == WAIT_TIMEOUT;
            CloseHandle(process);
            running
        }
    }
}

/// Keeps the runtime's process in the profile; as the app starts, whether the one kept by an Althar before it runs still. That
/// Althar has gone, as this one holds the profile, so its runtime is stopping.
fn keeps_process(shared: &Shared, number: u32, profile: &Path, process: u32) {
    let file = profile.join(PROCESS);
    if number == 1 {
        let before = std::fs::read_to_string(&file)
            .ok()
            .and_then(|kept| kept.trim().parse().ok());
        if before.is_some_and(runs) {
            shared.state().left_until = Some(Instant::now() + SHUTDOWN_GRACE + LOOK * 4);
        }
    }
    let kept =
        std::fs::create_dir_all(profile).and_then(|()| std::fs::write(&file, process.to_string()));
    if let Err(error) = kept {
        shared.say(&format!("The runtime's process isn't kept: {error}"));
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
    own: &Sender<Command>,
) -> io::Result<(Arc<Launch>, Process)> {
    let node = find_node(options.node.as_deref())?;
    let program = find_program(options.program.as_deref());
    let bundle = bundle_of(program.as_deref(), options.bundle.as_deref())?;
    #[cfg(target_os = "linux")]
    let inherited: Vec<(OsString, OsString)> = crate::system::graphics::given().collect();
    #[cfg(not(target_os = "linux"))]
    let inherited: Vec<(OsString, OsString)> = std::env::vars_os().collect();
    let system = proxy::system(&|name| std::env::var(name).ok());
    let (ours, mut process) = launch::start(launching(
        options,
        &node,
        &bundle,
        program.as_deref(),
        &inherited,
        system,
    ))?;
    keeps_process(shared, number, &options.profile, process.pid());
    let (stdout, stderr) = process.outputs();
    for (output, tag, name) in [
        (stdout, None, "althar-runtime-stdout"),
        (stderr, Some("stderr"), "althar-runtime-stderr"),
    ] {
        if let Some(output) = output {
            shared.log.keep(output, tag, name)?;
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
    let launch = Arc::new(Launch::new(number, process.pid(), tell));
    // Nothing it says is heard before the app knows it started: why it can't open its store, said first, would go
    // under the start.
    let (known, starts) = mpsc::channel::<()>();
    {
        let shared = shared.clone();
        let launch = launch.clone();
        let own = own.clone();
        let mut reading = ours;
        std::thread::Builder::new()
            .name("althar-runtime-hear".into())
            .spawn(move || {
                let _ = starts.recv();
                loop {
                    match read_channel(&mut reading) {
                        Ok(Some((CONTROL, body))) => match decode(&body) {
                            Ok(message) => hear(&shared, &launch, message),
                            // One message that can't be read is passed over, as channels.ts passes over one it can't
                            // write: the frames are still in step, and the runtime goes on. The error names a place in
                            // it, never what it holds.
                            Err(error) => shared.say(&format!(
                                "The runtime said something that couldn't be read, passed over: type={} {error}",
                                kind_in(&body).unwrap_or("(unknown)")
                            )),
                        },
                        Ok(Some((c, body))) => launch.deliver(&shared, c, body),
                        Ok(None) => break,
                        Err(error) => {
                            cut(&shared, &reading, &error);
                            break;
                        }
                    }
                }
                launch.end(&shared);
                let _ = own.send(Command::Ended(launch.number));
            })?;
    }
    shared.begin(&launch);
    shared.say(&format!(
        "The runtime started: launch={number} pid={}",
        launch.pid
    ));
    let _ = shared.events.send(RuntimeEvent::Started {
        launch: number,
        pid: launch.pid,
    });
    let _ = known.send(());
    Ok((launch, process))
}

/// Out of step with the runtime, as a frame's length no frame may have: the pipe is cut, which the runtime hears as the
/// app gone, and stops.
fn cut(shared: &Shared, pipe: &Pipe, error: &io::Error) {
    shared.say(&format!("The pipe to the runtime broke: {error}"));
    let _ = pipe.shutdown(Shutdown::Both);
}

/// Waits for a launch to exit, and for all it said to be heard: what follows its exit hangs on it. Asked to stop, it has the
/// grace to; cut off from the app, it has the same, as it stops.
fn watch(
    shared: &Shared,
    launch: &Launch,
    process: &mut Process,
    commands: &Receiver<Command>,
) -> Stopped {
    let mut kill_at: Option<Instant> = None;
    let mut killed = false;
    let mut heard = false;
    loop {
        match commands.recv_timeout(LOOK) {
            Ok(Command::Shutdown) => {
                launch.stopping();
                launch.say(&Said::Shutdown.to_json());
                kill_at.get_or_insert(Instant::now() + SHUTDOWN_GRACE);
            }
            Ok(Command::Ended(ended)) if ended == launch.number => {
                heard = true;
                kill_at.get_or_insert(Instant::now() + SHUTDOWN_GRACE);
            }
            Ok(Command::Ended(_))
            | Err(RecvTimeoutError::Timeout)
            | Err(RecvTimeoutError::Disconnected) => {}
        }
        match process.exited() {
            Ok(Some(code)) => {
                let by = Instant::now() + LAST_WORDS;
                while !heard {
                    // A stop asked for meanwhile has what it asks for: the app's state says what comes next.
                    match commands.recv_timeout(by.saturating_duration_since(Instant::now())) {
                        Ok(Command::Ended(ended)) => heard = ended == launch.number,
                        Ok(Command::Shutdown) => {}
                        Err(_) => break,
                    }
                }
                return Stopped { code, killed };
            }
            Ok(None) => {}
            Err(error) => shared.say(&format!("The runtime couldn't be waited on: {error}")),
        }
        if kill_at.is_some_and(|at| Instant::now() >= at) && !killed {
            shared.say(&format!(
                "The runtime didn't stop within {}s: killed",
                SHUTDOWN_GRACE.as_secs()
            ));
            let _ = process.kill();
            killed = true;
        }
    }
}

/// Whether a profile in use is to be tried again by itself; it is then, as if the person asked.
fn waits_for_the_last(shared: &Shared) -> bool {
    let mut state = shared.state();
    if state.quitting || !state.left_until.is_some_and(|until| Instant::now() < until) {
        state.left_until = None;
        return false;
    }
    (state.stopped, state.retrying) = (true, true);
    true
}

/// What the runtime said on the control channel: kept where the app's own state hangs on it, and handed to the app.
/// What the shell doesn't know goes in the log by its type alone, never its contents, which may hold a secret.
fn hear(shared: &Shared, launch: &Launch, message: Value) {
    let kind = message.get("type").and_then(Value::as_str);
    if let Some(kind) = kind.filter(|kind| Fetching::is_of(kind)).map(str::to_owned) {
        return match serde_json::from_value(message) {
            Ok(asks) => launch.fetching.hear(asks),
            Err(_) => shared.say(&format!(
                "The runtime said something the app doesn't know: type={kind}"
            )),
        };
    }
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
        // The runtime an Althar before this one left is stopping still: tried again until it has had its time to, and not
        // said, as there is no other Althar for the person to close.
        FromRuntime::ProfileInUse { .. } if waits_for_the_last(shared) => {
            shared.say("The profile is held by the runtime of an Althar that ended: tried again");
            launch.stopping();
            launch.say(&Said::Shutdown.to_json());
            return;
        }
        said if said.stops_the_store() => shared.state().stopped = true,
        said => {
            if let Some(request_id) = said.answers() {
                launch.answered(request_id);
            }
        }
    }
    let _ = shared.events.send(RuntimeEvent::Said(message));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// What the threads share, with no runtime: its log in a folder of the test's own.
    fn shared(name: &str) -> (Arc<Shared>, Receiver<RuntimeEvent>) {
        let dir =
            std::env::temp_dir().join(format!("althar-shell-host-{name}-{}", std::process::id()));
        let (events, received) = mpsc::channel();
        let shared = Arc::new(Shared {
            log: RuntimeLog::open(&dir, false).unwrap(),
            events,
            state: Mutex::new(State {
                current: None,
                told: Vec::new(),
                quitting: false,
                stopped: false,
                retrying: false,
                over: false,
                left_until: None,
            }),
            changed: Condvar::new(),
        });
        (shared, received)
    }

    /// A launch with no process, and what it would put on the pipe.
    fn launch(number: u32) -> (Arc<Launch>, Receiver<(u32, Vec<u8>)>) {
        let (tell, told) = mpsc::channel();
        (Arc::new(Launch::new(number, 0, tell)), told)
    }

    /// The app's side of a runtime, with no thread watching it.
    fn runtime(shared: &Arc<Shared>) -> Runtime {
        Runtime {
            shared: shared.clone(),
            commands: mpsc::channel().0,
            supervisor: Mutex::new(None),
        }
    }

    /// What has been put on the pipe so far: each frame's connection, and the control channel's messages read.
    fn said(told: &Receiver<(u32, Vec<u8>)>) -> Vec<(u32, Value)> {
        told.try_iter()
            .map(|(c, body)| {
                (
                    c,
                    if c == CONTROL {
                        decode(&body).unwrap()
                    } else {
                        json!(body.len())
                    },
                )
            })
            .collect()
    }

    #[cfg(unix)]
    #[test]
    fn a_runtime_that_has_exited_is_over_only_once_its_last_words_are_heard() {
        let (shared, _events) = shared("last-words");
        let (launch, _told) = launch(1);
        let (own, commands) = mpsc::channel();
        let child = std::process::Command::new("true").spawn().unwrap();
        let mut process = Process::of(child);
        let hears = {
            let shared = shared.clone();
            std::thread::spawn(move || {
                // Well after the exit is seen.
                std::thread::sleep(LOOK * 3);
                shared.state().stopped = true;
                let _ = own.send(Command::Ended(1));
            })
        };
        let stopped = watch(&shared, &launch, &mut process, &commands);
        assert!(shared.state().stopped);
        assert_eq!(stopped.code, Some(0));
        hears.join().unwrap();
    }

    #[test]
    fn tells_each_launch_the_last_of_how_things_stand_and_answers_an_ask_with_none_as_gone() {
        let (shared, events) = shared("state");
        let runtime = runtime(&shared);
        assert!(runtime.post(ToRuntime::FirstScreen));
        assert!(runtime.post(ToRuntime::Language {
            locale: "en".into()
        }));
        assert!(runtime.post(ToRuntime::Online { online: false }));
        assert!(runtime.post(ToRuntime::Language {
            locale: "fr".into()
        }));
        assert!(!runtime.post(ToRuntime::Names {
            request_id: "names".into()
        }));
        assert!(!runtime.post(ToRuntime::PageDone {
            request_id: "page".into(),
            answer: Default::default()
        }));
        assert!(matches!(
            events.try_recv(),
            Ok(RuntimeEvent::Said(FromRuntime::Names { request_id, answer })) if request_id == "names" && answer.value.is_none()
        ));
        assert!(events.try_recv().is_err());

        let (first, told) = launch(1);
        shared.begin(&first);
        assert!(runtime.post(ToRuntime::Online { online: true }));
        assert_eq!(
            said(&told),
            vec![
                (0, json!({ "type": "first-screen" })),
                (0, json!({ "type": "language", "locale": "fr" })),
                (0, json!({ "type": "online", "online": false })),
                (0, json!({ "type": "online", "online": true })),
            ]
        );

        // The next launch hears the same, the last of each, without the app saying it again.
        first.end(&shared);
        let (second, told) = launch(2);
        shared.begin(&second);
        assert_eq!(
            said(&told),
            vec![
                (0, json!({ "type": "first-screen" })),
                (0, json!({ "type": "language", "locale": "fr" })),
                (0, json!({ "type": "online", "online": true })),
            ]
        );
    }

    #[test]
    fn answers_as_gone_what_a_launch_ended_without_answering_and_opens_nothing_on_it() {
        let (shared, events) = shared("asks");
        let runtime = runtime(&shared);
        let (launch, told) = launch(1);
        shared.begin(&launch);
        assert!(runtime.post(ToRuntime::Work {
            request_id: "work".into()
        }));
        assert!(runtime.post(ToRuntime::AllowFolder {
            request_id: "folder".into(),
            path: "/p".into()
        }));
        assert!(runtime.post(ToRuntime::SettledAmong {
            request_id: "settled".into(),
            owners: vec!["t".into()]
        }));
        hear(
            &shared,
            &launch,
            json!({ "type": "work", "requestId": "work", "value": { "sessions": 1 } }),
        );
        assert_eq!(said(&told).len(), 3);
        launch.end(&shared);
        let mut heard: Vec<_> = events.try_iter().collect();
        assert!(
            matches!(heard.remove(0), RuntimeEvent::Said(FromRuntime::Work { answer, .. }) if answer.value.is_some())
        );
        heard.sort_by_key(|event| format!("{event:?}"));
        assert!(matches!(
            &heard[..],
            [
                RuntimeEvent::Said(FromRuntime::FolderAllowed { request_id: folder, grant: None }),
                RuntimeEvent::Said(FromRuntime::SettledAmong { request_id: settled, value }),
            ] if folder == "folder" && settled == "settled" && value.is_empty()
        ));

        // Ended, it takes no ask and opens no window: the ask is answered as gone at once.
        assert!(launch.connect(Role::Window).unwrap().is_none());
        assert!(!runtime.post(ToRuntime::Facts {
            request_id: "facts".into(),
            thread_id: None
        }));
        assert!(matches!(
            events.try_recv(),
            Ok(RuntimeEvent::Said(FromRuntime::Facts { request_id, .. })) if request_id == "facts"
        ));
        assert!(said(&told).is_empty());
    }

    #[test]
    fn waits_past_a_launch_that_is_stopping_for_the_next() {
        let (shared, _events) = shared("connect");
        let (stopping, _) = launch(1);
        shared.begin(&stopping);
        stopping.stopping();
        let waiting = {
            let shared = shared.clone();
            std::thread::spawn(move || {
                runtime(&shared).connect(Role::Window, Duration::from_secs(10))
            })
        };
        std::thread::sleep(Duration::from_millis(50));
        assert!(!waiting.is_finished(), "a stopping launch is none");
        stopping.end(&shared);
        shared.state().current = None;
        let (next, told) = launch(2);
        shared.begin(&next);
        let _connected = waiting.join().unwrap().unwrap();
        assert_eq!(
            said(&told),
            vec![(
                0,
                json!({ "type": "open-window", "c": 1, "role": "window" })
            )]
        );

        // Once no runtime will run again, nothing waits.
        next.end(&shared);
        finish(&shared, None);
        let error = runtime(&shared)
            .connect(Role::Window, Duration::from_secs(10))
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotConnected);
    }

    #[test]
    fn numbers_each_connection_once_and_never_wraps_to_the_control_channel() {
        let (launch, told) = launch(1);
        launch.open().next = Some(u32::MAX);
        let _last = launch.connect(Role::Internal).unwrap().unwrap();
        assert!(launch.connect(Role::Window).is_err());
        assert_eq!(
            said(&told),
            vec![(
                0,
                json!({ "type": "open-window", "c": u32::MAX, "role": "internal" })
            )]
        );
    }

    #[test]
    fn closes_a_window_that_reads_nothing_once_it_holds_too_much_and_only_that_one() {
        let (shared, _events) = shared("held");
        let (launch, told) = launch(1);
        let unread = launch.connect(Role::Window).unwrap().unwrap();
        let mut reading = launch.connect(Role::Window).unwrap().unwrap();
        let mut sent = 0;
        while launch.open().windows.contains_key(&1) {
            launch.deliver(&shared, 1, vec![b'x'; 100]);
            sent += 1;
            assert!(sent < 100_000, "a window that reads nothing is closed");
        }
        // It held its stream's buffer and its queue, then no more.
        assert!(sent > MOST_HELD, "{sent}");
        assert_eq!(
            said(&told)
                .into_iter()
                .filter(|(c, _)| *c == CONTROL)
                .map(|(_, message)| message)
                .collect::<Vec<_>>(),
            vec![
                json!({ "type": "open-window", "c": 1, "role": "window" }),
                json!({ "type": "open-window", "c": 2, "role": "window" }),
                json!({ "type": "close-window", "c": 1 }),
            ]
        );
        launch.deliver(&shared, 2, b"[0]".to_vec());
        assert_eq!(read_frame(&mut reading).unwrap(), Some(b"[0]".to_vec()));
        drop(unread);
    }
}
