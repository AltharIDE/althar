//! The native desktop app (docs/plans/native.md): Althar's runtime started and kept as Electron's main keeps it
//! (althar-shell), the window's workspace connected to it (althar-contract) and kept in the window's store
//! (althar-store), and the screens drawn from that store (althar-screens).
//!
//! Data flows one way: the runtime's feed comes on the window's connection, read on the connection's own thread
//! (`connection`); the store's driver, on the window's thread, moves the store; the store says it moved, the screens
//! on show read their selectors and draw. A press goes back the other way: it shows in the store at once, its command
//! goes on the connection, and the store holds it until the change that names its command arrives.

mod connection;
mod control;
mod executor;
#[cfg(feature = "test-hooks")]
mod hooks;
mod places;
#[cfg(unix)]
mod signals;

use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use althar_contract::{Client, Connection, Handshake};
use althar_screens::views::{Live, Stage, WindowView};
use althar_screens::{HERE, Workspace};
use althar_shell::runtime::{AfterExit, Runtime, RuntimeEvent, RuntimeOptions, ToRuntime};
use althar_store::sync::{Driver, Options, Pages, workspace_of};
use althar_words::words;
use gpui_kit::{
    App, AppContext, AsyncApp, Bounds, Entity, TitlebarOptions, WindowBounds, WindowOptions, px,
    size,
};
use serde_json::Value;

use connection::{Commands, Connected, ContractCalls};
use control::{Heard, Stop};
use places::Places;

/// How many items a page of a thread reads: as many as a conversation draws at once (the renderer's `PAGE`).
const ITEMS_PAGE: i64 = 100;

fn main() {
    let places = Places::here();
    let locale = althar_words::choose_locale(
        "system",
        &system_languages()
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
    );
    althar_words::set_locale(locale.tag());
    let preferences = Preferences::read(&places.profile);
    // Read again for each launch, as Electron's main reads the folder chosen for tasks again each time it starts one.
    let tag = locale.tag().to_owned();
    let options = move || {
        let places = Places::here();
        RuntimeOptions {
            node: None,
            bundle: None,
            profile: places.profile,
            worktrees: places.worktrees,
            chosen_worktrees: places.chosen_worktrees,
            logs: places.logs,
            compile_cache: places.compile_cache,
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            locale: tag.clone(),
            // The person's Althar account comes with its feature flag (wave 4).
            accounts: false,
            env: Vec::new(),
        }
    };
    let (runtime, events) = match Runtime::start(options) {
        Ok(started) => started,
        Err(error) => {
            eprintln!("Althar's runtime didn't start: {error}");
            std::process::exit(1);
        }
    };
    // What main tells every runtime as it starts, which the shell tells each one after it.
    runtime.post(ToRuntime::Load {
        on: preferences.show_load,
    });
    runtime.post(ToRuntime::CommandLine {
        on: preferences.command_line,
    });
    // Whether the computer is online is watched in wave 4; until then it is.
    runtime.post(ToRuntime::Online { online: true });
    let runtime = Arc::new(Mutex::new(Some(Arc::new(runtime))));
    #[cfg(unix)]
    let stopping = signals::stopping().ok();

    // The runtime's events, heard on the window's thread.
    let (heard_event, heard) = async_channel::unbounded();
    std::thread::Builder::new()
        .name("althar-runtime-events".into())
        .spawn(move || {
            while let Ok(event) = events.recv() {
                if heard_event.send_blocking(event).is_err() {
                    break;
                }
            }
        })
        .expect("a thread for the runtime's events");

    gpui_kit::application().run(move |cx: &mut App| {
        gpui_kit::base::init(cx);
        let shell = Rc::new(Shell {
            runtime,
            connected: Connected::default(),
            workspace: Default::default(),
            window: Default::default(),
        });
        shell.open_window(cx);
        {
            let shell = shell.clone();
            cx.spawn(async move |cx: &mut AsyncApp| {
                while let Ok(event) = heard.recv().await {
                    shell.hear(event, cx);
                }
            })
            .detach();
        }
        #[cfg(unix)]
        if let Some(stopping) = stopping {
            let shell = shell.clone();
            cx.spawn(async move |cx: &mut AsyncApp| {
                if stopping.recv().await.is_ok() {
                    shell.quit(cx).await;
                }
            })
            .detach();
        }
        {
            let shell = shell.clone();
            cx.on_window_closed(move |cx, _| {
                if cx.windows().is_empty() {
                    let shell = shell.clone();
                    cx.spawn(async move |cx: &mut AsyncApp| shell.quit(cx).await)
                        .detach();
                }
            })
            .detach();
        }
    });
}

/// The app's own state: its runtime, the client connected to it, the workspace and the window.
struct Shell {
    /// Shared with what connects to it, and taken as the app quits.
    runtime: Arc<Mutex<Option<Arc<Runtime>>>>,
    connected: Connected,
    workspace: std::cell::RefCell<Option<Rc<Workspace>>>,
    window: std::cell::RefCell<Option<Entity<WindowView>>>,
}

impl Shell {
    fn open_window(self: &Rc<Shell>, cx: &mut App) {
        let bounds = window_size().map(|(width, height)| {
            WindowBounds::Windowed(Bounds::centered(None, size(px(width), px(height)), cx))
        });
        let options = WindowOptions {
            window_bounds: bounds,
            titlebar: Some(TitlebarOptions {
                title: Some(words().kit.chrome.project_tabs.althar.into()),
                ..Default::default()
            }),
            app_id: Some("althar".into()),
            ..Default::default()
        };
        let shell = self.clone();
        let opening = gpui_kit::open_window(options, cx, move |window, cx| {
            window.on_next_frame(|_, _| println!("first frame"));
            let view = cx.new(WindowView::new);
            let runtime = shell.runtime.clone();
            view.update(cx, |view, _| {
                view.on_first_screen(move |_| {
                    if let Some(runtime) = running(&runtime) {
                        runtime.post(ToRuntime::FirstScreen);
                    }
                })
            });
            *shell.window.borrow_mut() = Some(view.clone());
            view
        });
        #[cfg(feature = "test-hooks")]
        cx.spawn(async move |cx: &mut AsyncApp| {
            if let Ok((window, view)) = opening.await {
                cx.update(|cx| hooks::start(window, view, cx));
            }
        })
        .detach();
        #[cfg(not(feature = "test-hooks"))]
        opening.detach();
    }

    fn hear(self: &Rc<Shell>, event: RuntimeEvent, cx: &mut AsyncApp) {
        match event {
            RuntimeEvent::Started { .. } => self.connect(cx),
            RuntimeEvent::Said(said) => match control::hear(&said) {
                Heard::Answer(answer) => self.post(answer),
                Heard::Stopped(stop) => {
                    let (title, why) = match stop {
                        Stop::ProfileInUse { reason } => {
                            (words().kit.screens.profile_in_use.title, reason)
                        }
                        Stop::StoreFailed { reason } => {
                            (words().kit.screens.open_failed.title, reason)
                        }
                    };
                    self.stage(
                        Stage::Stopped {
                            title: title.to_owned(),
                            why: Some(why),
                        },
                        cx,
                    );
                }
                Heard::Stage(_) | Heard::Ready | Heard::Passed => {}
            },
            RuntimeEvent::Exited { code, next, .. } => {
                // Its connection ended with it: the store reads again on the next runtime's.
                self.connected.set(None);
                if next == AfterExit::GiveUp {
                    self.stage(
                        Stage::Stopped {
                            title: words().main.app.runtime.stopped_title.to_owned(),
                            why: Some(words().main.app.runtime.stopped(code.unwrap_or(-1) as f64)),
                        },
                        cx,
                    );
                }
            }
        }
    }

    fn post(&self, message: ToRuntime) {
        if let Some(runtime) = running(&self.runtime) {
            runtime.post(message);
        }
    }

    fn stage(&self, stage: Stage, cx: &mut AsyncApp) {
        if let Some(window) = self.window.borrow().clone() {
            window.update(cx, |window, cx| window.set_stage(stage, cx));
        }
    }

    /// Connects the window to the runtime just started: on a thread of its own, which waits for it to serve; then the
    /// client is the store's, and the store opened on it the first time.
    fn connect(self: &Rc<Shell>, cx: &mut AsyncApp) {
        let Some(runtime) = running(&self.runtime) else {
            return;
        };
        let (said, connected) = async_channel::bounded(1);
        std::thread::Builder::new()
            .name("althar-window-connect".into())
            .spawn(move || {
                let _ = said.send_blocking(open_connection(&runtime));
            })
            .expect("a thread to connect the window");
        let shell = self.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            let client = match connected.recv().await {
                Ok(Ok(client)) => client,
                Ok(Err(error)) => {
                    eprintln!("the window didn't connect to the runtime: {error}");
                    return;
                }
                Err(_) => return,
            };
            shell.connected.set(Some(client));
            if shell.workspace.borrow().is_none() {
                shell.open_store(cx).await;
            }
        })
        .detach();
    }

    async fn open_store(self: &Rc<Shell>, cx: &mut AsyncApp) {
        let runtime = executor::runtime(
            cx.background_executor().clone(),
            cx.foreground_executor().clone(),
        );
        let calls = ContractCalls {
            connected: self.connected.clone(),
        };
        let options = Options {
            // The store kept on disk between launches comes with the kit's SQLite (wave 2).
            kept: None,
            pages: Pages {
                items: Some(ITEMS_PAGE),
                ..Pages::default()
            },
        };
        let driver = Driver::open(workspace_of(calls), runtime, options).await;
        let commands = Commands {
            connected: self.connected.clone(),
            background: cx.background_executor().clone(),
        };
        let workspace = Rc::new(Workspace::new(HERE, driver, commands));
        *self.workspace.borrow_mut() = Some(workspace.clone());
        let live = cx.update(|cx| Live::new(workspace, cx));
        self.stage(Stage::Connected(live), cx);
    }

    /// Stops the runtime as the person quitting does (every session stopped and recorded, 20 seconds at most), off the
    /// window's thread, then quits: GPUI gives what runs as it quits too little time for it.
    async fn quit(self: &Rc<Shell>, cx: &mut AsyncApp) {
        let runtime = self.runtime.lock().ok().and_then(|mut held| held.take());
        self.connected.set(None);
        if let Some(runtime) = runtime {
            let (stopped, waited) = async_channel::bounded(1);
            std::thread::Builder::new()
                .name("althar-runtime-stop".into())
                .spawn(move || {
                    // A window still connecting holds it a moment longer: its connection fails as it stops.
                    let mut runtime = runtime;
                    loop {
                        match Arc::try_unwrap(runtime) {
                            Ok(alone) => {
                                alone.shutdown();
                                break;
                            }
                            Err(shared) => {
                                runtime = shared;
                                std::thread::sleep(std::time::Duration::from_millis(50));
                            }
                        }
                    }
                    let _ = stopped.send_blocking(());
                })
                .expect("a thread to stop the runtime");
            let _ = waited.recv().await;
        }
        cx.update(|cx| cx.quit());
    }
}

/// The runtime, until the app quits.
fn running(runtime: &Mutex<Option<Arc<Runtime>>>) -> Option<Arc<Runtime>> {
    runtime.lock().ok()?.clone()
}

/// The window's connection to the runtime running: opened through the shell, which waits for it to serve, and read on
/// a thread of its own.
fn open_connection(runtime: &Runtime) -> anyhow::Result<Client> {
    let stream = runtime.connect_window()?;
    async_io::block_on(async {
        let (reader, writer) = futures_lite::io::split(async_io::Async::new(stream)?);
        let (connection, driver, _) = Connection::open(reader, writer, Handshake::Trusted)
            .await
            .map_err(|error| anyhow::anyhow!("{}", error.message))?;
        driver.run_on_thread("althar-window-connection")?;
        // The window's own runtime, of its own release: every call it knows is there.
        Ok(Client::unchecked(connection))
    })
}

/// What the person set in the app that the runtime is told as it starts (`desktop.json`): whether the meter reads the
/// computer, and whether the command line reaches the runtime. Both are on unless set off.
struct Preferences {
    show_load: bool,
    command_line: bool,
}

impl Preferences {
    fn read(profile: &Path) -> Preferences {
        let kept: Value = std::fs::read_to_string(profile.join("desktop.json"))
            .ok()
            .and_then(|kept| serde_json::from_str(&kept).ok())
            .unwrap_or(Value::Null);
        let on = |key: &str| kept.get(key).and_then(Value::as_bool).unwrap_or(true);
        Preferences {
            show_load: on("showLoad"),
            command_line: on("commandLine"),
        }
    }
}

/// The languages the system prefers, most preferred first, as `LANGUAGE` and `LANG` say them.
fn system_languages() -> Vec<String> {
    let mut languages = Vec::new();
    if let Ok(listed) = std::env::var("LANGUAGE") {
        languages.extend(
            listed
                .split(':')
                .filter(|one| !one.is_empty())
                .map(str::to_owned),
        );
    }
    for name in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(one) = std::env::var(name)
            && !one.is_empty()
        {
            languages.push(one);
        }
    }
    languages
        .into_iter()
        .map(|one| {
            one.split(['.', '@'])
                .next()
                .unwrap_or_default()
                .replace('_', "-")
        })
        .filter(|one| !one.is_empty() && one != "C" && one != "POSIX")
        .collect()
}

/// The window's size, where `ALTHAR_WINDOW_SIZE` says one (`1280x800`), as the specs and the budget ask.
fn window_size() -> Option<(f32, f32)> {
    let asked = std::env::var("ALTHAR_WINDOW_SIZE").ok()?;
    let (width, height) = asked.split_once('x')?;
    Some((width.trim().parse().ok()?, height.trim().parse().ok()?))
}
