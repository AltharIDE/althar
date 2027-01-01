//! What a project's status line holds (the renderer's `features/foot/store.ts`; decisions: folders-and-runs, Terminals):
//! the project's runs, its tasks' too, and its terminals, as the runtime says them, with what the person did in this
//! window shown at once before the runtime answers. A terminal opened is there and takes keys in the frame it is asked
//! for, its shell started behind it at the size it was drawn; one closed, or a run dismissed, is gone, and back with a
//! line where the runtime said no. Whether the drawer is up, what it shows and how tall it is are the window's too.
//!
//! What changes from the renderer:
//!
//! - The store is a [`FootStore`] on a [`Scope`], and its calls go through the workspace's [`Calls`]. Each change shows
//!   first and the call is made behind it (a spawned future, polled only after what shows has been set).
//! - The runtime's lists and the changes it says (`feed.listen`) reach it as [`FootStore::heard`], given each
//!   `HeardEvent` by whoever wires the workspace's watch; the feed's `Heard` carries no list, so it isn't the feed's.
//! - A terminal's session (`TerminalSession`, the widget xterm draws) is the view's. The store keeps what the session
//!   needs of it: a number for each session made ([`FootStore::session_of`], new each time the terminal is attached
//!   afresh), what the shell printed until something draws it ([`FootStore::printed`], [`FootStore::draw_on`]), the keys typed to it ([`FootStore::typed`]), the size it
//!   was drawn at ([`FootStore::drawn`], [`FootStore::resized`]).
//! - A terminal's output is attached through an [`Attach`], so a test says what a shell prints; [`attach_through`] is the
//!   app's, over the connection's `AttachTerminal` stream (no test of its own: the fake calls open no connection).
//! - The drawer's kept height is the window's `localStorage` key as the renderer wrote it, on [`Saved`].
//!
//! Also here, as pure parts of the line: [`terminal_names`], and what Ctrl+` does, [`TerminalKey`].

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::future::poll_fn;
use std::ops::Deref;
use std::rc::{Rc, Weak};
use std::task::{Poll, Waker};

use althar_client::{Calls, Failed, command_id};
use althar_contract::{
    AttachTerminalPayload, ClearLaunchPayload, CloseTerminalPayload, HeardEvent, Launch,
    ListLaunchesPayload, ListTerminalsPayload, OpenTerminalPayload, ResizeTerminalPayload,
    ShownTerminal, ShownTerminalExited, StopLaunchPayload, TerminalChunk, WriteTerminalPayload,
    calls,
};
use futures_lite::future::{BoxedLocal, FutureExt, or};
use indexmap::IndexMap;

use crate::model::{Scope, State};
use crate::state::Saved;

/// How tall the drawer is first, and the key its height is kept under in this window.
pub const HEIGHT: f64 = 340.0;
const HEIGHT_KEY: &str = "althar:foot-height";
/// The least a kept height may be for the drawer to start at it.
const LEAST_HEIGHT: f64 = 160.0;
/// How long a terminal the runtime answered for stands, though a list it said before it opened leaves it out (ms).
const ANSWERED_FOR: u64 = 3_000;
/// How long a terminal opened here waits to be drawn before its shell starts at a usual size (ms).
const DRAWN_WITHIN: u64 = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChoiceKind {
    Run,
    Terminal,
}

/// What the drawer shows: a run or a terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub kind: ChoiceKind,
    pub id: String,
}

impl Choice {
    pub fn run(id: impl Into<String>) -> Choice {
        Choice {
            kind: ChoiceKind::Run,
            id: id.into(),
        }
    }

    pub fn terminal(id: impl Into<String>) -> Choice {
        Choice {
            kind: ChoiceKind::Terminal,
            id: id.into(),
        }
    }
}

/// A terminal as the line shows it: the runtime's, or one opened here whose shell hasn't started.
#[derive(Clone, Debug, PartialEq)]
pub struct FootTerminal {
    pub terminal: ShownTerminal,
    /// Opened in this window, its shell not started yet.
    pub opening: bool,
    /// Why its shell couldn't start, in words.
    pub failed: Option<String>,
}

impl Deref for FootTerminal {
    type Target = ShownTerminal;

    fn deref(&self) -> &ShownTerminal {
        &self.terminal
    }
}

/// What the line shows now.
#[derive(Clone, Debug, PartialEq)]
pub struct FootState {
    /// The project's runs, its tasks' too, but those dismissed here.
    pub launches: Vec<Launch>,
    pub terminals: Vec<FootTerminal>,
    pub raised: bool,
    pub chosen: Option<Choice>,
    pub height: f64,
    /// A run or terminal that couldn't be closed, in words.
    pub problem: Option<String>,
}

/// How a terminal's output is attached: given its id and where to put each chunk, it returns what keeps the attachment
/// (dropped, it stops).
pub type Attach = Rc<dyn Fn(String, Rc<dyn Fn(TerminalChunk)>) -> Box<dyn Any>>;

/// What draws a terminal's text as its shell prints it.
pub type Draws = Rc<dyn Fn(&str)>;

/// The app's [`Attach`]: the connection's `AttachTerminal` stream, what the terminal printed so far and then on as it
/// prints. Where no connection is open it attaches to nothing.
pub fn attach_through(calls: Calls, scope: Scope) -> Attach {
    Rc::new(move |id, on| {
        let Some(client) = calls.client() else {
            return Box::new(());
        };
        let task = scope.spawn(async move {
            let mut stream = client.subscribe::<calls::AttachTerminal>(AttachTerminalPayload {
                id,
                extra: Default::default(),
            });
            while let Some(next) = stream.next_chunk().await {
                let Ok(chunks) = next else { break };
                for chunk in chunks {
                    on(chunk);
                }
            }
        });
        Box::new(task)
    })
}

/// A new terminal's id, the window's own, so it shows before the runtime has it.
pub fn new_terminal_id() -> String {
    let made = command_id();
    format!("term_{}", &made[4..24])
}

/// A session's wait to be drawn, woken as it is.
#[derive(Default)]
struct Drawn {
    done: Cell<bool>,
    waker: RefCell<Option<Waker>>,
}

impl Drawn {
    fn mark(&self) {
        self.done.set(true);
        if let Some(waker) = self.waker.borrow_mut().take() {
            waker.wake();
        }
    }

    fn wait(self: Rc<Self>) -> BoxedLocal<()> {
        poll_fn(move |context| {
            if self.done.get() {
                Poll::Ready(())
            } else {
                *self.waker.borrow_mut() = Some(context.waker().clone());
                Poll::Pending
            }
        })
        .boxed_local()
    }
}

/// The window each terminal is drawn in: its writes in order, one at a time, once its shell has started.
struct Attached {
    session: u64,
    ready: bool,
    waiting: String,
    writing: bool,
    cols: i64,
    rows: i64,
    printed: String,
    /// What draws what it prints, where it is drawn: `printed` holds only what came before.
    draws: Option<Draws>,
    drawn: Rc<Drawn>,
    /// What keeps its output attached.
    listening: Option<Box<dyn Any>>,
}

struct Held {
    state: FootState,
    // As the runtime says them, and what this window did before it said so.
    launches: Vec<Launch>,
    terminals: Vec<ShownTerminal>,
    opening: IndexMap<String, FootTerminal>,
    /// Opened here and answered, by when: a list the runtime said before it opened, heard after, doesn't drop it.
    answered: IndexMap<String, (u64, ShownTerminal)>,
    gone: HashSet<String>,
    attached: HashMap<String, Attached>,
    next_session: u64,
    // What the runtime said as it changed is newer than a first read that lands after it.
    heard_launches: bool,
    heard_terminals: bool,
}

struct Core {
    scope: Scope,
    calls: Calls,
    project_id: String,
    saved: Saved,
    attach: Attach,
    held: State<Held>,
}

/// A project's status line. Clones are the same.
#[derive(Clone)]
pub struct FootStore {
    core: Rc<Core>,
}

fn kept_height(saved: &Saved) -> f64 {
    saved
        .get(HEIGHT_KEY)
        .and_then(|kept| kept.trim().parse::<f64>().ok())
        .filter(|kept| kept.is_finite() && *kept >= LEAST_HEIGHT)
        .unwrap_or(HEIGHT)
}

fn shown_launches(held: &Held) -> Vec<Launch> {
    held.launches
        .iter()
        .filter(|launch| !held.gone.contains(&launch.id))
        .cloned()
        .collect()
}

fn shown_terminals(held: &Held) -> Vec<FootTerminal> {
    let known: HashSet<&str> = held.terminals.iter().map(|one| one.id.as_str()).collect();
    let mut shown: Vec<FootTerminal> = held
        .terminals
        .iter()
        .filter(|one| !held.gone.contains(&one.id))
        .map(|one| FootTerminal {
            terminal: one.clone(),
            opening: false,
            failed: None,
        })
        .collect();
    shown.extend(
        held.opening
            .values()
            .filter(|one| !known.contains(one.id.as_str()) && !held.gone.contains(&one.id))
            .cloned(),
    );
    shown
}

/// What is chosen, while it is there; where it went, the next one along, else the drawer lowers.
fn settle(held: &mut Held) {
    let launches = shown_launches(held);
    let terminals = shown_terminals(held);
    let there = match &held.state.chosen {
        None => true,
        Some(chosen) => match chosen.kind {
            ChoiceKind::Run => launches.iter().any(|one| one.id == chosen.id),
            ChoiceKind::Terminal => terminals.iter().any(|one| one.id == chosen.id),
        },
    };
    let along = terminals
        .last()
        .map(|one| Choice::terminal(&one.id))
        .or_else(|| launches.last().map(|one| Choice::run(&one.id)));
    held.state.launches = launches;
    held.state.terminals = terminals;
    if !there {
        held.state.raised = held.state.raised && along.is_some();
        held.state.chosen = along;
    }
}

fn forget(held: &mut Held, id: &str) {
    held.attached.remove(id);
    held.opening.shift_remove(id);
}

impl FootStore {
    /// The project's store, on the app's attachment of terminals' output.
    pub fn through(scope: &Scope, calls: Calls, saved: &Saved, project_id: &str) -> FootStore {
        let attach = attach_through(calls.clone(), scope.clone());
        FootStore::new(scope, calls, saved, project_id, attach)
    }

    /// The project's store, started as it is first asked for: it reads its runs and terminals.
    pub fn new(
        scope: &Scope,
        calls: Calls,
        saved: &Saved,
        project_id: &str,
        attach: Attach,
    ) -> FootStore {
        let held = Held {
            state: FootState {
                launches: Vec::new(),
                terminals: Vec::new(),
                raised: false,
                chosen: None,
                height: kept_height(saved),
                problem: None,
            },
            launches: Vec::new(),
            terminals: Vec::new(),
            opening: IndexMap::new(),
            answered: IndexMap::new(),
            gone: HashSet::new(),
            attached: HashMap::new(),
            next_session: 0,
            heard_launches: false,
            heard_terminals: false,
        };
        let store = FootStore {
            core: Rc::new(Core {
                scope: scope.clone(),
                calls,
                project_id: project_id.to_owned(),
                saved: saved.clone(),
                attach,
                held: State::new(held, scope),
            }),
        };
        store.read();
        store
    }

    fn read(&self) {
        let project_id = self.core.project_id.clone();
        let store = self.clone();
        let asked = project_id.clone();
        self.core.scope.detach(async move {
            let read = store
                .core
                .calls
                .call::<calls::ListLaunches>(ListLaunchesPayload {
                    project_id: asked,
                    extra: Default::default(),
                })
                .await;
            if let Ok(read) = read {
                store.core.held.update(|held| {
                    if held.heard_launches {
                        return;
                    }
                    held.launches = read;
                    settle(held);
                });
            }
        });
        let store = self.clone();
        self.core.scope.detach(async move {
            let read = store
                .core
                .calls
                .call::<calls::ListTerminals>(ListTerminalsPayload {
                    project_id,
                    extra: Default::default(),
                })
                .await;
            if let Ok(read) = read {
                store.core.held.update(|held| {
                    if held.heard_terminals {
                        return;
                    }
                    let mut terminals = read.clone();
                    terminals.extend(
                        held.answered
                            .values()
                            .map(|(_, shown)| shown.clone())
                            .filter(|one| !read.iter().any(|known| known.id == one.id)),
                    );
                    held.terminals = terminals;
                    settle(held);
                });
            }
        });
    }

    /// What the line shows now.
    pub fn get(&self) -> FootState {
        self.core.held.read(|held| held.state.clone())
    }

    /// Raises the drawer on it, or, chosen already and up, lowers it.
    pub fn press(&self, choice: Choice) {
        self.core.held.update(|held| {
            let same = held.state.chosen.as_ref() == Some(&choice);
            if same && held.state.raised {
                held.state.raised = false;
            } else {
                held.state.raised = true;
                held.state.chosen = Some(choice);
            }
        });
    }

    pub fn show(&self, choice: Choice) {
        self.core.held.update(|held| {
            held.state.raised = true;
            held.state.chosen = Some(choice);
        });
    }

    pub fn lower(&self) {
        self.core.held.update(|held| held.state.raised = false);
    }

    /// How tall the drawer is, kept for this window's next launch.
    pub fn set_height(&self, height: f64) {
        self.core
            .saved
            .set(HEIGHT_KEY, format!("{}", height.round() as i64));
        self.core.held.update(|held| held.state.height = height);
    }

    /// Puts away why what was closed last is back.
    pub fn dismiss_problem(&self) {
        self.core.held.update(|held| held.state.problem = None);
    }

    /// A terminal's session as it stands: a number, new each time the terminal is attached afresh. Made as it is first
    /// shown; one the runtime already has attaches its output at once.
    ///
    /// Asked each time the terminal is drawn, so it tells no view: told, they would all be drawn again for it, without end.
    pub fn session_of(&self, id: &str) -> u64 {
        let (session, ready) = self.core.held.quietly(|held| {
            if let Some(there) = held.attached.get(id) {
                return (there.session, false);
            }
            held.next_session += 1;
            let session = held.next_session;
            let ready = !held.opening.contains_key(id);
            held.attached.insert(
                id.to_owned(),
                Attached {
                    session,
                    ready,
                    waiting: String::new(),
                    writing: false,
                    cols: 80,
                    rows: 24,
                    printed: String::new(),
                    draws: None,
                    drawn: Rc::new(Drawn::default()),
                    listening: None,
                },
            );
            (session, ready)
        });
        if ready {
            self.listen(id);
        }
        session
    }

    /// Whether the terminal has a session now.
    pub fn has_session(&self, id: &str) -> bool {
        self.core.held.read(|held| held.attached.contains_key(id))
    }

    /// What the terminal's shell printed, and that it ended, as its session draws it.
    pub fn printed(&self, id: &str) -> String {
        self.core.held.read(|held| {
            held.attached
                .get(id)
                .map(|one| one.printed.clone())
                .unwrap_or_default()
        })
    }

    /// Has what the terminal's shell prints go to what draws it: what it printed so far first, then each piece as it
    /// comes, kept here no longer.
    pub fn draw_on(&self, id: &str, draws: Draws) {
        let so_far = self.core.held.quietly(|held| {
            let one = held.attached.get_mut(id)?;
            one.draws = Some(draws.clone());
            Some(std::mem::take(&mut one.printed))
        });
        if let Some(so_far) = so_far.filter(|text| !text.is_empty()) {
            draws(&so_far);
        }
    }

    /// What is typed in the terminal: kept for its shell, sent in order, one write at a time, once it has started.
    pub fn typed(&self, id: &str, data: &str) {
        let known = self
            .core
            .held
            .quietly(|held| match held.attached.get_mut(id) {
                Some(one) => {
                    one.waiting.push_str(data);
                    true
                }
                None => false,
            });
        if known {
            self.pump(id);
        }
    }

    /// The terminal's window was sized, by its session or the person: the shell is told once it has started.
    pub fn resized(&self, id: &str, cols: i64, rows: i64) {
        let ready = self
            .core
            .held
            .quietly(|held| match held.attached.get_mut(id) {
                Some(one) => {
                    one.cols = cols;
                    one.rows = rows;
                    one.ready
                }
                None => false,
            });
        if ready {
            self.resize_in_runtime(id, cols, rows);
        }
    }

    /// The terminal was drawn, at this size: where its shell hasn't started, it starts at it.
    pub fn drawn(&self, id: &str, cols: i64, rows: i64) {
        let drawn = self.core.held.update(|held| {
            held.attached.get_mut(id).map(|one| {
                one.cols = cols;
                one.rows = rows;
                one.drawn.clone()
            })
        });
        if let Some(drawn) = drawn {
            drawn.mark();
        }
    }

    /// Opens a terminal at once, shown in the drawer: in the run's folder, else the task's worktree, else the
    /// project's repository (`at` says where, in words).
    pub fn open_terminal(
        &self,
        task_id: Option<&str>,
        launch_id: Option<&str>,
        at: &str,
    ) -> String {
        let id = new_terminal_id();
        let started_at = jiff::Timestamp::from_millisecond(self.core.scope.now() as i64)
            .map(|at| at.to_string())
            .unwrap_or_default();
        self.core.held.update(|held| {
            held.opening.insert(
                id.clone(),
                FootTerminal {
                    terminal: ShownTerminal {
                        id: id.clone(),
                        project_id: self.core.project_id.clone(),
                        task_id: task_id.map(str::to_owned),
                        launch_id: launch_id.map(str::to_owned),
                        folder: String::new(),
                        r#where: at.to_owned(),
                        title: String::new(),
                        busy: false,
                        started_at,
                        exited: None,
                        extra: Default::default(),
                    },
                    opening: true,
                    failed: None,
                },
            );
        });
        self.session_of(&id);
        self.core.held.update(|held| {
            held.state.terminals = shown_terminals(held);
            held.state.raised = true;
            held.state.chosen = Some(Choice::terminal(&id));
            held.state.problem = None;
        });
        let store = self.clone();
        let (opened, task_id, launch_id) = (
            id.clone(),
            task_id.map(str::to_owned),
            launch_id.map(str::to_owned),
        );
        self.core
            .scope
            .detach(async move { store.start(opened, task_id, launch_id).await });
        id
    }

    /// Its shell starts at the size it was drawn at, or a terminal's usual where it isn't drawn soon.
    async fn start(&self, id: String, task_id: Option<String>, launch_id: Option<String>) {
        let drawn = self
            .core
            .held
            .read(|held| held.attached.get(&id).map(|one| one.drawn.clone()));
        if let Some(drawn) = drawn {
            or(drawn.wait(), self.core.scope.sleep(DRAWN_WITHIN)).await;
        } else {
            self.core.scope.sleep(DRAWN_WITHIN).await;
        }
        let (cols, rows) = self.core.held.read(|held| {
            held.attached
                .get(&id)
                .map_or((80, 24), |one| (one.cols, one.rows))
        });
        let opened = self
            .core
            .calls
            .call::<calls::OpenTerminal>(OpenTerminalPayload {
                cols: cols.max(2),
                command_id: command_id(),
                id: id.clone(),
                launch_id,
                project_id: self.core.project_id.clone(),
                rows: rows.max(2),
                task_id,
                extra: Default::default(),
            })
            .await;
        match opened {
            Ok(shown) => {
                let attached = self.has_session(&id);
                // Closed as it opened: closed in the runtime too, or back with a line.
                if !attached {
                    self.close_in_runtime(&id, Some(shown));
                    return;
                }
                let now = self.core.scope.now();
                let size = self.core.held.update(|held| {
                    let one = held.attached.get_mut(&id)?;
                    one.ready = true;
                    let size = (one.cols, one.rows);
                    held.opening.shift_remove(&id);
                    if !held.terminals.iter().any(|known| known.id == id) {
                        held.terminals.push(shown.clone());
                        held.answered.insert(id.clone(), (now, shown));
                    }
                    Some(size)
                });
                self.listen(&id);
                if let Some((cols, rows)) = size.filter(|(cols, _)| *cols != 0) {
                    self.resize_in_runtime(&id, cols, rows);
                }
                self.pump(&id);
                self.core.held.update(settle);
            }
            Err(failure) => {
                let said = failure.words();
                let line = format!("\x1b[31m{said}\x1b[0m\r\n");
                self.core.held.update(|held| {
                    if let Some(was) = held.opening.get_mut(&id) {
                        was.failed = Some(said);
                        was.terminal.exited = Some(ShownTerminalExited {
                            code: 1.0.into(),
                            extra: Default::default(),
                        });
                    }
                    if let Some(one) = held.attached.get_mut(&id) {
                        one.printed.push_str(&line);
                    }
                    settle(held);
                });
            }
        }
    }

    /// Closes it: a terminal and what runs in it; a run stopped, or one that ended cleared.
    pub fn dismiss(&self, choice: Choice) {
        let id = choice.id.clone();
        match choice.kind {
            ChoiceKind::Terminal => {
                let failed_here = self.core.held.update(|held| {
                    held.gone.insert(id.clone());
                    // What couldn't be closed before is no longer the news.
                    held.state.problem = None;
                    let failed_here = held
                        .opening
                        .get(&id)
                        .is_some_and(|one| one.failed.is_some());
                    forget(held, &id);
                    settle(held);
                    failed_here
                });
                if !failed_here {
                    self.close_in_runtime(&id, None);
                }
            }
            ChoiceKind::Run => {
                let running = self.core.held.update(|held| {
                    held.gone.insert(id.clone());
                    held.state.problem = None;
                    let running = held
                        .launches
                        .iter()
                        .find(|one| one.id == id)
                        .is_some_and(|run| run.ended.is_none());
                    settle(held);
                    running
                });
                let store = self.clone();
                self.core.scope.detach(async move {
                    let closing = if running {
                        store
                            .core
                            .calls
                            .call::<calls::StopLaunch>(StopLaunchPayload {
                                command_id: command_id(),
                                id: id.clone(),
                                extra: Default::default(),
                            })
                            .await
                    } else {
                        store
                            .core
                            .calls
                            .call::<calls::ClearLaunch>(ClearLaunchPayload {
                                command_id: command_id(),
                                id: id.clone(),
                                extra: Default::default(),
                            })
                            .await
                    };
                    if let Err(failure) = closing {
                        store.core.held.update(|held| {
                            held.gone.remove(&id);
                            held.state.problem = Some(failure.words());
                            settle(held);
                        });
                    }
                });
            }
        }
    }

    /// What the runtime says as it changes: this project's runs, and its terminals.
    pub fn heard(&self, event: &HeardEvent) {
        match event {
            HeardEvent::Launches(said) if said.project_id == self.core.project_id => {
                self.core.held.update(|held| {
                    held.heard_launches = true;
                    held.launches = said.launches.clone();
                    settle(held);
                });
            }
            HeardEvent::Terminals(said) if said.project_id == self.core.project_id => {
                let now = self.core.scope.now();
                self.core.held.update(|held| {
                    held.heard_terminals = true;
                    let listed: HashSet<&str> =
                        said.terminals.iter().map(|one| one.id.as_str()).collect();
                    held.answered.retain(|id, (at, _)| {
                        !(listed.contains(id.as_str()) || now.saturating_sub(*at) > ANSWERED_FOR)
                    });
                    let mut terminals = said.terminals.clone();
                    terminals.extend(held.answered.values().map(|(_, shown)| shown.clone()));
                    held.terminals = terminals;
                    let open: HashSet<String> =
                        held.terminals.iter().map(|one| one.id.clone()).collect();
                    // Gone in the runtime, as a shell ends well: gone here too, but one still opening.
                    let ended: Vec<String> = held
                        .attached
                        .keys()
                        .filter(|id| !open.contains(*id) && !held.opening.contains_key(*id))
                        .cloned()
                        .collect();
                    for id in ended {
                        forget(held, &id);
                    }
                    let opening = &held.opening;
                    held.gone
                        .retain(|id| open.contains(id) || opening.contains_key(id));
                    settle(held);
                });
            }
            _ => {}
        }
    }

    /// A terminal the runtime didn't close is back, drawn again from what it kept, with why.
    fn close_failed(&self, id: &str, failure: &Failed, shown: Option<ShownTerminal>) {
        let now = self.core.scope.now();
        self.core.held.update(|held| {
            held.gone.remove(id);
            if let Some(shown) = shown
                && !held.terminals.iter().any(|known| known.id == id)
            {
                held.terminals.push(shown.clone());
                held.answered.insert(id.to_owned(), (now, shown));
            }
            held.state.problem = Some(failure.words());
            settle(held);
        });
    }

    fn close_in_runtime(&self, id: &str, shown: Option<ShownTerminal>) {
        let store = self.clone();
        let id = id.to_owned();
        self.core.scope.detach(async move {
            let closed = store
                .core
                .calls
                .call::<calls::CloseTerminal>(CloseTerminalPayload {
                    command_id: command_id(),
                    id: id.clone(),
                    extra: Default::default(),
                })
                .await;
            if let Err(failure) = closed {
                store.close_failed(&id, &failure, shown);
            }
        });
    }

    fn resize_in_runtime(&self, id: &str, cols: i64, rows: i64) {
        let calls = self.core.calls.clone();
        let id = id.to_owned();
        self.core.scope.detach(async move {
            let _ = calls
                .call::<calls::ResizeTerminal>(ResizeTerminalPayload {
                    cols,
                    id,
                    rows,
                    extra: Default::default(),
                })
                .await;
        });
    }

    /// Sends what waits to be written, one write at a time, in order. No view shows what waits, or that it goes.
    fn pump(&self, id: &str) {
        let data = self.core.held.quietly(|held| {
            let one = held.attached.get_mut(id)?;
            if !one.ready || one.writing || one.waiting.is_empty() {
                return None;
            }
            one.writing = true;
            Some(std::mem::take(&mut one.waiting))
        });
        let Some(data) = data else { return };
        let store = self.clone();
        let id = id.to_owned();
        self.core.scope.detach(async move {
            let _ = store
                .core
                .calls
                .call::<calls::WriteTerminal>(WriteTerminalPayload {
                    data,
                    id: id.clone(),
                    extra: Default::default(),
                })
                .await;
            store.core.held.quietly(|held| {
                if let Some(one) = held.attached.get_mut(&id) {
                    one.writing = false;
                }
            });
            store.pump(&id);
        });
    }

    /// Its output, from what it printed so far, drawn as it comes.
    fn listen(&self, id: &str) {
        let weak: Weak<Core> = Rc::downgrade(&self.core);
        let into = id.to_owned();
        let on: Rc<dyn Fn(TerminalChunk)> = Rc::new(move |chunk| {
            let Some(core) = weak.upgrade() else { return };
            let text = match chunk {
                TerminalChunk::Data(data) => data.data,
                TerminalChunk::Exit(exit) => {
                    format!("\r\n\x1b[2m[exited {}]\x1b[0m\r\n", exit.code.get())
                }
            };
            let draws = (core.held).read(|held| held.attached.get(&into)?.draws.clone());
            match draws {
                Some(draws) => draws(&text),
                None => core.held.update(|held| {
                    if let Some(one) = held.attached.get_mut(&into) {
                        one.printed.push_str(&text);
                    }
                }),
            }
        });
        let guard = (self.core.attach)(id.to_owned(), on);
        self.core.held.quietly(|held| {
            if let Some(one) = held.attached.get_mut(id) {
                one.listening = Some(guard);
            }
        });
    }
}

/// Each terminal's name by where it is, numbered where two are in the same place (`terminalNames`): by id, in order.
pub fn terminal_names<'a>(
    terminals: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> IndexMap<String, String> {
    let mut counted: HashMap<&str, usize> = HashMap::new();
    let mut names = IndexMap::new();
    for (id, at) in terminals {
        let n = counted.entry(at).or_insert(0);
        *n += 1;
        names.insert(
            id.to_owned(),
            if *n == 1 {
                at.to_owned()
            } else {
                format!("{at} {n}")
            },
        );
    }
    names
}

/// What Ctrl+` does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalKey {
    /// Opens one.
    Open,
    /// Raises the last, by its id.
    Raise(String),
    /// Lowers the drawer.
    Lower,
}

impl TerminalKey {
    /// With Shift (`fresh`), or where there is none yet, it opens one; else it raises the last, or, raised already,
    /// lowers it. Hidden, the line is as good as closed: nothing is lowered.
    pub fn of(state: &FootState, fresh: bool, shown: bool) -> TerminalKey {
        let raised = state.raised
            && (state.chosen.as_ref()).is_some_and(|one| one.kind == ChoiceKind::Terminal);
        match state.terminals.last() {
            Some(_) if !fresh && shown && raised => TerminalKey::Lower,
            Some(last) if !fresh => TerminalKey::Raise(last.id.clone()),
            _ => TerminalKey::Open,
        }
    }
}
