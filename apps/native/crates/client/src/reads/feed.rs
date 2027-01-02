//! What the window reads beside its store, kept current with the workspace (the renderer's `data/feed.ts`). The store
//! keeps what a board, Home and a thread show and catches it up itself; the feed hears the same changes as the store
//! does, as it hears them, and ends the other reads a change touches, by the contract's one rule of what a change
//! touches ([`touches`](super::touches::touches)), so the cache never shows what the runtime has moved past:
//!
//! - a whole read (the projects, what the loop did on Home, a project's repositories, rules, notes, automations,
//!   canvases) is read again while it shows, gathered a moment so a burst of changes reads once; off screen it is only
//!   marked, and read again as the person next goes to it. What changes rarely and shows in other windows too (the
//!   connections, the skills) is read again on screen or not;
//! - plan usage, which the runtime sends whole whenever it changes, is put in the cache as it comes;
//! - a thread's head (a task's, or a project's coordinator) is only marked out of date. The screen showing it reads its
//!   head again as it hears the same change; its items are the store's. One whose project was renamed under it, or
//!   whose rules changed, is read at once where it shows;
//! - a log the workspace can't go on with from where the window stood in it is read again on its own, the others going
//!   on: what its changes move, a project's screens and its threads' heads whole, as if each had changed.
//!
//! A read the feed starts for what shows goes at once; one that also reads what doesn't show goes behind everything
//! else (`Lane::Background`), where nobody waits on it, so the runtime answers a press first.
//!
//! A read that was under way when a change touched it may not hold it, so it is read once more as it ends, while it
//! shows; marked, where it doesn't. It is let finish, never cut short: changes that keep coming would never let a slow
//! read land. Screens hear every change through [`Feed::listen`], from the moment they listen.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use althar_contract::{
    AutomationSnapshot, CanvasDetail, CoordinatorSnapshot, Lane, PlanUsage, ThreadSnapshot,
};
use althar_store::sync::{Runtime, Task, Tasks};
use althar_store::wire::HeardEvent;

use super::cache::{Again, ReadEvent, ReadKey, Reads};
use super::touches::{Place, PlaceKind, Touching, touches, touches_any};

/// How long changes are gathered before what they touched is read again, in milliseconds.
pub const GATHER: u64 = 60;

/// How many threads and projects the feed remembers the last word of before it starts again: more than a window holds.
pub const SAID_KEPT: usize = 10_000;

/// A task renamed by a change, and by whom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Renamed {
    pub to: String,
    pub by_agent: bool,
}

/// What the workspace says, as the feed hears it.
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    /// A change on a log, and the rename it made where it made one.
    Changed {
        touching: Touching,
        renamed: Option<Renamed>,
    },
    /// What a project's runs started or ended.
    Launches { project_id: String },
    /// A log the workspace can't go on with from where the window stood in it.
    SnapshotRequired { log: String },
    /// Every account's plan usage, whole.
    PlanUsage(PlanUsage),
    /// The Althar account changed.
    CloudAccount,
    /// Anything else (what streams, presence), with the thread it is of where it is of one.
    Other { thread_id: Option<String> },
}

impl Heard {
    /// A change of an aggregate, as a test or a client says it.
    pub fn changed(touching: Touching) -> Heard {
        Heard::Changed {
            touching,
            renamed: None,
        }
    }

    /// What the store's feed says, as the feed hears it; none for what passes the store by.
    pub fn of(event: &HeardEvent) -> Option<Heard> {
        match event {
            HeardEvent::Changed(changed) => Some(Heard::Changed {
                touching: Touching {
                    aggregate_type: changed.aggregate_type.clone(),
                    aggregate_id: changed.aggregate_id.clone(),
                    project_id: changed.project_id.clone(),
                    thread_id: changed.thread_id.clone(),
                },
                renamed: changed.renamed_to.clone().map(|to| Renamed {
                    to,
                    by_agent: changed.renamed_by_agent == Some(true),
                }),
            }),
            HeardEvent::SnapshotRequired(restart) => Some(Heard::SnapshotRequired {
                log: restart.log.clone(),
            }),
            HeardEvent::Other => None,
        }
    }

    fn thread_id(&self) -> Option<&str> {
        match self {
            Heard::Changed { touching, .. } => touching.thread_id.as_deref(),
            Heard::Other { thread_id } => thread_id.as_deref(),
            _ => None,
        }
    }
}

/// The reads the feed reads again, by the renderer's key names (`data/reads.ts`).
mod names {
    pub const PROJECTS: &str = "projects";
    pub const HOME: &str = "home";
    pub const CONNECTIONS: &str = "connections";
    pub const SKILLS: &str = "skills";
    pub const FOLDERS: &str = "folders";
    pub const STATUS: &str = "status";
    pub const AGENT_CATALOG: &str = "agentCatalog";
    pub const SETTINGS: &str = "settings";
    pub const PLAN_USAGE: &str = "planUsage";
    pub const CLOUD_ACCOUNT: &str = "cloudAccount";
    pub const CLOUD_SIGN_IN_WAYS: &str = "cloudSignInWays";
    pub const CLOUD_PLACES: &str = "cloudPlaces";
}

fn plain(name: &'static str) -> ReadKey {
    ReadKey::new(name)
}

fn of(name: &'static str, part: &str) -> ReadKey {
    ReadKey::new(name).and(part)
}

/// The workspace's log's own id: `home_` and 32 hex digits.
fn is_workspace_id(log: &str) -> bool {
    log.strip_prefix("home_").is_some_and(|rest| {
        rest.len() == 32
            && rest
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

/// The reads of no project a change on the workspace's own log moves, and those of every project a connection does.
const WORKSPACE_LOG: [&str; 10] = [
    "home",
    "projects",
    "connections",
    "settings",
    "skills",
    "status",
    "agentCatalog",
    "folders",
    "repositories",
    "projectTracker",
];

/// The reads of a project or (null) of none: on the workspace's log, those of none.
const EITHER: [&str; 4] = ["settingChanges", "instructions", "agentTools", "search"];

/// A whole read a change ends, and whether it is read again off screen too.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Due {
    key: ReadKey,
    off_screen: bool,
}

type Listener = Rc<dyn Fn(&Heard)>;

#[derive(Default)]
struct State {
    /// Changes heard so far; for each read, how many had been heard when a change last touched it, and when it last began.
    heard_so_far: u64,
    touched: HashMap<ReadKey, u64>,
    begun: HashMap<ReadKey, u64>,
    /// The reads to read again when the gathered changes are, in the order they were touched.
    due: Vec<Due>,
    /// Which reads a change touched are read again off screen too: a read under way is read once more there as well.
    off_screen: HashMap<ReadKey, bool>,
    timer: Option<Task>,
    /// What a screen that stopped listening may have missed: how many things the feed had said by the last it said of
    /// each thread, anything on it, and of each project, what each of its threads holds of it. Forgotten whole, past a
    /// size no window reaches, as the watch breaks and as the workspace refuses it whole.
    said: u64,
    forgotten: u64,
    last_said: HashMap<String, u64>,
    watched: bool,
    listeners: Vec<(u64, Listener)>,
    rewatching: Vec<(u64, Rc<dyn Fn()>)>,
    next: u64,
}

struct Inner {
    reads: Reads,
    tasks: Tasks,
    runtime: Runtime,
    state: RefCell<State>,
    /// What the feed hears of the cache.
    hearing: RefCell<Option<u64>>,
}

/// The feed of one workspace. Clones are the same.
#[derive(Clone)]
pub struct Feed {
    inner: Rc<Inner>,
}

impl Feed {
    /// Follows what happens to `reads` and keeps them current as changes are heard (`heard`), until `stop`.
    pub fn new(reads: &Reads, runtime: &Runtime) -> Feed {
        let inner = Rc::new(Inner {
            reads: reads.clone(),
            tasks: Tasks::new(runtime.spawn.clone()),
            runtime: runtime.clone(),
            state: RefCell::new(State::default()),
            hearing: RefCell::new(None),
        });
        let me = Rc::downgrade(&inner);
        let id = reads.listen(move |event| {
            if let Some(inner) = me.upgrade() {
                Feed { inner }.cache_said(event);
            }
        });
        *inner.hearing.borrow_mut() = Some(id);
        Feed { inner }
    }

    /// Calls `listener` with every change from now on, until the id given is let go (`unlisten`).
    pub fn listen(&self, listener: impl Fn(&Heard) + 'static) -> u64 {
        let mut state = self.inner.state.borrow_mut();
        state.next += 1;
        let id = state.next;
        state.listeners.push((id, Rc::new(listener)));
        id
    }

    pub fn unlisten(&self, id: u64) {
        self.inner
            .state
            .borrow_mut()
            .listeners
            .retain(|(one, _)| *one != id);
    }

    /// Calls `listener` each time the watch of what happens now starts listening again, as it does after it broke, and
    /// as the workspace refuses the logs' watch whole: what streams only to those listening, such as a command's
    /// output, may have been missed.
    pub fn rewatched(&self, listener: impl Fn() + 'static) -> u64 {
        let mut state = self.inner.state.borrow_mut();
        state.next += 1;
        let id = state.next;
        state.rewatching.push((id, Rc::new(listener)));
        id
    }

    pub fn unrewatched(&self, id: u64) {
        self.inner
            .state
            .borrow_mut()
            .rewatching
            .retain(|(one, _)| *one != id);
    }

    /// How many reads it remembers changes and beginnings for: only those the cache still holds.
    pub fn remembered(&self) -> usize {
        let state = self.inner.state.borrow();
        let mut keys: Vec<&ReadKey> = state.touched.keys().chain(state.begun.keys()).collect();
        keys.sort();
        keys.dedup();
        keys.len()
    }

    /// Where the feed stands: what `missed` is asked from, by a screen that stops listening now.
    pub fn now(&self) -> u64 {
        self.inner.state.borrow().said
    }

    /// Whether anything was said since `since` (from `now`) of a thread, or of its project as each of its threads
    /// holds it: what a screen that stopped listening then may have missed. Anything, where the watch broke or the
    /// workspace refused it whole meanwhile, or of a project whose log was read again, as what came between is unknown.
    pub fn missed(&self, since: u64, thread_id: &str, project_id: &str) -> bool {
        let state = self.inner.state.borrow();
        let said = |key: String| state.last_said.get(&key).copied().unwrap_or(0) > since;
        since < state.forgotten
            || said(format!("thread:{thread_id}"))
            || said(format!("project:{project_id}"))
    }

    /// Stops following the cache and the changes; what it holds is let go.
    pub fn stop(&self) {
        if let Some(id) = self.inner.hearing.borrow_mut().take() {
            self.inner.reads.unlisten(id);
        }
        let timer = {
            let mut state = self.inner.state.borrow_mut();
            state.listeners.clear();
            state.rewatching.clear();
            state.timer.take()
        };
        if let Some(timer) = timer {
            timer.abort();
        }
    }

    /// The watch of what happens now started listening, as it does again after it broke: what only it says changed may
    /// have been missed. Not the first time.
    pub fn watch_started(&self) {
        let again = std::mem::replace(&mut self.inner.state.borrow_mut().watched, true);
        if again {
            self.forget();
            let reads = &self.inner.reads;
            for name in [names::PLAN_USAGE, names::FOLDERS, names::CLOUD_ACCOUNT] {
                reads.invalidate(&plain(name), Again::Shown, Lane::Immediate);
            }
        }
        self.tell_rewatched();
    }

    /// The workspace refused the watch whole, and the store goes on from a fresh read: every old read goes, and every
    /// screen is told it may have missed something.
    pub fn refused(&self) {
        {
            let mut state = self.inner.state.borrow_mut();
            state.touched.clear();
            state.begun.clear();
            state.due.clear();
            if let Some(timer) = state.timer.take() {
                timer.abort();
            }
        }
        self.inner.reads.reset();
        self.forget();
        self.tell_rewatched();
    }

    /// Hears what the workspace says: the cache is kept current by it, and whoever listens is told.
    pub fn heard(&self, event: &Heard) {
        self.saying(event);
        let reads = &self.inner.reads;
        let places = match event {
            Heard::Changed { touching, .. } => touches(touching),
            _ => Vec::new(),
        };
        if matches!(event, Heard::Changed { .. } | Heard::Launches { .. }) {
            self.inner.state.borrow_mut().heard_so_far += 1;
            // A run starting or ending changes whether a finished task's folder can be cleaned up.
            let due = match event {
                Heard::Changed { .. } => self.whole_reads(&places),
                _ => vec![Due {
                    key: plain(names::FOLDERS),
                    off_screen: false,
                }],
            };
            self.gather(due);
        }
        if let Heard::SnapshotRequired { log } = event {
            self.inner.state.borrow_mut().heard_so_far += 1;
            for key in self.restart_reads(log) {
                {
                    let mut state = self.inner.state.borrow_mut();
                    let at = state.heard_so_far;
                    state.touched.insert(key.clone(), at);
                }
                reads.invalidate(&key, Again::Shown, Lane::Immediate);
            }
        }
        if matches!(event, Heard::Changed { .. }) {
            // A thread on screen reads its own head as it hears its changes, its items being the store's; one whose
            // project's name or rules moved, which it says, is read again at once where it shows.
            for (key, now) in self.thread_reads(&places) {
                if !reads.has(&key) {
                    continue;
                }
                {
                    let mut state = self.inner.state.borrow_mut();
                    let at = state.heard_so_far;
                    state.touched.insert(key.clone(), at);
                }
                reads.invalidate(
                    &key,
                    if now { Again::Shown } else { Again::None },
                    Lane::Immediate,
                );
            }
        }
        match event {
            // Plan usage comes whole each time, so it is the cache's as it is, not read again.
            Heard::PlanUsage(usage) => {
                let usage = usage.clone();
                reads.set::<PlanUsage>(&plain(names::PLAN_USAGE), move |_| Some(usage));
            }
            // The Althar account changed: the person's own window reads it again; nothing of it comes on the feed.
            Heard::CloudAccount => {
                for name in [
                    names::CLOUD_ACCOUNT,
                    names::CLOUD_SIGN_IN_WAYS,
                    names::CLOUD_PLACES,
                ] {
                    reads.invalidate(&plain(name), Again::Shown, Lane::Immediate);
                }
            }
            _ => {}
        }
        let listeners: Vec<Listener> = self
            .inner
            .state
            .borrow()
            .listeners
            .iter()
            .map(|(_, listener)| listener.clone())
            .collect();
        for listener in listeners {
            listener(event);
        }
    }

    // What a change ends, gathered.

    /// Notes what a change touched and reads it when the gathered changes are: off screen if any change gathered with
    /// it says so.
    fn gather(&self, due: Vec<Due>) {
        let reads = &self.inner.reads;
        let start = {
            let mut state = self.inner.state.borrow_mut();
            for read in due {
                // Only a read the cache holds can be under way, and needs its change remembered.
                if reads.has(&read.key) {
                    let at = state.heard_so_far;
                    state.touched.insert(read.key.clone(), at);
                    let entry = state.off_screen.entry(read.key.clone()).or_insert(false);
                    *entry = *entry || read.off_screen;
                }
                match state.due.iter_mut().find(|one| one.key == read.key) {
                    Some(one) => one.off_screen = one.off_screen || read.off_screen,
                    None => state.due.push(read),
                }
            }
            !state.due.is_empty() && state.timer.is_none()
        };
        if start {
            let me = Rc::downgrade(&self.inner);
            let clock = self.inner.runtime.clock.clone();
            let task = self.inner.tasks.spawn(async move {
                clock.sleep(GATHER).await;
                if let Some(inner) = me.upgrade() {
                    Feed { inner }.read_due();
                }
            });
            self.inner.state.borrow_mut().timer = Some(task);
        }
    }

    fn read_due(&self) {
        let due = {
            let mut state = self.inner.state.borrow_mut();
            state.timer = None;
            std::mem::take(&mut state.due)
        };
        // A read under way is let finish, not cut short and begun again. What shows is read at once; only what also
        // reads off screen goes behind, as nobody waits on that.
        for Due { key, off_screen } in due {
            self.read_again(&key, off_screen);
        }
    }

    fn read_again(&self, key: &ReadKey, off_screen: bool) {
        let (again, lane) = if off_screen {
            (Again::All, Lane::Background)
        } else {
            (Again::Shown, Lane::Immediate)
        };
        self.inner.reads.invalidate(key, again, lane);
    }

    /// A read under way when a change touched it is read once more; one begun after the change holds it. A read the
    /// cache let go is forgotten.
    fn cache_said(&self, event: &ReadEvent) {
        match event {
            ReadEvent::Removed(key) => {
                let mut state = self.inner.state.borrow_mut();
                state.touched.remove(key);
                state.begun.remove(key);
                state.off_screen.remove(key);
            }
            ReadEvent::Began(key) => {
                let mut state = self.inner.state.borrow_mut();
                let at = state.heard_so_far;
                state.begun.insert(key.clone(), at);
            }
            ReadEvent::Landed(key) => {
                let off_screen = {
                    let mut state = self.inner.state.borrow_mut();
                    let (Some(last), Some(began)) = (
                        state.touched.get(key).copied(),
                        state.begun.get(key).copied(),
                    ) else {
                        return;
                    };
                    if last <= began {
                        return;
                    }
                    let at = state.heard_so_far;
                    state.begun.insert(key.clone(), at);
                    // Read now, so not again when the gathered changes are read.
                    state.due.retain(|one| &one.key != key);
                    !is_thread(key) && state.off_screen.get(key).copied() == Some(true)
                };
                self.read_again(key, off_screen);
            }
        }
    }

    fn forget(&self) {
        let mut state = self.inner.state.borrow_mut();
        state.said += 1;
        state.forgotten = state.said;
        state.last_said.clear();
    }

    fn saying(&self, event: &Heard) {
        if self.inner.state.borrow().last_said.len() >= SAID_KEPT {
            self.forget();
        }
        let mut state = self.inner.state.borrow_mut();
        state.said += 1;
        let said = state.said;
        if let Some(thread) = event.thread_id() {
            state.last_said.insert(format!("thread:{thread}"), said);
        }
        let project = match event {
            Heard::Launches { project_id } => Some(project_id),
            Heard::Changed { touching, .. } => touching
                .project_id
                .as_ref()
                .filter(|_| touches_any(touching, PlaceKind::Threads)),
            // A project's log read again: anything of it may have been missed.
            Heard::SnapshotRequired { log } => Some(log),
            _ => None,
        };
        if let Some(project) = project {
            state.last_said.insert(format!("project:{project}"), said);
        }
    }

    fn tell_rewatched(&self) {
        let listeners: Vec<Rc<dyn Fn()>> = self
            .inner
            .state
            .borrow()
            .rewatching
            .iter()
            .map(|(_, listener)| listener.clone())
            .collect();
        for listener in listeners {
            listener();
        }
    }

    // Which reads a change touches.

    /// Every read the cache holds by a name, of a project where one is said: each shown, read again while it shows.
    fn named(&self, name: &str, project: Option<&str>) -> Vec<Due> {
        self.inner
            .reads
            .keys(name, project.map(Some))
            .into_iter()
            .map(|key| Due {
                key,
                off_screen: false,
            })
            .collect()
    }

    fn place_reads(&self, place: &Place) -> Vec<Due> {
        let shown = |key: ReadKey| {
            vec![Due {
                key,
                off_screen: false,
            }]
        };
        let rare = |key: ReadKey| {
            vec![Due {
                key,
                off_screen: true,
            }]
        };
        // Of every project (none) or one.
        let by_project =
            |name: &'static str, key: &'static str, project: &Option<String>| match project {
                None => self.named(name, None),
                Some(project) => shown(of(key, project)),
            };
        match place {
            Place::Projects => shown(plain(names::PROJECTS)),
            // What the loop did, and when the person last looked: its cards and calls are the store's.
            Place::Home => shown(plain(names::HOME)),
            // The connections and the skills, as a window changes them: so every other window shows them too.
            Place::Connections => rare(plain(names::CONNECTIONS)),
            Place::Skills => rare(plain(names::SKILLS)),
            Place::AgentTools => self.named("agentTools", None),
            Place::Repositories(project) => by_project("repositories", "repositories", project),
            Place::Tracker(project) => by_project("projectTracker", "projectTracker", project),
            Place::Rules(project) => by_project("rules", "rules", project),
            Place::Notes(project) => shown(of("notes", project)),
            Place::Automations(project) => shown(of("automations", project)),
            // An automation's page; for a run, every one of its project's, as a run names its occurrence.
            Place::Automation {
                automation_id: Some(id),
                ..
            } => shown(of("automation", id)),
            Place::Automation {
                project_id,
                automation_id: None,
            } => self
                .inner
                .reads
                .keys("automation", None)
                .into_iter()
                .filter(|key| {
                    self.inner
                        .reads
                        .get::<AutomationSnapshot>(key)
                        .is_some_and(|data| &data.automation.project_id == project_id)
                })
                .map(|key| Due {
                    key,
                    off_screen: false,
                })
                .collect(),
            Place::Canvases(project) => shown(of("canvases", project)),
            Place::Canvas(id) => shown(of("canvas", id)),
            // What a project's chats are drawing, and the place a first save makes for its artifacts.
            Place::Artifacts(project) => {
                let mut due = shown(of("artifactsDrawing", project));
                due.extend(shown(of("artifactsPlace", project)));
                due
            }
            Place::Settings => shown(plain(names::SETTINGS)),
            Place::SettingChanges => self.named("settingChanges", None),
            Place::Instructions => self.named("instructions", None),
            Place::Agents => vec![
                Due {
                    key: plain(names::AGENT_CATALOG),
                    off_screen: false,
                },
                Due {
                    key: plain(names::STATUS),
                    off_screen: true,
                },
            ],
            // Finished tasks' folders, which go and come back with their worktrees and with tasks settling.
            Place::Folders => shown(plain(names::FOLDERS)),
            // Its merged work by day, only while its settings show it.
            Place::Pulse(project) => shown(of("pulse", project)),
            // A board's cards are the store's; a thread's head is the screen's to read again (`thread_reads`); the
            // pickers, the presets and the devices are read where they show.
            Place::Board(_)
            | Place::Coordinator(_)
            | Place::Thread(_)
            | Place::Threads(_)
            | Place::Models
            | Place::Presets
            | Place::Devices => Vec::new(),
        }
    }

    fn whole_reads(&self, places: &[Place]) -> Vec<Due> {
        places
            .iter()
            .flat_map(|place| self.place_reads(place))
            .collect()
    }

    /// The threads' heads in the cache a change moves, and whether each is read again where it shows: its own and a
    /// coordinator's it moves, only marked, as the screen showing it reads its head itself; every one of a project
    /// whose name or rules moved, which each says, at once.
    fn thread_reads(&self, places: &[Place]) -> Vec<(ReadKey, bool)> {
        let reads = &self.inner.reads;
        let coordinators = |project: Option<&str>| -> Vec<(ReadKey, bool)> {
            reads
                .keys("coordinator", project.map(Some))
                .into_iter()
                .map(|key| (key, false))
                .collect()
        };
        places
            .iter()
            .flat_map(|place| match place {
                Place::Thread(thread) => {
                    let mut found = vec![(of("thread", thread), false)];
                    found.extend(
                        reads
                            .keys("coordinator", None)
                            .into_iter()
                            .filter(|key| {
                                reads
                                    .get::<CoordinatorSnapshot>(key)
                                    .is_some_and(|data| &data.thread_id == thread)
                            })
                            .map(|key| (key, false)),
                    );
                    found
                }
                // A coordinator by its project, or (none) every one.
                Place::Coordinator(project) => coordinators(project.as_deref()),
                Place::Threads(project) => {
                    let mut found: Vec<(ReadKey, bool)> = reads
                        .keys("thread", None)
                        .into_iter()
                        .filter(|key| {
                            reads
                                .get::<ThreadSnapshot>(key)
                                .is_some_and(|data| &data.project.id == project)
                        })
                        .map(|key| (key, true))
                        .collect();
                    found.extend(coordinators(Some(project)));
                    found
                }
                _ => Vec::new(),
            })
            .collect()
    }

    /// The reads a log the window is to read again may have moved, and none of the other logs'. A project's: its own,
    /// by their keys and by what they hold (its threads, automations and canvases), with the home and the projects,
    /// which show its cards. The workspace's own: what changes of no project move, the home, the projects, the
    /// connections and where each project's code and tracker are, the settings, the skills and the agents.
    fn restart_reads(&self, log: &str) -> Vec<ReadKey> {
        let reads = &self.inner.reads;
        let workspace_log = is_workspace_id(log);
        reads
            .all()
            .into_iter()
            .filter(|key| {
                let first = key.of.first();
                if workspace_log {
                    return WORKSPACE_LOG.contains(&key.name)
                        || (EITHER.contains(&key.name) && first == Some(&None));
                }
                if key.name == "home"
                    || key.name == "projects"
                    || first == Some(&Some(log.to_owned()))
                {
                    return true;
                }
                match key.name {
                    "thread" => reads
                        .get::<ThreadSnapshot>(key)
                        .is_some_and(|data| data.project.id == log),
                    "automation" => reads
                        .get::<AutomationSnapshot>(key)
                        .is_some_and(|data| data.automation.project_id == log),
                    "canvas" => reads
                        .get::<CanvasDetail>(key)
                        .is_some_and(|data| data.summary.project_id == log),
                    _ => false,
                }
            })
            .collect()
    }
}

fn is_thread(key: &ReadKey) -> bool {
    key.name == "thread" || key.name == "coordinator"
}

/// Where a workspace's feed is once it is made: the client's calls, made before the workspace, tell it what they hear.
#[derive(Clone, Default)]
pub struct FeedLink {
    feed: Rc<RefCell<Option<Feed>>>,
}

impl FeedLink {
    pub fn new() -> FeedLink {
        FeedLink::default()
    }

    /// The feed to tell from now on.
    pub fn set(&self, feed: Feed) {
        *self.feed.borrow_mut() = Some(feed);
    }

    /// What the store's watch heard, told to the feed where there is one.
    pub fn heard(&self, events: &[HeardEvent]) {
        let feed = self.feed.borrow().clone();
        if let Some(feed) = feed {
            for event in events {
                if let Some(heard) = Heard::of(event) {
                    feed.heard(&heard);
                }
            }
        }
    }

    /// The workspace refused the watch whole.
    pub fn refused(&self) {
        let feed = self.feed.borrow().clone();
        if let Some(feed) = feed {
            feed.refused();
        }
    }
}
