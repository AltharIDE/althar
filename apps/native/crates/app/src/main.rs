//! The native desktop app (docs/plans/native.md): Althar's runtime started and kept as Electron's main keeps it
//! (althar-shell), this computer's workspace connected to it and kept in a store (althar-client, on althar-store), and
//! the window drawn from that store (althar-window).
//!
//! Data flows one way: the runtime's feed comes on the window's connection, read on the connection's own thread
//! (`here`); the store's driver, on the window's thread, moves the store; the store says it moved, the screens on show
//! read their selectors and draw. A press goes back the other way: it shows in the store at once, its command goes on
//! the connection, and the store holds it until the change that names its command arrives.

mod control;
mod elsewhere;
mod executor;
mod here;
#[cfg(feature = "test-hooks")]
mod hooks;
#[cfg(unix)]
mod instance;
mod keys;
mod pages;
mod places;
#[cfg(unix)]
mod signals;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use althar_client::elsewhere::controller::Opening;
use althar_client::{HERE, Workspaces};
use althar_shell::preferences::language::{put_language_in_use, saved_language, system_languages};
use althar_shell::preferences::read_app_preferences;
use althar_shell::quit::{LastClosed, last_closed_does};
use althar_shell::runtime::{Runtime, RuntimeOptions, ToRuntime};
use althar_shell::services::{Services, ServicesOptions};
use althar_window::features::workspaces::connect::{Connect, Method};
use althar_window::features::workspaces::connect_view::ConnectWorkspace;
use althar_window::features::workspaces::manage::Manage;
use althar_window::features::workspaces::manage_view::ManageWorkspaces;
use althar_window::navigation::{At, Place};
use althar_window::state::{self, Saved};
use althar_window::views::{Ask, Frame, WindowView};
use althar_words::words;
use gpui_kit::{
    AnyWindowHandle, App, AppContext, AsyncApp, Bounds, Entity, TitlebarOptions, WindowBounds,
    WindowOptions, px, size,
};

use elsewhere::Elsewhere;
use here::Here;
use places::Places;

fn main() {
    let started = Instant::now();
    let places = Places::here();
    // One Althar for each profile: a second launch hands its arguments to the first, which comes forward, and goes.
    #[cfg(unix)]
    let launches = match instance::claim(
        &places.window,
        &std::env::args().skip(1).collect::<Vec<_>>(),
    ) {
        Ok(instance::Claimed::First(launches)) => Some(launches),
        Ok(instance::Claimed::Second) => return,
        Err(error) => {
            eprintln!("Althar can't tell whether it is open already, and opens: {error}");
            None
        }
    };
    let locale = language(&places);
    let preferences = read_app_preferences(&places.profile);
    // What Electron's main starts before its runtime: main.log, crash reports, usage data, attention, updates and Report
    // a problem (`althar_shell::services`).
    let services = Services::start(ServicesOptions::here(
        started,
        env!("CARGO_PKG_VERSION"),
        Arc::new(|| Places::here().profile),
        places.logs.clone(),
        places.window.clone(),
        cfg!(feature = "test-hooks"),
    ));
    // Read again for each launch, as Electron's main reads the folder chosen for tasks again each time it starts one.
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
            // The runtime's words are in the window's language.
            locale: locale.to_owned(),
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
    let runtime = Arc::new(runtime);
    // Its secrets sealed with the keyring, and whether the computer is online watched and told.
    services.serve(runtime.clone());
    #[cfg(unix)]
    let stopping = signals::stopping().ok();

    // The runtime's events, heard on the window's thread.
    let (heard_event, heard) = async_channel::unbounded();
    let hearing = services.clone();
    std::thread::Builder::new()
        .name("althar-runtime-events".into())
        .spawn(move || {
            while let Ok(event) = events.recv() {
                // The services hear it first, off the window's thread: seals, usage, crashes, attention.
                hearing.heard(&event);
                if heard_event.send_blocking(event).is_err() {
                    break;
                }
            }
        })
        .expect("a thread for the runtime's events");

    let window_folder = places.window.clone();
    let profile = places.profile.clone();
    gpui_kit::application().run(move |cx: &mut App| {
        gpui_kit::base::init(cx);
        althar_window::views::init(cx);
        let workspaces = Workspaces::new();
        let stores = executor::runtime(
            cx.background_executor().clone(),
            cx.foreground_executor().clone(),
        );
        let (elsewhere, openings) = Elsewhere::new(
            &profile,
            &window_folder,
            workspaces.clone(),
            stores,
            services.clone(),
        );
        let shell = Rc::new(Shell {
            here: Here::new(runtime, workspaces.clone()),
            workspaces,
            elsewhere,
            window: RefCell::new(None),
            frame: RefCell::new(None),
            quitting: Cell::new(false),
            keeping_on: preferences.keep_working_on_close,
            services,
            saved: state::open(&window_folder).saved,
        });
        shell.open_window(cx);
        {
            // A workspace opened, as the person asked: its window shown in the place of the one shown.
            let shell = shell.clone();
            cx.spawn(async move |cx: &mut AsyncApp| {
                while let Ok(opening) = openings.recv().await {
                    cx.update(|cx| shell.opened(opening, cx));
                }
            })
            .detach();
        }
        {
            let shell = shell.clone();
            cx.spawn(async move |cx: &mut AsyncApp| {
                while let Ok(event) = heard.recv().await {
                    cx.update(|cx| shell.here.hear(event, cx));
                }
            })
            .detach();
        }
        #[cfg(unix)]
        if let Some(stopping) = stopping {
            let shell = shell.clone();
            cx.spawn(async move |cx: &mut AsyncApp| {
                while stopping.recv().await.is_ok() {
                    cx.update(|cx| shell.quit(cx));
                }
            })
            .detach();
        }
        #[cfg(unix)]
        if let Some(launches) = launches {
            let shell = shell.clone();
            cx.spawn(async move |cx: &mut AsyncApp| {
                while let Ok(arguments) = launches.recv().await {
                    cx.update(|cx| shell.launched_again(arguments, cx));
                }
            })
            .detach();
        }
        {
            let shell = shell.clone();
            cx.on_window_closed(move |cx, _| shell.closed(cx)).detach();
        }
    });
}

/// The app's own state: the workspaces, this computer's among them and those elsewhere, and the window.
pub(crate) struct Shell {
    here: Rc<Here>,
    workspaces: Rc<Workspaces>,
    pub(crate) elsewhere: Rc<Elsewhere>,
    window: RefCell<Option<(AnyWindowHandle, Entity<WindowView>)>>,
    /// What the OS window holds: a window for each workspace it has shown.
    pub(crate) frame: RefCell<Option<Entity<Frame>>>,
    /// Quitting: the runtime is stopping, and the app quits once it has.
    quitting: Cell<bool>,
    /// The person chose to keep Althar working with its windows closed (`keepWorkingOnClose`).
    keeping_on: bool,
    services: Arc<Services>,
    /// What the window keeps of its own (its tabs, drafts, folds, widths), in the window folder: moved from Electron's
    /// profile on the first launch (`althar_window::state`).
    saved: Saved,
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
        if !cx.has_global::<pages::Pages>() {
            pages::set_up(&Places::here().profile, cx);
        }
        let shell = self.clone();
        let opening = gpui_kit::open_window(options, cx, move |window, cx| {
            window.on_next_frame(|_, _| println!("first frame"));
            let workspaces = shell.workspaces.clone();
            let saved = shell.saved.clone();
            let view = cx.new(|cx| WindowView::new(workspaces, saved, cx));
            let services = shell.services.clone();
            let asked = shell.clone();
            view.update(cx, |view, _| {
                // The runtime's background work and the first look for updates wait for it.
                view.on_first_screen(move |_| services.first_screen());
                view.on_workspaces_menu(asked.workspaces_menu());
                view.on_ask(move |ask, cx| asked.ask(ask, cx));
            });
            // The OS window draws the window shown among those it holds: a workspace's window parked behind another
            // stays alive in it, as GPUI can't hide or move an OS window once open.
            cx.new(|_| Frame::new(HERE, view))
        });
        let shell = self.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            if let Ok((window, frame)) = opening.await {
                let view = cx.update(|cx| frame.read(cx).shown().clone());
                *shell.window.borrow_mut() = Some((window, view.clone()));
                *shell.frame.borrow_mut() = Some(frame);
                cx.update(|cx| pages::show_beside(view.clone(), cx));
                #[cfg(feature = "test-hooks")]
                cx.update(|cx| hooks::start(window, shell.clone(), cx));
                #[cfg(not(feature = "test-hooks"))]
                let _ = cx;
            }
        })
        .detach();
    }

    /// What the person asks of a workspace that couldn't open.
    fn ask(&self, ask: Ask, cx: &mut App) {
        match ask {
            Ask::TryAgain(workspace) if workspace == HERE => self.here.try_again(cx),
            Ask::ShowBackup(workspace) if workspace == HERE => self.here.show_backup(),
            // A workspace elsewhere: Try again and Reconnect connect it again, as the person asks.
            Ask::TryAgain(workspace) => self.elsewhere.reconnect(&workspace),
            Ask::ShowBackup(_) => {}
            // Back to this computer's window, which a workspace elsewhere took the place of.
            Ask::GoBack(_) => {
                if let Some(frame) = self.frame.borrow().clone() {
                    frame.update(cx, |frame, cx| {
                        frame.show(HERE, cx);
                    });
                }
            }
        }
    }

    /// How a workspace's connection stands, as the window shows it.
    #[cfg(feature = "test-hooks")]
    pub(crate) fn elsewhere_standing(&self, id: &str) -> Option<String> {
        self.workspaces
            .standing(id)
            .map(|standing| format!("{standing:?}"))
    }

    /// Shows Manage workspaces over the window on show, for its workspace, or takes it away.
    pub(crate) fn manage(self: &Rc<Shell>, open: bool, cx: &mut App) {
        let Some(frame) = self.frame.borrow().clone() else {
            return;
        };
        if !open {
            frame.update(cx, |frame, cx| frame.show_over(None, cx));
            return;
        }
        let shown = frame.read(cx).shown_id().to_owned();
        let Some(owner) = self.elsewhere.owner_of(&shown) else {
            return;
        };
        self.report_projects(cx);
        let host = Rc::new(elsewhere::AppWorkspaces {
            elsewhere: self.elsewhere.clone(),
            owner,
        });
        let now = Rc::new(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| since.as_millis() as i64)
        });
        let model = Manage::new(host.clone(), now);
        let shell = self.clone();
        let connecting = self.clone();
        let view = cx.new(|_| {
            ManageWorkspaces::new(model, move |_, cx| shell.manage(false, cx))
                .on_connect(move |_, cx| connecting.connect_dialog(cx))
                .on_edit(host)
        });
        frame.update(cx, |frame, cx| frame.show_over(Some(view.into()), cx));
    }

    /// What makes the workspaces' menu at the end of a window's bar, for the workspace it is on (`HERE`, or a saved
    /// one's id): what the app knows of every workspace, and what its items do.
    fn workspaces_menu(
        self: &Rc<Shell>,
    ) -> impl Fn(
        &str,
        &App,
    ) -> Option<althar_window::features::workspaces::menu_view::WorkspacesMenu>
    + 'static {
        use althar_window::features::workspaces::manage::WorkspacesHost as _;
        let shell = self.clone();
        move |id, _| {
            let owner = shell.elsewhere.owner_of(id)?;
            let host = Rc::new(elsewhere::AppWorkspaces {
                elsewhere: shell.elsewhere.clone(),
                owner,
            });
            let state = host.here();
            let remote = (id != HERE)
                .then(|| {
                    shell
                        .elsewhere
                        .controller()
                        .list()
                        .ok()?
                        .into_iter()
                        .find(|one| one.id == id)
                })
                .flatten();
            let coming_back = state.as_ref().is_some_and(|state| {
                state.connection == althar_client::elsewhere::model::ConnectionState::Connecting
            });
            let dropped = state
                .filter(|state| {
                    state.connection
                        == althar_client::elsewhere::model::ConnectionState::Disconnected
                })
                .map(|state| state.problem);
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| since.as_millis() as i64);
            let (going, reconnecting, connecting, managing) =
                (host.clone(), shell.clone(), shell.clone(), shell.clone());
            let window = id.to_owned();
            Some(
                althar_window::features::workspaces::menu_view::WorkspacesMenu {
                    remote,
                    dropped,
                    connecting: coming_back,
                    overview: host.overview(),
                    now,
                    go: Rc::new(move |id, _, _| going.open(id, None)),
                    reconnect: Rc::new(move |_, _| reconnecting.elsewhere.reconnect(&window)),
                    connect: Rc::new(move |_, cx| connecting.connect_dialog(cx)),
                    manage: Rc::new(move |_, cx| managing.manage(true, cx)),
                },
            )
        }
    }

    /// Shows Connect a workspace over the window on show, for its workspace.
    pub(crate) fn connect_dialog(self: &Rc<Shell>, cx: &mut App) {
        let Some(frame) = self.frame.borrow().clone() else {
            return;
        };
        let shown = frame.read(cx).shown_id().to_owned();
        let Some(owner) = self.elsewhere.owner_of(&shown) else {
            return;
        };
        let host = Rc::new(elsewhere::AppWorkspaces {
            elsewhere: self.elsewhere.clone(),
            owner,
        });
        let model = Connect::new(host, Method::Ssh);
        let shell = self.clone();
        let view = cx.new(|_| ConnectWorkspace::new(model, move |_, cx| shell.manage(false, cx)));
        frame.update(cx, |frame, cx| frame.show_over(Some(view.into()), cx));
    }

    /// What each window held reads on its workspace, told as Manage workspaces opens, so it draws each workspace by
    /// its projects (`WorkspaceReport`: the renderer told it as they changed). What waits on the person in each isn't
    /// counted here yet.
    fn report_projects(&self, cx: &App) {
        let Some(frame) = self.frame.borrow().clone() else {
            return;
        };
        let frame = frame.read(cx);
        for id in frame.ids() {
            let (Some(owner), Some(window)) = (self.elsewhere.owner_of(&id), frame.window(&id))
            else {
                continue;
            };
            let Some(projects) = window.read(cx).projects_of(&id, cx) else {
                continue;
            };
            // Only this computer's projects say where their code is: another workspace's are cloned there already.
            let reads = (id == HERE)
                .then(|| {
                    let window = window.read(cx);
                    window
                        .live()
                        .map(|live| live.read(cx).workspace().reads().clone())
                })
                .flatten();
            let told: Vec<serde_json::Value> = projects
                .iter()
                .map(|project| {
                    let mut told = serde_json::json!({
                        "id": project.id,
                        "name": project.name,
                        "ink": project.ink,
                        "working": project.working.0.max(0.0) as u64,
                        "yours": 0,
                    });
                    if let Some(reads) = &reads {
                        // As read so far, and read for the next time it's told.
                        let read = althar_client::reads::keys::repositories(&project.id);
                        reads.read_ahead(&read);
                        let remotes = reads
                            .get::<Vec<althar_contract::ProjectRepository>>(&read.key)
                            .map(|repositories| {
                                althar_window::features::workspaces::report::remotes_of(
                                    &repositories,
                                )
                            })
                            .unwrap_or_default();
                        told["remotes"] = serde_json::json!(remotes);
                    }
                    told
                })
                .collect();
            if let Err(why) = self
                .elsewhere
                .controller()
                .report(owner, &serde_json::json!(told))
            {
                eprintln!("a window's projects weren't told: {why}");
            }
        }
    }

    /// The window on show in the OS window.
    pub(crate) fn shown(&self, cx: &App) -> Option<(String, Entity<WindowView>)> {
        let frame = self.frame.borrow().clone()?;
        let frame = frame.read(cx);
        Some((frame.shown_id().to_owned(), frame.shown().clone()))
    }

    /// A workspace opened, as the person asked (Electron's `openWorkspace`): its window shown in the place of the one
    /// shown, made the first time, on Home or the project asked for.
    fn opened(self: &Rc<Shell>, opening: Opening, cx: &mut App) {
        let Some(frame) = self.frame.borrow().clone() else {
            return;
        };
        let id = elsewhere::id_of(&opening);
        if frame.read(cx).window(&id).is_none() {
            if let Err(why) = self.elsewhere.made(&id, opening.workspace.clone()) {
                eprintln!("a workspace's window couldn't follow it: {why}");
                return;
            }
            let workspaces = self.workspaces.clone();
            let saved = self.saved.clone();
            let view = cx.new(|cx| WindowView::new(workspaces, saved, cx));
            let asked = self.clone();
            let home = Place::on(id.clone(), At::Home { chat: None });
            let elsewhere = self.elsewhere.clone();
            view.update(cx, |view, cx| {
                view.on_workspaces_menu(asked.workspaces_menu());
                view.on_ask(move |ask, cx| asked.ask(ask, cx));
                view.on_elsewhere(move |id| {
                    elsewhere
                        .controller()
                        .list()
                        .ok()?
                        .into_iter()
                        .find(|one| one.id == id)
                });
                view.go(home, cx);
            });
            frame.update(cx, |frame, cx| frame.park(id.clone(), view, cx));
        }
        frame.update(cx, |frame, cx| {
            frame.show(&id, cx);
        });
        if let Some(project_id) = opening.project_id
            && let Some((_, view)) = self.shown(cx)
        {
            let place = Place::on(
                id,
                At::Project {
                    project_id,
                    search: Default::default(),
                },
            );
            view.update(cx, |view, cx| view.go(place, cx));
        }
    }

    /// Althar was opened again while open: its window comes forward, opened again where it was closed. A link it was
    /// opened with goes where it names once links are heard (wave 4).
    fn launched_again(self: &Rc<Shell>, _arguments: Vec<String>, cx: &mut App) {
        if self.quitting.get() {
            return;
        }
        let window = self.window.borrow().as_ref().map(|(window, _)| *window);
        let shown = window.is_some_and(|window| {
            window
                .update(cx, |_, window, _| window.activate_window())
                .is_ok()
        });
        if !shown {
            self.open_window(cx);
        }
        cx.activate(true);
    }

    /// A window closed: the last one does as closing it does in Electron's main (`lastClosedDoes`). Off a Mac it quits,
    /// unless the person keeps Althar working in the background, or, once the edge is drawn, it stays in the tray
    /// (wave 4). Quitting asks first while work runs once Quit's question is drawn (`althar_shell::quit`).
    fn closed(self: &Rc<Shell>, cx: &mut App) {
        if !cx.windows().is_empty() || self.quitting.get() {
            return;
        }
        *self.window.borrow_mut() = None;
        let tray = false;
        match last_closed_does(cfg!(target_os = "macos"), tray, self.keeping_on) {
            LastClosed::Quit => self.quit(cx),
            LastClosed::Stay | LastClosed::Tray => {}
        }
    }

    /// Stops the runtime as the person quitting does (every session stopped and recorded, 20 seconds at most), off the
    /// window's thread, then quits: GPUI gives what runs as it quits too little time for it. Asked again meanwhile, it
    /// waits for the first, which quits once the runtime has stopped. Nothing connecting holds the runtime: it stops
    /// wherever it is shared.
    fn quit(self: &Rc<Shell>, cx: &mut App) {
        if self.quitting.replace(true) {
            return;
        }
        self.here.close();
        self.elsewhere.close();
        let runtime = self.here.runtime().clone();
        let (stopped, waited) = async_channel::bounded(1);
        let services = self.services.clone();
        let stopping = std::thread::Builder::new()
            .name("althar-runtime-stop".into())
            .spawn(move || {
                // Stopped as the services hear it as quitting; then what they send goes, and an update installs.
                services.quit(|| {
                    runtime.stop();
                });
                let _ = stopped.send_blocking(());
            });
        if stopping.is_err() {
            // No thread to stop it on: it stops here, as the app quits.
            self.here.runtime().stop();
            cx.quit();
            return;
        }
        cx.spawn(async move |cx: &mut AsyncApp| {
            let _ = waited.recv().await;
            cx.update(|cx| cx.quit());
        })
        .detach();
    }
}

/// The language Althar's words are in, put in use before anything says a word: the person's setting in desktop.json,
/// else the first of the system's languages there are words for (`althar_shell::preferences::language`). A build with
/// the tests' hooks takes `ALTHAR_LOCALE` before the setting, as Electron's does; the native words have no
/// pseudo-locale, so one asked for is the system's.
fn language(places: &Places) -> &'static str {
    let setting = saved_language(&places.profile);
    #[cfg(feature = "test-hooks")]
    let setting = std::env::var("ALTHAR_LOCALE")
        .ok()
        .filter(|asked| !asked.is_empty())
        .unwrap_or(setting);
    let system = system_languages(&|name| std::env::var(name).ok());
    put_language_in_use(
        &setting,
        &system.iter().map(String::as_str).collect::<Vec<_>>(),
    )
}

/// The window's size, where `ALTHAR_WINDOW_SIZE` says one (`1280x800`), as the specs and the budget ask.
fn window_size() -> Option<(f32, f32)> {
    let asked = std::env::var("ALTHAR_WINDOW_SIZE").ok()?;
    let (width, height) = asked.split_once('x')?;
    Some((width.trim().parse().ok()?, height.trim().parse().ok()?))
}
