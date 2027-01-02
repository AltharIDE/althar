//! The sessions a task's lead uses this computer's screen and apps in (`main/computer/sessions.ts`): asked for once a
//! turn and allowed by the person, in Althar's own window alone; each app one task's at a time, and the whole display
//! every app's; paused, resumed and stopped by the person at once, whatever call is under way.
//!
//! A call waits for its answer on the thread that makes it. What changed is told while the sessions are held, so
//! [`Computer::changed`] only passes it on.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use althar_client::computer::{
    Ask, ComputerSessions, ComputerState, ComputerWindow, Control, Phase, Seen,
};
use althar_words::words;
use base64::Engine as _;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::calls::{Call, Decision, Done, Owner, Picture, Said, is_id};
use super::display::Frame;

const ASK_FOR: Duration = Duration::from_secs(150);
const IDLE: Duration = Duration::from_secs(5 * 60);
const MOST_SESSIONS: usize = 12;

/// A window open on this computer, as the driver tells it from the others.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeWindow {
    pub pid: i64,
    pub handle: String,
    pub app: String,
    pub title: String,
}

/// An app installed on this computer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeApp {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running: Option<bool>,
}

impl NativeApp {
    fn is(&self, other: &NativeApp) -> bool {
        fn known(app: &NativeApp) -> &str {
            app.bundle_id
                .as_deref()
                .or(app.path.as_deref())
                .unwrap_or(&app.name)
        }
        known(self) == known(other)
    }
}

/// What the driver came back with (`NativeResult`).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum NativeResult {
    Inventory {
        value: Inventory,
    },
    Launched {
        windows: Vec<NativeWindow>,
    },
    Observed {
        answer: Said,
        #[serde(default)]
        picture: Option<Picture>,
        #[serde(default)]
        frame: Option<NativeFrame>,
    },
    Acted {
        answer: Said,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct NativeFrame {
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Inventory {
    pub windows: Vec<NativeWindow>,
    pub apps: Vec<NativeApp>,
}

/// What drives this computer for one session: a process of its own ([`super::worker`]).
pub trait Worker: Send + Sync {
    /// Asks the driver for `call` (`NativeCall`) and waits for what it came to; why it didn't, where it stopped.
    fn run(&self, call: Value) -> Result<NativeResult, String>;
    /// Stops it, whatever it is doing, and calls `gone` once it has gone.
    fn stop(&self, gone: Box<dyn FnOnce() + Send>);
}

/// Which of the system's grants Althar has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grants {
    pub screen: bool,
    pub access: bool,
}

/// This computer, as the sessions need it.
pub trait Computer: Send + Sync {
    fn worker(&self) -> Arc<dyn Worker>;
    /// Passes on how a session stands; it never comes back to the sessions from here.
    fn changed(&self, state: ComputerState);
    /// Whether a window is there for the person to answer in.
    fn can_ask(&self) -> bool;
    fn can_share_display(&self) -> bool;
    fn available(&self) -> bool;
    /// What the system lets Althar do, where it has a say (macOS).
    fn grants(&self) -> Option<Grants> {
        None
    }
    /// What keeps an input to the whole display off Althar's own windows, where something does.
    fn display_problem(&self, _: &Call, _: Option<Frame>) -> Option<String> {
        None
    }
    /// Why no task may go on using it now, where one mayn't: nobody is there. Asked each second there is a session.
    fn over(&self) -> Option<&'static str> {
        None
    }
}

/// The task's turn called one of its calls off, or its runtime went.
#[derive(Default)]
pub struct Cancel {
    off: AtomicBool,
    /// The session whose call it is, while it is under way.
    calling: Mutex<Option<(String, u64)>>,
}

impl Cancel {
    pub(super) fn is_off(&self) -> bool {
        self.off.load(Ordering::SeqCst)
    }
}

struct Pending {
    id: String,
    reason: String,
    found: Inventory,
    until: Instant,
    settle: Sender<Done>,
}

struct Session {
    /// Which session it is, of all there have been.
    serial: u64,
    owner: Owner,
    worker: Arc<dyn Worker>,
    windows: IndexMap<String, NativeWindow>,
    apps: IndexMap<String, NativeApp>,
    /// The apps it has used, their names by process: another task's turn leaves them to it until its own ends.
    held: IndexMap<i64, String>,
    /// It has sent input to the whole display, which can reach any app: another task's turn leaves them all to it.
    display: bool,
    pending: Option<Pending>,
    until: Instant,
    /// The person let it use this computer for its turn: a later request only finds what opened since.
    allowed: bool,
    preview: Option<Seen>,
    frame: Option<Frame>,
    desktop: bool,
    foreground: bool,
    paused: bool,
    busy: bool,
    generation: u64,
    action: String,
}

#[derive(Default)]
struct State {
    sessions: IndexMap<String, Session>,
    /// The session whose input has the foreground now.
    foreground: Option<u64>,
    /// How many drivers were stopped and haven't gone.
    closing: usize,
    serials: u64,
    keeping: bool,
}

struct Inner {
    computer: Arc<dyn Computer>,
    state: Mutex<State>,
}

/// Every task's session on this computer. Clones are the same.
#[derive(Clone)]
pub struct Sessions {
    inner: Arc<Inner>,
}

fn said(text: impl Into<String>) -> Done {
    Ok(Said {
        text: text.into(),
        picture: None,
    })
}

fn refused(why: impl Into<String>) -> Done {
    Err(why.into())
}

fn using(what: &str) -> Done {
    refused(format!(
        "Another task is using {what}. Wait for its turn to end."
    ))
}

/// A picture as its card shows it.
fn seen_of(target: &str, picture: &Picture) -> Option<Seen> {
    let file = base64::engine::general_purpose::STANDARD
        .decode(&picture.data)
        .ok()?;
    Some(Seen {
        target: target.to_owned(),
        mime_type: picture.mime_type.clone(),
        file: file.into(),
    })
}

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// What the system hasn't let Althar do, said so a task can pass it on: without both, every window comes back nameless
/// and empty.
fn missing(grants: Option<Grants>) -> Option<String> {
    let grants = grants?;
    let off: Vec<&str> = [
        (!grants.screen).then_some("Screen Recording"),
        (!grants.access).then_some("Accessibility"),
    ]
    .into_iter()
    .flatten()
    .collect();
    let are = match off.len() {
        0 => return None,
        1 => "is",
        _ => "are",
    };
    let off = off.join(" and ");
    Some(format!(
        "macOS hasn’t let Althar see or use other apps: {off} {are} off for Althar in System Settings › Privacy & Security. Tell the person: they switch it on once, then reopen Althar, and you can request again."
    ))
}

fn plain(name: &str) -> String {
    let name = name.trim().to_lowercase();
    name.strip_suffix(".app").map(str::to_owned).unwrap_or(name)
}

/// How many letters to add, drop or change to turn one name into the other.
fn edits(one: &str, other: &str) -> usize {
    let (one, other): (Vec<char>, Vec<char>) = (one.chars().collect(), other.chars().collect());
    let mut row: Vec<usize> = (0..=other.len()).collect();
    for (at, letter) in one.iter().enumerate() {
        let mut next = vec![at + 1];
        for (to, theirs) in other.iter().enumerate() {
            let swapped = row[to] + usize::from(letter != theirs);
            next.push(swapped.min(row[to + 1] + 1).min(next[to] + 1));
        }
        row = next;
    }
    row[other.len()]
}

fn base_name(path: &str) -> String {
    let name = path.trim_end_matches('/').rsplit('/').next();
    let name = name.unwrap_or(path);
    match name.to_lowercase().ends_with(".app") {
        true => name[..name.len() - 4].to_owned(),
        false => name.to_owned(),
    }
}

impl Session {
    fn state(&self, computer: &dyn Computer, stopped: bool) -> ComputerState {
        ComputerState {
            task_id: self.owner.task_id.clone(),
            thread_id: self.owner.thread_id.clone(),
            title: self.owner.title.clone(),
            phase: if stopped {
                Phase::Stopped
            } else if self.paused {
                Phase::Paused
            } else if self.pending.is_some() {
                Phase::Asking
            } else {
                Phase::Active
            },
            windows: self.shown_windows(),
            desktop: self.desktop,
            foreground: self.foreground,
            action: self.action.clone(),
            request: self.pending.as_ref().map(|pending| Ask {
                id: pending.id.clone(),
                reason: pending.reason.clone(),
                primary_display: computer.can_share_display(),
            }),
            preview: self.preview.clone(),
        }
    }

    fn shown_windows(&self) -> Vec<ComputerWindow> {
        (self.windows.iter())
            .map(|(id, one)| ComputerWindow {
                id: id.clone(),
                app: one.app.clone(),
                title: one.title.clone(),
            })
            .collect()
    }

    /// What the task may use now, as it reads it.
    fn summary(&self) -> Done {
        let apps: Vec<Value> = (self.apps.iter())
            .map(|(id, one)| {
                let mut app = json!({ "id": id, "app": one.name });
                if one.running == Some(true) {
                    app["running"] = json!(true);
                }
                app
            })
            .collect();
        // In the order the runtime's own reads: the map's isn't kept by every reader.
        said(format!(
            "{{\"paused\":{},\"windows\":{},\"apps\":{},\"desktop\":{},\"foreground\":{}}}",
            self.paused,
            json!(self.shown_windows()),
            json!(apps),
            if self.desktop { "\"desktop\"" } else { "null" },
            self.foreground
        ))
    }

    /// What is open now, each window and app keeping the id the task already has for it, and what closed since gone.
    fn take(&mut self, found: Inventory, display: bool) {
        let windows = std::mem::take(&mut self.windows);
        let apps = std::mem::take(&mut self.apps);
        for one in found.windows {
            let kept = (windows.iter())
                .find(|(_, kept)| kept.pid == one.pid && kept.handle == one.handle)
                .map(|(id, _)| id.clone());
            self.windows.insert(kept.unwrap_or_else(new_id), one);
        }
        for one in found.apps {
            let kept = (apps.iter())
                .find(|(_, kept)| kept.is(&one))
                .map(|(id, _)| id.clone());
            self.apps.insert(kept.unwrap_or_else(new_id), one);
        }
        self.desktop = display;
        self.foreground = true;
    }

    /// The app a lead names: by the id it was given, or by its name, bundle id or path, listed or not, as a person types
    /// it in Spotlight.
    fn app_named(&self, named: &str) -> Result<NativeApp, String> {
        if is_id(named) {
            if let Some(listed) = self.apps.get(named) {
                return Ok(listed.clone());
            }
            if self.windows.contains_key(named) {
                return Err(format!(
                    "{named} is a window’s id: observe it rather than launch it."
                ));
            }
            return Err(format!(
                "No app has the id {named} in this turn. Give the app’s name instead, such as {{\"op\":\"launch\",\"app\":\"Akiflow\"}}."
            ));
        }
        let wanted = plain(named);
        let named = named.trim();
        let listed = self.apps.values().find(|one| {
            plain(&one.name) == wanted
                || one.bundle_id.as_ref().map(|id| id.to_lowercase()).as_ref() == Some(&wanted)
                || one.path.as_deref() == Some(named)
        });
        Ok(match listed {
            Some(listed) => listed.clone(),
            None if named.starts_with('/') => NativeApp {
                name: base_name(named),
                path: Some(named.to_owned()),
                ..NativeApp::default()
            },
            None => NativeApp {
                name: named.to_owned(),
                ..NativeApp::default()
            },
        })
    }

    /// Apps whose names come close to one that didn't open, a typo or a part of it, to correct it by.
    fn near(&self, named: &str, app: &NativeApp) -> Vec<String> {
        let wanted = plain(named);
        let letters = |name: &str| name.chars().count();
        (self.apps.values())
            .filter(|one| {
                let name = plain(&one.name);
                name.contains(&wanted)
                    || letters(&name) > 2 && wanted.contains(&name)
                    || letters(&wanted) > 3 && edits(&name, &wanted) <= 2
            })
            .take(5)
            .filter(|one| plain(&one.name) != plain(&app.name))
            .map(|one| one.name.clone())
            .collect()
    }
}

impl State {
    fn of(&mut self, serial: u64) -> Option<&mut Session> {
        (self.sessions.values_mut()).find(|session| session.serial == serial)
    }

    fn others(&self, serial: u64) -> impl Iterator<Item = &Session> {
        (self.sessions.values()).filter(move |session| session.serial != serial)
    }

    /// The app of this process, where another task holds it.
    fn app_elsewhere(&self, serial: u64, pid: i64) -> Option<String> {
        self.others(serial)
            .find_map(|other| other.held.get(&pid).cloned())
    }

    fn display_elsewhere(&self, serial: u64) -> bool {
        self.others(serial).any(|other| other.display)
    }

    /// What another task holds that input to the whole display could reach, by name.
    fn any_elsewhere(&self, serial: u64) -> Option<String> {
        if self.display_elsewhere(serial) {
            return Some("the primary display".into());
        }
        self.others(serial)
            .find_map(|other| other.held.values().next().cloned())
    }
}

impl ComputerSessions for Sessions {
    fn states(&self) -> Vec<ComputerState> {
        Sessions::states(self)
    }
    fn allow(&self, task_id: &str, request_id: &str, allow: bool) -> bool {
        let request_id = request_id.to_owned();
        Sessions::allow(self, task_id, &Decision { request_id, allow })
    }
    fn control(&self, task_id: &str, control: Control) -> bool {
        match control {
            Control::Pause => self.pause(task_id),
            Control::Resume => self.resume(task_id),
            Control::Stop => self.stop(task_id, words().main.processes.computer.stopped),
        }
    }
}

/// A call under way: over as it is dropped, however it ended.
struct Busy<'a> {
    sessions: &'a Sessions,
    serial: u64,
    generation: u64,
    cancel: &'a Cancel,
    /// What the call says it is opening or using, taken back once it ends.
    doing: Option<String>,
}

impl Busy<'_> {
    /// The session, while it is still the one the call was made in: not stopped, paused or called off since.
    fn still<'s>(&self, state: &'s mut State) -> Option<&'s mut Session> {
        if self.cancel.is_off() {
            return None;
        }
        state
            .of(self.serial)
            .filter(|session| session.generation == self.generation)
    }

    fn does(&mut self, state: &mut State, action: String) {
        self.doing = Some(action.clone());
        self.says(state, action);
    }

    fn says(&self, state: &mut State, action: String) {
        if let Some(session) = state.of(self.serial) {
            session.action = action;
            self.sessions.tell(session);
        }
    }
}

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        *locked(&self.cancel.calling) = None;
        let mut state = self.sessions.state();
        if state.foreground == Some(self.serial) {
            state.foreground = None;
        }
        if let Some(session) = state.of(self.serial) {
            session.busy = false;
        }
        // A launch that failed leaves no "Opening…" behind.
        if let Some(doing) = self.doing.take()
            && let Some(session) = self.still(&mut state)
            && session.action == doing
        {
            session.action = words().main.processes.computer.waiting_for_task.into();
            self.sessions.tell(session);
        }
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

impl Sessions {
    pub fn new(computer: Arc<dyn Computer>) -> Sessions {
        Sessions {
            inner: Arc::new(Inner {
                computer,
                state: Mutex::default(),
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        locked(&self.inner.state)
    }

    fn tell(&self, session: &Session) {
        let computer = &*self.inner.computer;
        computer.changed(session.state(computer, false));
    }

    /// How every session stands now.
    pub fn states(&self) -> Vec<ComputerState> {
        (self.state().sessions.values())
            .map(|session| session.state(&*self.inner.computer, false))
            .collect()
    }

    fn stop_worker(&self, state: &mut State, worker: &Arc<dyn Worker>) {
        state.closing += 1;
        let weak: Weak<Inner> = Arc::downgrade(&self.inner);
        let worker = worker.clone();
        // Off this thread: it may say it has gone before it returns, while the sessions are held here.
        std::thread::spawn(move || {
            worker.stop(Box::new(move || {
                if let Some(inner) = weak.upgrade() {
                    locked(&inner.state).closing -= 1;
                }
            }));
        });
    }

    fn stop_in(&self, state: &mut State, task_id: &str, reason: &str) -> bool {
        let Some(mut session) = state.sessions.shift_remove(task_id) else {
            return false;
        };
        if state.foreground == Some(session.serial) {
            state.foreground = None;
        }
        if let Some(pending) = session.pending.take() {
            let _ = pending.settle.send(refused(reason));
        }
        self.stop_worker(state, &session.worker);
        session.preview = None;
        session.windows.clear();
        session.desktop = false;
        session.foreground = false;
        session.action = reason.to_owned();
        let computer = &*self.inner.computer;
        computer.changed(session.state(computer, true));
        true
    }

    /// Stops a task's session, whatever it is doing; whether it had one.
    pub fn stop(&self, task_id: &str, reason: &str) -> bool {
        self.stop_in(&mut self.state(), task_id, reason)
    }

    pub fn stop_all(&self, reason: &str) {
        let mut state = self.state();
        let tasks: Vec<String> = state.sessions.keys().cloned().collect();
        for task in tasks {
            self.stop_in(&mut state, &task, reason);
        }
    }

    /// A turn ended: the session it had goes.
    pub fn ended(&self, owner: &Owner) {
        let mut state = self.state();
        let theirs = (state.sessions.get(&owner.task_id))
            .is_some_and(|session| session.owner.same_turn(owner));
        if theirs {
            self.stop_in(
                &mut state,
                &owner.task_id,
                words().main.processes.computer.turn_ended,
            );
        }
    }

    /// The person takes over: what the task was doing stops now.
    pub fn pause(&self, task_id: &str) -> bool {
        let mut state = self.state();
        let Some(session) = state.sessions.get_mut(task_id) else {
            return false;
        };
        session.paused = true;
        session.generation += 1;
        if let Some(pending) = session.pending.take() {
            let _ = pending.settle.send(refused(
                "The person took over. Wait for them to resume computer use.",
            ));
        }
        session.preview = None;
        session.frame = None;
        session.action = words().main.processes.computer.you_have_control.into();
        session.until = Instant::now() + IDLE;
        let (serial, worker) = (session.serial, session.worker.clone());
        self.tell(session);
        if state.foreground == Some(serial) {
            state.foreground = None;
        }
        self.stop_worker(&mut state, &worker);
        true
    }

    /// Hands it back to the task, once what it was doing has stopped.
    pub fn resume(&self, task_id: &str) -> bool {
        let mut state = self.state();
        if state.closing > 0 {
            return false;
        }
        let Some(session) = (state.sessions.get_mut(task_id)).filter(|one| one.paused && !one.busy)
        else {
            return false;
        };
        session.paused = false;
        session.action = words().main.processes.computer.resumed.into();
        session.until = Instant::now() + IDLE;
        self.tell(session);
        true
    }

    /// The person's answer to a task that asked. Yes takes in the whole computer for the turn: every app and window,
    /// foreground input, and the display where it may be shared.
    pub fn allow(&self, task_id: &str, decision: &Decision) -> bool {
        let mut state = self.state();
        if state.foreground.is_some() || state.closing > 0 {
            return false;
        }
        let Some(session) = state.sessions.get_mut(task_id) else {
            return false;
        };
        let Some(pending) = (session.pending).take_if(|one| one.id == decision.request_id) else {
            return false;
        };
        if !decision.allow {
            let _ = (pending.settle).send(refused("The person declined computer access."));
            return self.stop_in(
                &mut state,
                task_id,
                words().main.processes.computer.declined,
            );
        }
        session.allowed = true;
        session.take(pending.found, self.inner.computer.can_share_display());
        let _ = pending.settle.send(session.summary());
        session.action = words().main.processes.computer.approved.into();
        self.tell(session);
        true
    }

    /// The task's runtime called a call off: its session goes with it.
    pub fn cancel(&self, cancel: &Cancel) {
        cancel.off.store(true, Ordering::SeqCst);
        let Some((task_id, serial)) = locked(&cancel.calling).clone() else {
            return;
        };
        let mut state = self.state();
        if state.sessions.get(&task_id).map(|one| one.serial) == Some(serial) {
            self.stop_in(
                &mut state,
                &task_id,
                words().main.processes.computer.agent_cancelled,
            );
        }
    }

    /// Stops what nobody answered or used in its time.
    pub fn tick(&self, now: Instant) {
        let mut state = self.state();
        let late: Vec<(String, bool)> = (state.sessions.iter())
            .filter_map(|(task, session)| {
                let unanswered = (session.pending.as_ref()).is_some_and(|one| one.until <= now);
                (unanswered || session.until <= now).then(|| (task.clone(), unanswered))
            })
            .collect();
        let said = &words().main.processes.computer;
        for (task, unanswered) in late {
            let why = if unanswered {
                said.not_approved_in_time
            } else {
                said.expired
            };
            self.stop_in(&mut state, &task, why);
        }
    }

    /// Looks each second, while there is a session, for one whose time is over.
    fn keep(&self, state: &mut State) {
        if std::mem::replace(&mut state.keeping, true) {
            return;
        }
        let weak = Arc::downgrade(&self.inner);
        let _ = std::thread::Builder::new()
            .name("computer-sessions".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_secs(1));
                    let Some(inner) = weak.upgrade() else { return };
                    let sessions = Sessions { inner };
                    // Asked with nothing held, as it may take the system a while.
                    if let Some(why) = sessions.inner.computer.over() {
                        sessions.stop_all(why);
                    }
                    sessions.tick(Instant::now());
                    let mut state = sessions.state();
                    if state.sessions.is_empty() {
                        state.keeping = false;
                        return;
                    }
                }
            });
    }

    /// Carries out what a task asks, on the thread that calls, until it is done, stopped or called off.
    pub fn call(&self, owner: &Owner, call: &Call, asked: &Value, cancel: &Cancel) -> Done {
        let computer = &*self.inner.computer;
        if !computer.available() {
            return refused("Computer use needs a supported graphical session on this computer.");
        }
        let mut state = self.state();
        let there = state.sessions.get(&owner.task_id);
        if there.is_some_and(|session| !session.owner.same_turn(owner)) {
            return refused(
                "A different task turn owns this computer session. Wait for its access to end.",
            );
        }
        if let Call::Status {} = call {
            return match there {
                None => said("Computer use is available. Request access for this turn."),
                Some(session) => session.summary(),
            };
        }
        let asks = matches!(call, Call::Request { .. });
        if asks
            && there.is_none()
            && let Some(missing) = missing(computer.grants())
        {
            return refused(missing);
        }
        if let Call::Release {} = call {
            self.stop_in(
                &mut state,
                &owner.task_id,
                words().main.processes.computer.stopped,
            );
            return said("Computer access released.");
        }
        if cancel.is_off() {
            return refused("The computer call was cancelled.");
        }
        if there.is_none() {
            if !asks {
                return refused(
                    "Request access first, with what you will do: {\"op\":\"request\",\"reason\":\"Read today’s tasks in Akiflow\"}.",
                );
            }
            if !computer.can_ask() {
                return refused("Open the task in Althar to approve computer use.");
            }
            if state.sessions.len() >= MOST_SESSIONS {
                return refused("There are too many computer sessions. Release one first.");
            }
            state.serials += 1;
            let session = Session {
                serial: state.serials,
                owner: owner.clone(),
                worker: computer.worker(),
                windows: IndexMap::new(),
                apps: IndexMap::new(),
                held: IndexMap::new(),
                display: false,
                pending: None,
                until: Instant::now() + IDLE,
                allowed: false,
                preview: None,
                frame: None,
                desktop: false,
                foreground: false,
                paused: false,
                busy: false,
                generation: 0,
                action: String::new(),
            };
            state.sessions.insert(owner.task_id.clone(), session);
            self.keep(&mut state);
        }
        let (closing, foreground) = (state.closing, state.foreground);
        let Some(session) = state.sessions.get_mut(&owner.task_id) else {
            return refused("Computer use was interrupted.");
        };
        if session.paused {
            return refused("The person has control. Wait for them to resume computer use.");
        }
        if closing > 0 {
            return refused(
                "A former computer session is still stopping. Wait before sending more input.",
            );
        }
        if session.busy {
            return refused("A computer call is already in progress for this task.");
        }
        if !asks && foreground.is_some_and(|serial| serial != session.serial) {
            return refused(
                "Another task has the foreground desktop. Ask it to release control or wait.",
            );
        }
        session.busy = true;
        session.until = Instant::now() + IDLE;
        let worker = session.worker.clone();
        let mut busy = Busy {
            sessions: self,
            serial: session.serial,
            generation: session.generation,
            cancel,
            doing: None,
        };
        *locked(&cancel.calling) = Some((owner.task_id.clone(), session.serial));
        // Called off between the first look and now: said here, as nothing else will.
        if cancel.is_off() {
            drop(state);
            drop(busy);
            self.cancel(cancel);
            return refused("The computer call was cancelled.");
        }
        match call {
            Call::Request { reason } => self.request(state, &mut busy, &worker, reason),
            Call::Launch { app } => self.launch(state, &mut busy, &worker, app),
            _ => self.use_target(state, &mut busy, &worker, call, asked),
        }
    }

    fn request(
        &self,
        mut state: MutexGuard<'_, State>,
        busy: &mut Busy<'_>,
        worker: &Arc<dyn Worker>,
        reason: &str,
    ) -> Done {
        let words = &words().main.processes.computer;
        busy.says(&mut state, words.finding.into());
        drop(state);
        let inventory = worker.run(json!({ "op": "inventory" }))?;
        let display = self.inner.computer.can_share_display();
        let mut state = self.state();
        let Some(session) = busy.still(&mut state) else {
            return refused("Computer use stopped before the request could be shown.");
        };
        let NativeResult::Inventory { value: found } = inventory else {
            return refused("The native helper did not return an app list.");
        };
        // Asked once a turn: allowed, it only finds what opened since.
        if session.allowed {
            session.take(found, display);
            session.action = words.waiting_for_task.into();
            self.tell(session);
            return session.summary();
        }
        let (settle, settled) = mpsc::channel();
        session.pending = Some(Pending {
            id: new_id(),
            reason: reason.to_owned(),
            found,
            until: Instant::now() + ASK_FOR,
            settle,
        });
        session.action = words.waiting_for_you.into();
        self.tell(session);
        drop(state);
        settled
            .recv()
            .unwrap_or_else(|_| refused("Computer use was interrupted."))
    }

    fn launch(
        &self,
        mut state: MutexGuard<'_, State>,
        busy: &mut Busy<'_>,
        worker: &Arc<dyn Worker>,
        named: &str,
    ) -> Done {
        let words = &words().main.processes.computer;
        let serial = busy.serial;
        let Some(session) = state.of(serial).filter(|session| session.allowed) else {
            // The person's yes takes in every app on this computer for the turn, open or not.
            return refused(
                "The person hasn’t allowed computer use yet. Wait for the answer to your request.",
            );
        };
        let app = session.app_named(named)?;
        let near = session.near(named, &app);
        if state.display_elsewhere(serial) {
            return using("the primary display");
        }
        busy.does(&mut state, words.opening(&app.name));
        drop(state);
        let launched = worker
            .run(json!({ "op": "launch", "app": app }))
            .map_err(|why| {
                if near.is_empty() {
                    why
                } else {
                    format!(
                        "{why} Installed apps with a name like it: {}.",
                        near.join(", ")
                    )
                }
            })?;
        let mut state = self.state();
        let (Some(_), NativeResult::Launched { windows }) = (busy.still(&mut state), launched)
        else {
            return refused(
                "Opening the app was interrupted. Observe \"desktop\" to see where it stands.",
            );
        };
        let mut opened = Vec::new();
        let mut elsewhere = None;
        for window in windows {
            if let Some(theirs) = state.app_elsewhere(serial, window.pid) {
                elsewhere.get_or_insert(theirs);
                continue;
            }
            let Some(session) = state.of(serial) else {
                break;
            };
            session.held.insert(window.pid, window.app.clone());
            let kept = (session.windows.iter())
                .find(|(_, kept)| kept.pid == window.pid && kept.handle == window.handle)
                .map(|(id, _)| id.clone());
            let id = kept.unwrap_or_else(new_id);
            opened.push(ComputerWindow {
                id: id.clone(),
                app: window.app.clone(),
                title: window.title.clone(),
            });
            session.windows.insert(id, window);
        }
        busy.says(&mut state, words.opened(&app.name));
        if !opened.is_empty() {
            return said(format!(
                "Opened {}. Its windows: {}. Observe one next.",
                app.name,
                json!(opened)
            ));
        }
        if let Some(theirs) = elsewhere {
            return using(&theirs);
        }
        said(format!(
            "Opened {}, but it shows no window yet. Request again in a moment to find it, or observe \"desktop\" to see the screen.",
            app.name
        ))
    }

    fn use_target(
        &self,
        mut state: MutexGuard<'_, State>,
        busy: &mut Busy<'_>,
        worker: &Arc<dyn Worker>,
        call: &Call,
        asked: &Value,
    ) -> Done {
        let words = &words().main.processes.computer;
        let computer = &*self.inner.computer;
        let serial = busy.serial;
        let (Some(named), Some(session)) = (call.target(), state.of(serial)) else {
            return refused("Computer use was interrupted.");
        };
        // None is the whole display.
        let target = if named == "desktop" {
            if !session.desktop {
                return refused(
                    "The whole display can’t be shared on this computer (more than one display). Use a window’s id as target.",
                );
            }
            if !computer.can_share_display() {
                return refused("The display layout no longer permits primary-display control.");
            }
            None
        } else if let Some(window) = session.windows.get(named) {
            Some(window.clone())
        } else if session.apps.contains_key(named) {
            return refused(format!(
                "{named} is an app’s id, not a window’s: launch it, and observe a window it returns."
            ));
        } else {
            return refused(format!(
                "No window has the id {named} in this turn. Window ids come from request, status and launch; request again to find windows opened since."
            ));
        };
        if let Some(window) = &target {
            if state.app_elsewhere(serial, window.pid).is_some() {
                return using(&window.app);
            }
            if state.display_elsewhere(serial) {
                return using("the primary display");
            }
            if let Some(session) = state.of(serial) {
                session.held.insert(window.pid, window.app.clone());
            }
        }
        let native = target
            .as_ref()
            .map_or(json!("desktop"), |window| json!(window));
        let gives_picture = match call {
            Call::Observe { screenshot, .. } => Some(*screenshot == Some(true)),
            Call::Evidence { .. } => Some(true),
            _ => None,
        };
        if let Some(gives) = gives_picture {
            drop(state);
            let observed =
                worker.run(json!({ "op": "observe", "target": native, "screenshot": true }))?;
            let seen = match &observed {
                NativeResult::Observed {
                    picture: Some(picture),
                    ..
                } => seen_of(named, picture),
                _ => None,
            };
            let mut state = self.state();
            let (
                Some(session),
                NativeResult::Observed {
                    answer,
                    picture,
                    frame,
                },
            ) = (busy.still(&mut state), observed)
            else {
                return refused("Computer use stopped before the observation could be returned.");
            };
            session.action = match &target {
                None => words.observed_display.into(),
                Some(window) => words.observed(&window.app),
            };
            if target.is_none() {
                session.frame = frame.map(|frame| Frame {
                    width: frame.width,
                    height: frame.height,
                });
            }
            session.preview = seen;
            self.tell(session);
            if matches!(call, Call::Evidence { .. }) && picture.is_none() {
                return refused("That window did not return a usable picture.");
            }
            return Ok(Said {
                picture: if gives || target.is_none() {
                    picture.or(answer.picture)
                } else {
                    answer.picture
                },
                text: answer.text,
            });
        }
        // Input to the whole display could reach any app: it waits while another task holds one, then holds them all.
        if target.is_none()
            && let Some(theirs) = state.any_elsewhere(serial)
        {
            return using(&theirs);
        }
        let in_front = target.is_none() || call.foreground();
        let Some(session) = state.of(serial) else {
            return refused("Computer use was interrupted.");
        };
        let (frame, may_front) = (session.frame, session.foreground);
        if target.is_none()
            && let Some(unsafe_there) = computer.display_problem(call, frame)
        {
            return refused(unsafe_there);
        }
        if in_front && !may_front {
            return refused("Foreground input needs the person’s approval. Request access first.");
        }
        if in_front {
            let taken = state.foreground.is_some_and(|other| other != serial);
            if taken || state.others(serial).any(|other| other.busy) {
                return refused(
                    "Another task is using computer input. Wait before taking the foreground.",
                );
            }
            state.foreground = Some(serial);
        }
        if target.is_none()
            && let Some(session) = state.of(serial)
        {
            session.display = true;
        }
        let doing = match &target {
            None => words.using_display(in_front),
            Some(window) => words.using(&window.app, in_front),
        };
        busy.does(&mut state, doing);
        drop(state);
        let acted = worker.run(
            json!({ "op": "act", "target": native, "action": asked, "foreground": in_front }),
        )?;
        let mut state = self.state();
        match (busy.still(&mut state), acted) {
            (Some(_), NativeResult::Acted { answer }) => Ok(answer),
            _ => refused("Computer use was interrupted. Observe the app before retrying."),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Condvar;
    use std::thread::JoinHandle;

    use super::super::fake::FakeWorker;
    use super::*;

    type Workers = Box<dyn Fn() -> Arc<dyn Worker> + Send + Sync>;

    struct Here {
        states: Mutex<Vec<ComputerState>>,
        shares: bool,
        grants: Mutex<Option<Grants>>,
        workers: Workers,
    }

    impl Computer for Here {
        fn worker(&self) -> Arc<dyn Worker> {
            (self.workers)()
        }
        fn changed(&self, state: ComputerState) {
            locked(&self.states).push(state);
        }
        fn can_ask(&self) -> bool {
            true
        }
        fn can_share_display(&self) -> bool {
            self.shares
        }
        fn available(&self) -> bool {
            true
        }
        fn grants(&self) -> Option<Grants> {
            *locked(&self.grants)
        }
    }

    struct Set {
        here: Arc<Here>,
        sessions: Sessions,
    }

    fn owner(task: char, turn: &str) -> Owner {
        Owner {
            task_id: format!("task_{}", task.to_string().repeat(32)),
            session_id: "lead".into(),
            thread_id: "thread".into(),
            turn_id: turn.into(),
            title: "Verify computer access".into(),
        }
    }

    fn set_with(shares: bool, workers: Workers) -> Set {
        let here = Arc::new(Here {
            states: Mutex::default(),
            shares,
            grants: Mutex::default(),
            workers,
        });
        Set {
            sessions: Sessions::new(here.clone()),
            here,
        }
    }

    fn set() -> Set {
        set_with(true, Box::new(|| Arc::new(FakeWorker::default())))
    }

    fn within(what: &str, mut holds: impl FnMut() -> bool) {
        let by = Instant::now() + Duration::from_secs(10);
        while !holds() {
            assert!(Instant::now() < by, "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    impl Set {
        fn call(&self, owner: &Owner, asked: Value) -> Done {
            let call = Call::of(&asked).unwrap_or_else(|| panic!("{asked}"));
            self.sessions.call(owner, &call, &asked, &Cancel::default())
        }

        fn last(&self, owner: &Owner) -> Option<ComputerState> {
            (locked(&self.here.states).iter())
                .rfind(|one| one.task_id == owner.task_id)
                .cloned()
        }

        fn ask(&self, owner: &Owner) -> (JoinHandle<Done>, Ask) {
            let (sessions, whose) = (self.sessions.clone(), owner.clone());
            let asking = std::thread::spawn(move || {
                let asked = json!({ "op": "request", "reason": "Use Writer and Reader" });
                let call = Call::of(&asked).unwrap();
                sessions.call(&whose, &call, &asked, &Cancel::default())
            });
            let mut ask = None;
            within("never asked", || {
                ask = self.last(owner).and_then(|one| one.request);
                ask.is_some()
            });
            (asking, ask.unwrap())
        }

        fn answer(&self, owner: &Owner, ask: &Ask, allow: bool) -> bool {
            let decision = Decision {
                request_id: ask.id.clone(),
                allow,
            };
            self.sessions.allow(&owner.task_id, &decision)
        }

        /// Asked and allowed: the id of the window of each app.
        fn allowed(&self, owner: &Owner) -> impl Fn(&str) -> String + use<> {
            let (asking, ask) = self.ask(owner);
            within("couldn't be allowed", || self.answer(owner, &ask, true));
            let granted: Value =
                serde_json::from_str(&asking.join().unwrap().unwrap().text).unwrap();
            move |app| {
                let windows = granted["windows"].as_array().unwrap();
                let one = windows.iter().find(|one| one["app"] == app).unwrap();
                one["id"].as_str().unwrap().to_owned()
            }
        }

        fn status(&self, owner: &Owner) -> Value {
            let text = self.call(owner, json!({ "op": "status" })).unwrap().text;
            serde_json::from_str(&text).unwrap()
        }
    }

    const SEEN: &str = "12345678-1234-1234-1234-123456789abc";

    fn observe(target: &str) -> Value {
        json!({ "op": "observe", "target": target })
    }
    fn launch(app: &str) -> Value {
        json!({ "op": "launch", "app": app })
    }
    fn click(target: &str) -> Value {
        json!({ "op": "click", "target": target, "observation": SEEN, "at": { "x": 40, "y": 40 } })
    }
    fn says(done: Done, part: &str) {
        match done {
            Err(why) => assert!(why.contains(part), "{why}"),
            Ok(said) => panic!("{} rather than {part}", said.text),
        }
    }

    #[test]
    fn one_yes_takes_in_every_window_foreground_input_and_the_display_for_that_turn_only() {
        let set = set();
        let mine = owner('a', "turn");
        let (asking, ask) = set.ask(&mine);
        assert!(ask.primary_display);
        let stale = Ask {
            id: "stale".into(),
            ..ask.clone()
        };
        assert!(!set.answer(&mine, &stale, true));
        assert!(set.answer(&mine, &ask, true));
        let granted = asking.join().unwrap().unwrap().text;
        assert!(
            granted.contains("\"desktop\":\"desktop\",\"foreground\":true"),
            "{granted}"
        );
        let granted: Value = serde_json::from_str(&granted).unwrap();
        let windows = granted["windows"].as_array().unwrap();
        let apps: Vec<_> = windows
            .iter()
            .map(|one| one["app"].as_str().unwrap())
            .collect();
        assert_eq!(apps, ["Writer", "Reader"]);
        for one in windows {
            assert!(
                set.call(&mine, observe(one["id"].as_str().unwrap()))
                    .is_ok()
            );
        }
        assert!(
            set.call(&mine, observe("desktop"))
                .unwrap()
                .picture
                .is_some()
        );
        let next = owner('a', "next");
        says(set.call(&next, observe("desktop")), "A different task turn");
    }

    #[test]
    fn the_display_stays_shut_where_it_cant_be_shared() {
        let set = set_with(false, Box::new(|| Arc::new(FakeWorker::default())));
        let mine = owner('a', "turn");
        let (asking, ask) = set.ask(&mine);
        assert!(!ask.primary_display);
        assert!(set.answer(&mine, &ask, true));
        let granted = asking.join().unwrap().unwrap().text;
        assert!(
            granted.contains("\"desktop\":null,\"foreground\":true"),
            "{granted}"
        );
        says(
            set.call(&mine, observe("desktop")),
            "can’t be shared on this computer",
        );
    }

    #[test]
    fn any_installed_app_opens_by_its_name_bundle_id_path_or_id() {
        let set = set();
        let mine = owner('a', "turn");
        says(set.call(&mine, launch("Planner")), "Request access first");
        let _ = set.allowed(&mine);
        let opened = set.call(&mine, launch("planner")).unwrap().text;
        assert!(
            opened.starts_with("Opened Planner. Its windows: "),
            "{opened}"
        );
        let status = set.status(&mine);
        let windows = status["windows"].as_array().unwrap();
        let today = windows.iter().find(|one| one["title"] == "Today").unwrap();
        let id = today["id"].as_str().unwrap();
        assert!(set.call(&mine, observe(id)).is_ok());
        // Named again any way, it is the same app, and its window keeps its id.
        let listed = status["apps"][0]["id"].as_str().unwrap();
        for app in [
            "com.example.planner",
            "/Applications/Planner.app",
            "Planner.app",
            listed,
        ] {
            let again = set.call(&mine, launch(app)).unwrap().text;
            assert!(again.contains(id), "{app}: {again}");
        }
    }

    #[test]
    fn what_was_wrong_is_said_so_the_task_can_correct_it() {
        let set = set();
        let mine = owner('a', "turn");
        let window = set.allowed(&mine);
        let status = set.status(&mine);
        let app = status["apps"][0]["id"].as_str().unwrap();
        for typo in ["Plan", "Planer"] {
            assert_eq!(
                set.call(&mine, launch(typo)),
                refused(format!(
                    "{typo} didn’t open (app_not_found). Installed apps with a name like it: Planner."
                ))
            );
            // The card doesn't keep saying it is opening an app that didn't open.
            assert_eq!(
                set.last(&mine).unwrap().action,
                "Waiting for the task’s next action."
            );
        }
        let writer = window("Writer");
        assert_eq!(
            set.call(&mine, launch(&writer)),
            refused(format!(
                "{writer} is a window’s id: observe it rather than launch it."
            ))
        );
        let unknown = "d4444444-4444-4444-8444-444444444444";
        says(
            set.call(&mine, launch(unknown)),
            &format!("No app has the id {unknown} in this turn. Give"),
        );
        says(
            set.call(&mine, observe(app)),
            "is an app’s id, not a window’s: launch it",
        );
        says(
            set.call(&mine, observe(unknown)),
            &format!("No window has the id {unknown} in this turn."),
        );
    }

    #[test]
    fn the_systems_grants_it_lacks_are_said_rather_than_asking_the_person() {
        let set = set();
        let mine = owner('a', "turn");
        let request = json!({ "op": "request", "reason": "Read Planner" });
        let grants = |screen, access| *locked(&set.here.grants) = Some(Grants { screen, access });
        grants(false, true);
        says(
            set.call(&mine, request.clone()),
            "Screen Recording is off for Althar in System Settings",
        );
        grants(false, false);
        says(
            set.call(&mine, request),
            "Screen Recording and Accessibility are off for Althar",
        );
        assert!(locked(&set.here.states).is_empty());
        grants(true, true);
        let _ = set.allowed(&mine);
    }

    #[test]
    fn no_ends_the_session() {
        let set = set();
        let mine = owner('a', "turn");
        let (asking, ask) = set.ask(&mine);
        assert!(set.answer(&mine, &ask, false));
        assert_eq!(
            asking.join().unwrap(),
            refused("The person declined computer access.")
        );
        let last = set.last(&mine).unwrap();
        assert_eq!(
            (last.phase, last.action.as_str()),
            (Phase::Stopped, "Computer access declined.")
        );
    }

    #[test]
    fn it_is_asked_once_a_turn_and_keeps_the_ids_it_gave() {
        let set = set();
        let mine = owner('a', "turn");
        let window = set.allowed(&mine);
        let asked = || {
            (locked(&set.here.states).iter())
                .filter(|one| one.request.is_some())
                .count()
        };
        let before = asked();
        let again = set.call(
            &mine,
            json!({ "op": "request", "reason": "Find Reader again" }),
        );
        assert!(again.unwrap().text.contains(&window("Reader")));
        assert_eq!(asked(), before);
    }

    #[test]
    fn an_app_is_one_tasks_until_its_turn_ends() {
        let set = set();
        let (mine, other) = (owner('a', "turn"), owner('b', "turn"));
        let window = set.allowed(&mine);
        assert!(set.call(&mine, observe(&window("Writer"))).is_ok());
        let theirs = set.allowed(&other);
        says(
            set.call(&other, observe(&theirs("Writer"))),
            "Another task is using Writer. Wait for its turn to end.",
        );
        assert!(set.call(&other, observe(&theirs("Reader"))).is_ok());
        set.sessions.ended(&owner('a', "another"));
        assert!(
            set.call(&mine, observe(&window("Writer"))).is_ok(),
            "another turn's end isn't its"
        );
        set.sessions.ended(&mine);
        within("Writer stayed taken", || {
            set.call(&other, observe(&theirs("Writer"))).is_ok()
        });
    }

    #[test]
    fn input_to_the_whole_display_takes_every_app() {
        let set = set();
        let (mine, other) = (owner('a', "turn"), owner('b', "turn"));
        let window = set.allowed(&mine);
        assert!(set.call(&mine, observe(&window("Writer"))).is_ok());
        let _ = set.allowed(&other);
        // It may look at the display, but not reach into Writer through it.
        assert!(set.call(&other, observe("desktop")).is_ok());
        says(
            set.call(&other, click("desktop")),
            "Another task is using Writer.",
        );
        set.sessions.ended(&mine);
        within("Writer stayed taken", || {
            set.call(&other, click("desktop")).is_ok()
        });
        let next = owner('a', "next");
        let again = set.allowed(&next);
        for asked in [
            observe(&again("Reader")),
            click(&again("Reader")),
            click("desktop"),
            launch("Planner"),
        ] {
            says(
                set.call(&next, asked),
                "Another task is using the primary display.",
            );
        }
        set.sessions.ended(&other);
        within("the display stayed taken", || {
            set.call(&next, observe(&again("Reader"))).is_ok()
        });
    }

    /// A driver whose input ends only when it is let go.
    #[derive(Default)]
    struct Slow {
        fake: FakeWorker,
        /// Whether it is acting, whether it may end, and how often it was stopped.
        at: (Mutex<(bool, bool, usize)>, Condvar),
    }

    impl Worker for Arc<Slow> {
        fn run(&self, call: Value) -> Result<NativeResult, String> {
            if call["op"] == "act" {
                let (at, woken) = &self.at;
                let mut held = locked(at);
                held.0 = true;
                while !held.1 {
                    held = woken.wait(held).unwrap();
                }
            }
            self.fake.run(call)
        }
        fn stop(&self, gone: Box<dyn FnOnce() + Send>) {
            locked(&self.at.0).2 += 1;
            gone();
        }
    }

    #[test]
    fn taking_over_stops_what_is_under_way_and_nothing_more_goes_in() {
        let slow = Arc::new(Slow::default());
        let given = slow.clone();
        let set = set_with(true, Box::new(move || Arc::new(given.clone())));
        let mine = owner('a', "turn");
        let writer = set.allowed(&mine)("Writer");
        let (sessions, whose, press) = (set.sessions.clone(), mine.clone(), click(&writer));
        let acting = std::thread::spawn(move || {
            let call = Call::of(&press).unwrap();
            sessions.call(&whose, &call, &press, &Cancel::default())
        });
        within("never acted", || locked(&slow.at.0).0);
        assert!(set.sessions.pause(&mine.task_id));
        within("never stopped", || locked(&slow.at.0).2 == 1);
        says(set.call(&mine, click(&writer)), "has control");
        assert!(
            !set.sessions.resume(&mine.task_id),
            "its input is still ending"
        );
        locked(&slow.at.0).1 = true;
        slow.at.1.notify_all();
        says(acting.join().unwrap(), "was interrupted");
        within("couldn't go on", || set.sessions.resume(&mine.task_id));
        assert!(set.sessions.stop(&mine.task_id, "Stopped."));
        within("still stopping", || {
            set.call(&mine, click(&writer))
                .is_err_and(|why| why.contains("Request access first"))
        });
    }

    #[test]
    fn a_call_called_off_and_an_ask_nobody_answers_end_the_session() {
        let set = set();
        let mine = owner('a', "turn");
        let cancel = Arc::new(Cancel::default());
        let (sessions, whose, calling) = (set.sessions.clone(), mine.clone(), cancel.clone());
        let asked = json!({ "op": "request", "reason": "Use Writer" });
        let asking = std::thread::spawn(move || {
            sessions.call(&whose, &Call::of(&asked).unwrap(), &asked, &calling)
        });
        within("never asked", || {
            set.last(&mine).is_some_and(|one| one.request.is_some())
        });
        set.sessions.cancel(&cancel);
        says(asking.join().unwrap(), "The agent cancelled computer use.");
        assert_eq!(set.last(&mine).unwrap().phase, Phase::Stopped);

        let (asking, _) = {
            let mut asked = None;
            within("still stopping", || {
                let now = set.sessions.state().closing == 0;
                if now {
                    asked = Some(set.ask(&owner('b', "turn")));
                }
                now
            });
            asked.unwrap()
        };
        set.sessions.tick(Instant::now());
        assert_eq!(set.sessions.states().len(), 1, "there is time yet");
        set.sessions.tick(Instant::now() + ASK_FOR);
        says(asking.join().unwrap(), "was not approved in time");
        assert!(set.sessions.states().is_empty());
    }
}
