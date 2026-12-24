//! This computer's workspace ([`HERE`]): its runtime, as the shell hosts it, connected as each launch starts, and its
//! store opened once, on the first connection. The window shows it as it stands (`Standing`):
//!
//! - opening, at the stage the runtime last said, until a launch serves the window;
//! - connected;
//! - reconnecting, its screens as they were, as a connection ends under a runtime still running (made again after a
//!   moment) or as the runtime restarts (made as the next launch serves);
//! - failed, where no runtime served the window within 15 seconds, the renderer's wait for its port, with Try again;
//! - stopped, where another Althar has the profile open (Try again), an update couldn't move its data (the copy shown
//!   from `~`, and in the file manager), or the runtime kept stopping.
//!
//! Connecting never holds the runtime from stopping: the connection is made on a thread of its own, and quitting stops
//! the runtime wherever it is shared (`Runtime::stop`), which ends a connection still waiting for the runtime's ready.

use std::cell::{Cell, RefCell};
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::places::Places;
use althar_client::{Connected, HERE, NotMoved, Standing, Stop, Workspaces};
use althar_contract::{Client, Connection, Handshake};
use althar_shell::diagnostics::launch::Launch;
use althar_shell::places::task_folders::free_at;
use althar_shell::runtime::{AfterExit, FromRuntime, Role, Runtime, RuntimeEvent};
use althar_shell::runtime_process::store_failure::{
    Stopped, StoreFailure, failure_for_window, store_failure_of,
};
use althar_store::sync::{Options, Pages};
use althar_words::words;
use gpui_kit::{App, AsyncApp};

use crate::control::{self, Heard};
use crate::executor;

/// Less free than this, in bytes, and nothing Althar keeps fits any more.
const NO_ROOM: u64 = 16 * 1024 * 1024;

/// How many items a page of a thread reads: as many as a conversation draws at once (the renderer's `PAGE`).
const ITEMS_PAGE: i64 = 100;
/// How long the window waits for a runtime to serve it before it says the runtime didn't start (the renderer's wait for
/// its port).
const SERVED_WITHIN: Duration = Duration::from_secs(15);
/// How long after a connection ends under a runtime still running it is made again (the store's `AGAIN`).
const AGAIN: Duration = Duration::from_secs(1);

/// This computer's workspace, as the app connects it.
pub struct Here {
    runtime: Arc<Runtime>,
    workspaces: Rc<Workspaces>,
    connected: Connected,
    /// Each attempt to connect, numbered: what an attempt since superseded opens is let go.
    attempt: Cell<u64>,
    /// What the runtime last said it can't serve, with the copy's own path, which the file manager is shown.
    failure: RefCell<Option<StoreFailure>>,
    home: PathBuf,
    /// Each step of this launch the window reaches, for main.log.
    launch: Launch,
    /// When the window's first connection began.
    began: Cell<Option<Instant>>,
}

/// The end-to-end tests' stand-in for a runtime that never serves (`ALTHAR_NO_RUNTIME`): the window's failure screen, at
/// once. Only in a build with their hooks.
fn never_connects() -> bool {
    cfg!(feature = "test-hooks") && std::env::var("ALTHAR_NO_RUNTIME").is_ok_and(|on| on == "1")
}

impl Here {
    pub fn new(runtime: Arc<Runtime>, workspaces: Rc<Workspaces>, launch: Launch) -> Rc<Here> {
        let connected = workspaces.add(HERE, true);
        // What a call fails for, where the runtime has no words for it, is most often a full disk where there is one.
        connected.set_disk_full(Rc::new(|| {
            free_at(&Places::here().profile).is_some_and(|free| free < NO_ROOM)
        }));
        workspaces.set_standing(HERE, Standing::Opening { stage: None });
        Rc::new(Here {
            runtime,
            workspaces,
            connected,
            attempt: Cell::new(0),
            failure: RefCell::new(None),
            home: std::env::home_dir().unwrap_or_default(),
            launch,
            began: Cell::new(None),
        })
    }

    pub fn runtime(&self) -> &Arc<Runtime> {
        &self.runtime
    }

    fn set(&self, standing: Standing) {
        self.workspaces.set_standing(HERE, standing);
    }

    fn standing(&self) -> Option<Standing> {
        self.workspaces.standing(HERE)
    }

    /// Its store shows what it held while its connection is made again; before it is opened, it is still opening.
    fn coming_back(&self) -> Standing {
        if self.workspaces.opened(HERE) {
            Standing::Reconnecting
        } else {
            Standing::Opening { stage: None }
        }
    }

    /// Has the window hear that no runtime serves, where a spec has none run: no launch starts for it to connect to.
    pub fn unserved(self: &Rc<Self>, cx: &mut App) {
        if never_connects() {
            self.connect(None, cx);
        }
    }

    pub fn hear(self: &Rc<Self>, event: RuntimeEvent, cx: &mut App) {
        match event {
            RuntimeEvent::Started { launch, .. } => {
                self.connected.launched(launch);
                self.set(self.coming_back());
                self.connect(Some(launch), cx);
            }
            RuntimeEvent::Said(said) => self.said(&said),
            RuntimeEvent::Exited { launch, code, next } => {
                crate::computer::stop(words().main.processes.computer.runtime_stopped);
                // Its connection ended with it.
                self.connected.exited(launch);
                match next {
                    AfterExit::Restart => self.set(self.coming_back()),
                    AfterExit::GiveUp => self.set(Standing::Stopped(Stop::GaveUp { code })),
                    // Quitting, or a store it can't serve: it stands as the runtime said.
                    AfterExit::Stay => {}
                }
            }
        }
    }

    fn said(&self, said: &FromRuntime) {
        crate::computer::hear(said, &self.runtime);
        match control::hear(said) {
            Heard::Pages(ask) => crate::pages::hear(ask, self.runtime.clone()),
            Heard::Stage(stage) => {
                // Logged, as main logs each, and shown as the window opens.
                eprintln!("Startup stage stage={stage}");
                if let Some(Standing::Opening { .. }) = self.standing() {
                    self.set(Standing::Opening { stage: Some(stage) });
                }
            }
            Heard::Stopped(_) => {
                let Some(failure) = store_failure_of(said) else {
                    return;
                };
                // The window shows where the copy is as the person knows the place; the file manager is shown it here.
                let shown = failure_for_window(&failure, &self.home);
                let stop = match shown.stopped {
                    Stopped::Held => Stop::ProfileInUse {
                        reason: shown.reason,
                    },
                    Stopped::Newer => Stop::Newer {
                        version: shown.version,
                    },
                    Stopped::Moving | Stopped::Copying => Stop::NotMoved {
                        stopped: if shown.stopped == Stopped::Moving {
                            NotMoved::Moving
                        } else {
                            NotMoved::Copying
                        },
                        backup: shown.backup,
                        reason: shown.reason,
                    },
                };
                *self.failure.borrow_mut() = Some(failure);
                self.set(Standing::Stopped(stop));
            }
            Heard::Ready | Heard::Passed => {}
        }
    }

    /// Connects the window to the launch running, or to the next to start: on a thread of its own, which waits at most
    /// 15 seconds for a runtime to serve, then for its ready, however long its start takes.
    fn connect(self: &Rc<Self>, launch: Option<u32>, cx: &mut App) {
        let attempt = self.attempt.get() + 1;
        self.attempt.set(attempt);
        if self.began.get().is_none() {
            self.began.set(Some(Instant::now()));
            self.launch.mark("open-window-start", None, None);
            self.launch.mark("client-created-start", None, None);
        }
        let runtime = self.runtime.clone();
        let (said, opened) = async_channel::bounded(1);
        let thread = std::thread::Builder::new()
            .name("althar-window-connect".into())
            .spawn(move || {
                let _ = said.send_blocking(match never_connects() {
                    true => Err(Unopened::NotServed),
                    false => open_connection(&runtime),
                });
            });
        if let Err(error) = thread {
            eprintln!("the window can't connect to the runtime: {error}");
            return;
        }
        let here = self.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            if let Ok(opened) = opened.recv().await {
                cx.update(|cx| here.opened(launch, attempt, opened, cx));
            }
        })
        .detach();
    }

    fn opened(
        self: &Rc<Self>,
        launch: Option<u32>,
        attempt: u64,
        opened: Result<Opened, Unopened>,
        cx: &mut App,
    ) {
        if attempt != self.attempt.get() {
            return;
        }
        let launch = launch.or(self.connected.launch());
        match opened {
            Ok(Opened { client, ended }) => {
                // Opened on a launch that has gone since: dropped, closing it, as the next launch connects.
                let Some(number) = launch.and_then(|launch| self.connected.take(launch, client))
                else {
                    return;
                };
                self.set(Standing::Connected);
                self.watch(launch, number, ended, cx);
                if !self.workspaces.opened(HERE) {
                    self.launch.mark("port-received", None, None);
                    self.launch.mark("client-created", self.since_began(), None);
                    let here = self.clone();
                    cx.spawn(async move |cx: &mut AsyncApp| here.open_store(cx).await)
                        .detach();
                }
            }
            Err(Unopened::NotServed) => self.set(Standing::Failed {
                reason: words()
                    .app
                    .shared
                    .workspace_connection
                    .runtime_did_not_start
                    .to_owned(),
            }),
            // The launch ended under it, as one stopping or quitting does: the next one connects as it starts.
            Err(Unopened::Ended(_)) if launch.is_none() || self.connected.launch() != launch => {}
            Err(Unopened::Ended(why)) => {
                eprintln!("the window's connection to the runtime didn't open: {why}");
                self.again(launch, cx);
            }
        }
    }

    /// Hears its connection end: while it was the one held and its launch runs still, it is made again in a moment.
    fn watch(
        self: &Rc<Self>,
        launch: Option<u32>,
        number: u64,
        ended: async_channel::Receiver<()>,
        cx: &mut App,
    ) {
        let here = self.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            let _ = ended.recv().await;
            cx.update(|cx| {
                if here.connected.ended(number) {
                    here.set(Standing::Reconnecting);
                    here.again(launch, cx);
                }
            });
        })
        .detach();
    }

    /// Connects again after a moment, where the launch it was for still runs and nothing has connected meanwhile.
    fn again(self: &Rc<Self>, launch: Option<u32>, cx: &mut App) {
        let here = self.clone();
        let attempt = self.attempt.get();
        let waiting = cx.background_executor().timer(AGAIN);
        cx.spawn(async move |cx: &mut AsyncApp| {
            waiting.await;
            cx.update(|cx| {
                if here.attempt.get() == attempt
                    && launch.is_some()
                    && here.connected.launch() == launch
                    && !here.connected.is_open()
                {
                    here.connect(launch, cx);
                }
            });
        })
        .detach();
    }

    /// How long since the window's first connection began, in milliseconds.
    fn since_began(&self) -> Option<f64> {
        self.began.get().map(whole_ms)
    }

    async fn open_store(self: &Rc<Self>, cx: &mut AsyncApp) {
        let runtime = executor::runtime(
            cx.background_executor().clone(),
            cx.foreground_executor().clone(),
        );
        let options = Options {
            // Read again at each launch, as Electron's window does, whose store is kept in memory alone (`keptFor`).
            kept: None,
            pages: Pages {
                items: Some(ITEMS_PAGE),
                ..Pages::default()
            },
        };
        self.launch.mark("first-collections-start", None, None);
        let opening = Instant::now();
        self.workspaces.open(HERE, runtime, options).await;
        self.launch
            .mark("first-collections", Some(whole_ms(opening)), None);
        self.launch
            .mark("open-window-resolved", self.since_began(), None);
    }

    /// The person asks to try again: where another Althar had the profile, the runtime that found it held stops and a
    /// new one starts; where none served the window in time, it connects again.
    pub fn try_again(self: &Rc<Self>, cx: &mut App) {
        match self.standing() {
            Some(Standing::Stopped(Stop::ProfileInUse { .. })) => {
                *self.failure.borrow_mut() = None;
                self.set(Standing::Opening { stage: None });
                self.runtime.try_again();
            }
            Some(Standing::Failed { .. }) => {
                self.set(self.coming_back());
                self.connect(self.connected.launch(), cx);
            }
            _ => {}
        }
    }

    /// Shows the copy of the data from before the update in the file manager, where one was made.
    pub fn show_backup(&self) {
        let backup = self
            .failure
            .borrow()
            .as_ref()
            .and_then(|failure| failure.backup.clone());
        if let Some(backup) = backup {
            show_in_folder(Path::new(&backup));
        }
    }

    /// The app quits: nothing connects again, and what is held goes.
    pub fn close(&self) {
        self.attempt.set(self.attempt.get() + 1);
        self.connected.close();
    }
}

fn whole_ms(since: Instant) -> f64 {
    since.elapsed().as_millis() as f64
}

/// A connection open, and what says it ended.
struct Opened {
    client: Client,
    ended: async_channel::Receiver<()>,
}

/// Why a connection didn't open.
enum Unopened {
    /// No runtime served the window in time.
    NotServed,
    /// The runtime's end of it ended, or it didn't open.
    Ended(String),
}

/// The window's connection to the runtime running: opened through the shell, which waits for one to serve, and read on
/// a thread of its own, which says when it ends.
fn open_connection(runtime: &Runtime) -> Result<Opened, Unopened> {
    let stream = runtime
        .connect(Role::Window, SERVED_WITHIN)
        .map_err(|error| match error.kind() {
            io::ErrorKind::TimedOut => Unopened::NotServed,
            _ => Unopened::Ended(error.to_string()),
        })?;
    async_io::block_on(async {
        let stream =
            async_io::Async::new(stream).map_err(|error| Unopened::Ended(error.to_string()))?;
        let (reader, writer) = futures_lite::io::split(stream);
        // Held where a spec says, as a runtime too busy to hear the window.
        #[cfg(feature = "test-hooks")]
        let writer = crate::hooks::Holds::over(writer);
        // Its ready comes once the runtime is: as long as its start takes, or never, where its store can't be served,
        // until it stops.
        let (connection, driver, _) = Connection::open(reader, writer, Handshake::Trusted)
            .await
            .map_err(|error| Unopened::Ended(error.message.clone()))?;
        let (end, ended) = async_channel::bounded(1);
        std::thread::Builder::new()
            .name("althar-window-connection".into())
            .spawn(move || {
                async_io::block_on(driver);
                let _ = end.try_send(());
            })
            .map_err(|error| Unopened::Ended(error.to_string()))?;
        // The window's own runtime, of its own release: every call it knows is there.
        Ok(Opened {
            client: Client::unchecked(connection),
            ended,
        })
    })
}

/// Shows a file in the system's file manager, off the window's thread: on Linux it waits for one on the session bus.
pub(crate) fn show_in_folder(path: &Path) {
    // A spec asks what would have been shown: nothing opens on its desktop.
    #[cfg(feature = "test-hooks")]
    if crate::hooks::keeps_shown(path) {
        return;
    }
    let path = path.to_owned();
    let shown = std::thread::Builder::new()
        .name("althar-show-in-folder".into())
        .spawn(move || althar_shell::system::open::show_in_folder(&path));
    if let Err(error) = shown {
        eprintln!("the file manager didn't open: {error}");
    }
}
