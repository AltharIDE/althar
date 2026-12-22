//! The native desktop app (docs/plans/native.md): Althar's runtime started and kept as Electron's main keeps it
//! (althar-shell), this computer's workspace connected to it and kept in a store (althar-client, on althar-store), and
//! the window drawn from that store (althar-window).
//!
//! Data flows one way: the runtime's feed comes on the window's connection, read on the connection's own thread
//! (`here`); the store's driver, on the window's thread, moves the store; the store says it moved, the screens on show
//! read their selectors and draw. A press goes back the other way: it shows in the store at once, its command goes on
//! the connection, and the store holds it until the change that names its command arrives.
//!
//! The same app on Linux, macOS and Windows. What Windows lacks is said where it is: the driver's socket (`hooks`, which
//! speaks on stdin there).

// On Windows Althar has no console, as Electron's app has none: started from the desktop, a console program would open
// one beside its window. What it prints still goes to the pipes a test starts it with.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod chrome;
mod computer;
mod control;
mod conversation;
#[cfg(feature = "test-hooks")]
mod cpu;
mod dictation;
mod dock;
mod edge;
mod editors_elsewhere;
mod elsewhere;
mod executor;
mod heard;
mod here;
#[cfg(feature = "test-hooks")]
mod hooks;
mod hotkey;
mod instance;
mod island;
mod keys;
mod menus;
mod page_comments;
mod page_runs;
mod pages;
mod picture;
mod pictures;
mod places;
mod quitting;
mod save_picture;
mod setups;
mod signals;
mod task_folders;
mod tools_here;
mod tray;
mod tunnels;
mod updating;
mod window_host;
mod workers;
mod workspace_updates;
mod zoom;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use althar_client::elsewhere::controller::Opening;
use althar_client::{HERE, Workspaces};
use althar_shell::links::{
    DRAFT_LINK_TEXT, DraftLink, HeldLinks, LinkApp, LinkDoes, Refusal, link_among,
};
use althar_shell::places::pictures::Store;
use althar_shell::places::task_folders::Starts;
use althar_shell::preferences::Appearance;
use althar_shell::preferences::flags::HeldFlags;
use althar_shell::preferences::language::{put_language_in_use, saved_language, system_languages};
use althar_shell::preferences::read_app_preferences;
use althar_shell::quit::{LastClosed, QuitAnswer, QuitTesting, Quitting, last_closed_does};
use althar_shell::runtime::{Runtime, RuntimeOptions, ToRuntime};
use althar_shell::services::{Services, ServicesOptions, packaged};
use althar_shell::windows::scheme::{Scheme, kept_scheme_in};
use althar_shell::windows::{OPENS_AT, SMALLEST};
use althar_window::features::report::words::About;
use althar_window::features::tabs::link_drafts::{Drafted, Unread};
use althar_window::features::workspaces::behind_view::set_update_hosts;
use althar_window::features::workspaces::connect::Connect;
use althar_window::features::workspaces::connect_view::ConnectWorkspace;
use althar_window::features::workspaces::experimental::Experimental;
use althar_window::features::workspaces::manage::Manage;
use althar_window::features::workspaces::manage_view::ManageWorkspaces;
use althar_window::features::workspaces::updating::UpdateHost;
use althar_window::host::Hosted;
use althar_window::navigation::place::{At, Place};
use althar_window::shared::code::open_in::WorkspaceEditors;
use althar_window::shared::code::view::set_editors_elsewhere;
use althar_window::shared::composer::drafts::Drafts;
use althar_window::state::{self, Saved};
use althar_window::views::{Ask, Frame, WindowView};
use althar_words::words;
use futures_lite::future::{BoxedLocal, FutureExt as _};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, AsyncApp, Bounds, Entity, WindowBounds, WindowOptions, px,
    size,
};

use edge::{Edge, EdgeDoes};
use elsewhere::Elsewhere;
use heard::{Told, WindowHooks};
use here::Here;
use menus::MenuDoes;
use places::Places;
use quitting::{AppQuit, QuitTold};
use updating::UpdateAsk;

fn main() {
    let started = Instant::now();
    let places = Places::here();
    // One Althar for each profile: a second launch hands its arguments to the first, which comes forward, and goes.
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
    // How the desktop dresses a window, read while the rest starts.
    let chrome = chrome::Chrome::start(&places.profile);
    let preferences = read_app_preferences(&places.profile);
    // What Electron's main starts before its runtime: main.log, crash reports, usage data, attention, updates and Report
    // a problem (`althar_shell::services`).
    // What the services need of the window: what is in front, a notification clicked, what waits.
    let (told, telling) = async_channel::unbounded();
    let window_hooks = Arc::new(WindowHooks::new(told, places.profile.clone()));
    // An update that changes how it stands is drawn as it does.
    let (update_changed, update_changes) = async_channel::unbounded();
    let online_changed = update_changed.clone();
    let services = Services::start(ServicesOptions {
        hooks: Some(window_hooks.clone()),
        update_changed: Some(Arc::new(move |_| {
            let _ = update_changed.try_send(());
        })),
        online_changed: Some(Arc::new(move || {
            let _ = online_changed.try_send(());
        })),
        ..ServicesOptions::here(
            started,
            althar_shell::VERSION,
            Arc::new(|| Places::here().profile),
            places.logs.clone(),
            places.window.clone(),
            cfg!(feature = "test-hooks"),
        )
    });
    // Links to Althar (`althar://`), held until the window is open: the one it started on, a second launch's, and on a
    // Mac those the system hands over (as it may before the app is ready).
    let argv = std::env::args().collect::<Vec<_>>();
    let links = Rc::new(RefCell::new(HeldLinks::new(
        SystemLinks,
        &argv,
        althar_shell::attention::notify::platform(),
    )));
    // Off in a packaged app, always, and in the tests that run it as one.
    let as_packaged = cfg!(feature = "test-hooks")
        && std::env::var("ALTHAR_AS_PACKAGED").is_ok_and(|asked| asked == "1");
    let flags = Arc::new(HeldFlags::read(
        cfg!(any(feature = "test-hooks", debug_assertions)) && !packaged() && !as_packaged,
        || Places::here().profile,
    ));
    let accounts = flags.clone();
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
            app_version: althar_shell::VERSION.to_owned(),
            // The runtime's words are in the window's language.
            locale: locale.to_owned(),
            // The person's Althar account, behind its feature flag.
            accounts: accounts.now().accounts,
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
    // Closing the last window does what the shell decides (`Shell::closed`: the tray, keeping on, or quitting once the
    // runtime has stopped), never GPUI's own quitting off a Mac.
    let application = gpui_kit::application().with_quit_mode(gpui_kit::QuitMode::Explicit);
    // Quitting as Electron's main quits (althar_shell::quit): it asks while work runs, says once that Althar went to
    // the tray, and keeps the person's choice; what it asks of the window comes on `quit_telling`.
    let in_reach = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (quit_told, quit_telling) = async_channel::unbounded();
    let app_quit = Arc::new(AppQuit::new(
        services.clone(),
        runtime.clone(),
        in_reach.clone(),
        quit_told,
    ));
    let quit_testing = QuitTesting::from_env(cfg!(feature = "test-hooks"));
    let quit_state = Quitting::new(
        app_quit.clone(),
        services.preferences().clone(),
        services.log().clone(),
        quit_testing,
    );
    let (opened_url, opened_urls) = async_channel::unbounded::<String>();
    application.on_open_urls(move |urls| {
        for url in urls {
            let _ = opened_url.send_blocking(url);
        }
    });
    // A click on the Dock's icon with no window open opens one, as Electron's `activate` does (a Mac only).
    let (reopened, reopens) = async_channel::unbounded::<()>();
    application.on_reopen(move |_| {
        let _ = reopened.try_send(());
    });
    application.run(move |cx: &mut App| {
        // Asked before anything else, as a Mac says it in the event being heard now.
        let background = packaged() && althar_shell::preferences::login::opened_at_login(&argv);
        gpui_kit::base::init(cx);
        // By which Windows keeps Althar's windows and its Start menu entry one in the taskbar.
        cx.set_app_identity(althar_shell::APP_ID, "Althar");
        althar_window::views::init(cx);
        let workspaces = Workspaces::new();
        let opened = state::open(&window_folder);
        let stores = executor::runtime(
            cx.background_executor().clone(),
            cx.foreground_executor().clone(),
        );
        let (elsewhere, openings) = Elsewhere::new(
            &profile,
            &window_folder,
            workspaces.clone(),
            stores.clone(),
            services.clone(),
            flags.clone(),
            cx,
        );
        // Light or dark from the first frame, as Settings › Appearance says.
        let chosen = match services.preferences().now().appearance {
            Appearance::Light => "light",
            Appearance::Dark => "dark",
            Appearance::System => "system",
        };
        window_host::show_appearance(chosen, cx);
        // On Linux the desktop says it a moment later: as it last said meanwhile, so the window never opens light on a
        // dark desktop.
        if cfg!(target_os = "linux")
            && chosen == "system"
            && let Some(scheme) = kept_scheme_in(&profile).read()
        {
            window_host::show_scheme(scheme, cx);
        }
        let kept = Places::here();
        let data = window_host::DataPlaces {
            profile: kept.profile,
            logs: kept.logs,
        };
        let task_root = Starts {
            home: kept.home,
            env: kept.told_worktrees,
            sandboxed: std::env::var_os("FLATPAK_ID").is_some(),
            fallback: kept.worktrees,
            chosen: kept.chosen_worktrees,
        };
        // The pictures the window draws, by addresses of Althar's own.
        let sent = pictures::Sent::default();
        let store = Store::new(data.profile.join("artifacts"));
        pictures::serve(sent.clone(), store, workspaces.clone(), cx);
        let (update_asks, update_asked) = async_channel::unbounded();
        let told_edge = window_host::ToldEdge::default();
        let relays = elsewhere.clone();
        let host: Hosted = Rc::new(window_host::AppHost::new(
            services.clone(),
            data,
            sent,
            window_host::Reaches {
                flags,
                runtime: runtime.clone(),
                updates: update_asks,
                update_changes,
                relays_off: Rc::new(move || relays.connections.relays_off()),
            },
            task_root,
            told_edge.clone(),
            cx,
        ));
        cx.set_global(chrome.double_click());
        let shell = Rc::new(Shell {
            chrome,
            here: Here::new(runtime, workspaces.clone()),
            workspaces,
            elsewhere,
            window: RefCell::new(None),
            frame: RefCell::new(None),
            opening: Cell::new(false),
            quitting: Cell::new(false),
            services,
            quit_state,
            app_quit,
            quit_testing,
            waiting_ask: RefCell::new(None),
            waiting: RefCell::default(),
            zoom: Rc::new(Cell::new(zoom::kept(&opened.saved))),
            stores,
            connecting: Cell::new(false),
            saved: opened.saved,
            written: opened.written,
            edge: RefCell::new(None),
            links,
            window_hooks,
            _hotkey: RefCell::new(None),
            host,
        });
        menus::install(packaged(), !packaged(), Rc::new(Act(shell.clone())), cx);
        let edge = Edge::start(Rc::new(Act(shell.clone())), in_reach, cx);
        let _ = told_edge.set(Rc::downgrade(&edge));
        *shell.edge.borrow_mut() = Some(edge);
        {
            let shell = shell.clone();
            cx.spawn(async move |cx: &mut AsyncApp| {
                while let Ok(told) = quit_telling.recv().await {
                    cx.update(|cx| shell.quit_told(told, cx));
                }
            })
            .detach();
        }
        {
            let shell = shell.clone();
            cx.spawn(async move |cx: &mut AsyncApp| {
                while let Ok(asked) = update_asked.recv().await {
                    cx.update(|cx| match asked {
                        UpdateAsk::Check(done) => shell.check_for_updates(Some(done), cx),
                        UpdateAsk::Restart(done) => shell.restart_into_update(Some(done), cx),
                    });
                }
            })
            .detach();
        }
        shell.follow_chrome(cx);
        shell.hold_stop_key(cx);
        shell.show_dock_icon(cx);
        // Opened by the system at login, Althar starts in the background with no window: the runtime and its
        // automations run, and a window opens as the person asks (Electron's `startedAtLogin`).
        if background {
            shell.services.launch().first_screen();
            let held = shell.links.borrow_mut().windows_open();
            for does in held {
                shell.link_does(does, cx);
            }
        } else {
            shell.open_window(cx);
        }
        {
            let shell = shell.clone();
            cx.spawn(async move |cx: &mut AsyncApp| {
                while let Ok(told) = telling.recv().await {
                    cx.update(|cx| shell.told(told, cx));
                }
            })
            .detach();
        }
        {
            let shell = shell.clone();
            cx.spawn(async move |cx: &mut AsyncApp| {
                while reopens.recv().await.is_ok() {
                    cx.update(|cx| {
                        if shell.window.borrow().is_none() && !shell.quitting.get() {
                            shell.open_window(cx);
                        }
                    });
                }
            })
            .detach();
        }
        {
            let shell = shell.clone();
            cx.spawn(async move |cx: &mut AsyncApp| {
                while let Ok(url) = opened_urls.recv().await {
                    cx.update(|cx| shell.linked(Some(&url), cx));
                }
            })
            .detach();
        }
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
        if let Some(stopping) = stopping {
            let shell = shell.clone();
            cx.spawn(async move |cx: &mut AsyncApp| {
                while let Ok(asked) = stopping.recv().await {
                    if asked == signals::Asked::SessionEnds {
                        shell.services.updates().session_ends();
                    }
                    cx.update(|cx| shell.quit(cx));
                }
            })
            .detach();
        }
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
    /// How the desktop dresses a window.
    chrome: chrome::Chrome,
    here: Rc<Here>,
    workspaces: Rc<Workspaces>,
    pub(crate) elsewhere: Rc<Elsewhere>,
    window: RefCell<Option<(AnyWindowHandle, Entity<WindowView>)>>,
    /// What the OS window holds: a window for each workspace it has shown.
    pub(crate) frame: RefCell<Option<Entity<Frame>>>,
    /// A window is being opened, and isn't Althar's yet.
    opening: Cell<bool>,
    /// Quitting: the runtime is stopping, and the app quits once it has.
    quitting: Cell<bool>,
    services: Arc<Services>,
    /// Quitting, as the shell decides it.
    quit_state: Quitting,
    app_quit: Arc<AppQuit>,
    quit_testing: QuitTesting,
    /// The zoom every window is drawn at, 1 being 100%.
    zoom: Rc<Cell<f32>>,
    /// Quit's question, waiting for the window it is asked in to open.
    waiting_ask: RefCell<Option<WaitingAsk>>,
    /// What waits for the window being opened, in the order it was asked: a thread, a link's draft, a report.
    waiting: RefCell<Vec<WaitsForWindow>>,
    /// Connect a workspace is open: a setup under way is said there.
    connecting: Cell<bool>,
    /// What the window's stores run on.
    stores: althar_store::sync::Runtime,
    /// What the window keeps of its own (its tabs, drafts, folds, widths), in the window folder: moved from Electron's
    /// profile on the first launch (`althar_window::state`).
    saved: Saved,
    /// Waits for what `saved` was told to be on the disk, as the app quits.
    written: state::Written,
    /// Where Althar shows while the person is in another app: its mark in the tray, and its sheet.
    edge: RefCell<Option<Rc<Edge>>>,
    /// Links to Althar, held until the window is open.
    links: Rc<RefCell<HeldLinks<SystemLinks>>>,
    /// What the services read of the window, kept as the window's thread says it.
    window_hooks: Arc<WindowHooks>,
    /// Cmd/Ctrl+Shift+Esc, held from anywhere on the computer.
    _hotkey: RefCell<Option<hotkey::Held>>,
    /// What the window asks of the app itself: folders, preferences, pages.
    host: Hosted,
}

/// What the system says of `althar://` links. A Mac's Info.plist and Linux's desktop files name the scheme as they are
/// installed; on Windows a packaged Althar names itself the opener as it starts, in the person's registry classes
/// (`althar_shell::links::RegistryLinks`), as Electron's does for an install from before its installer named it.
struct SystemLinks;

impl LinkApp for SystemLinks {
    fn is_packaged(&self) -> bool {
        packaged()
    }
    #[cfg(windows)]
    fn is_default_protocol_client(&self, protocol: &str) -> bool {
        althar_shell::links::RegistryLinks {
            packaged: packaged(),
        }
        .is_default_protocol_client(protocol)
    }
    #[cfg(windows)]
    fn set_as_default_protocol_client(&self, protocol: &str) -> bool {
        althar_shell::links::RegistryLinks {
            packaged: packaged(),
        }
        .set_as_default_protocol_client(protocol)
    }
    // Asked only of a packaged app on Windows (`claims_scheme`).
    #[cfg(not(windows))]
    fn is_default_protocol_client(&self, _protocol: &str) -> bool {
        true
    }
    #[cfg(not(windows))]
    fn set_as_default_protocol_client(&self, _protocol: &str) -> bool {
        false
    }
}

/// What is done once there is a window to do it in.
type WaitsForWindow = Box<dyn FnOnce(&Rc<Shell>, &mut App)>;

/// The shell, as the menus and the edge reach it.
struct Act(Rc<Shell>);

impl MenuDoes for Act {
    fn quit(&self, cx: &mut App) {
        self.0.ask_quit(cx);
    }
    fn check_for_updates(&self, cx: &mut App) {
        self.0.check_for_updates(None, cx);
    }
    fn report(&self, cx: &mut App) {
        // Only this computer's window reports a problem: it takes its place back where it is parked.
        self.0.in_window(HERE, cx, |view, cx| {
            view.read(cx).report(About::Asked, cx);
        });
    }
    fn workspaces(&self, cx: &mut App) {
        self.0.show_workspaces(cx);
    }
    fn zoom(&self, change: zoom::Zoom, cx: &mut App) {
        let shell = &self.0;
        shell.zoom.set(zoom::zoomed(shell.zoom.get(), change));
        zoom::keep(&shell.saved, shell.zoom.get());
        let window = shell.window.borrow().as_ref().map(|(window, _)| *window);
        if let Some(window) = window {
            let _ = window.update(cx, |_, window, _| window.refresh());
        }
    }
    fn in_front(&self, cx: &App) -> Option<AnyWindowHandle> {
        cx.active_window()
            .or_else(|| self.0.window.borrow().as_ref().map(|(window, _)| *window))
    }
}

impl EdgeDoes for Act {
    fn bring_forward(&self, cx: &mut App) {
        self.0.forward(cx);
    }
    fn open_thread(&self, thread_id: &str, cx: &mut App) {
        self.0.told(
            Told::OpenThread {
                workspace: ATTENTION_HERE.to_owned(),
                thread_id: thread_id.to_owned(),
            },
            cx,
        );
    }
    fn workspace(&self) -> Option<Rc<althar_client::Workspace>> {
        self.0.workspaces.workspace(HERE)
    }
    fn chosen(&self) -> althar_shell::edge::EdgePlace {
        althar_shell::edge::read_edge(&Places::here().profile)
    }
    fn quit(&self, cx: &mut App) {
        self.0.ask_quit(cx);
    }
    fn scheme_said(&self, scheme: Option<Scheme>, cx: &mut App) {
        self.0.scheme_said(scheme, cx);
    }
}

impl Shell {
    /// The person asked to quit (the menu, the tray): asked first while work runs (althar_shell::quit), unless the
    /// tests quit without asking.
    fn ask_quit(self: &Rc<Shell>, cx: &mut App) {
        if self.quitting.get() {
            return;
        }
        if self.quit_testing.without_asking {
            self.quit(cx);
        } else {
            self.quit_state.ask();
        }
    }

    /// What quitting asked of the window's thread.
    fn quit_told(self: &Rc<Shell>, told: QuitTold, cx: &mut App) {
        match told {
            QuitTold::Ask(asked, answered) => {
                self.forward(cx);
                match self.shown(cx) {
                    Some((_, view)) => ask_quit_in(&view, &asked, answered, cx),
                    // The window comes forward opened anew: the question waits for it.
                    None => *self.waiting_ask.borrow_mut() = Some((asked, answered)),
                }
            }
            QuitTold::BringForward => self.forward(cx),
            QuitTold::CloseWindows => {
                let window = self.window.borrow().as_ref().map(|(window, _)| *window);
                if let Some(window) = window {
                    let _ = window.update(cx, |_, window, _| window.remove_window());
                }
            }
            QuitTold::Quit => self.quit(cx),
        }
    }

    fn open_window(self: &Rc<Shell>, cx: &mut App) {
        self.opening.set(true);
        // 1280×840, centred, never smaller than 880×600, as Electron's opens (althar_shell::windows).
        let (width, height) = window_size().unwrap_or(OPENS_AT);
        let bounds =
            WindowBounds::Windowed(Bounds::centered(None, size(px(width), px(height)), cx));
        let dressed = self.chrome.now();
        let (titlebar, decorations) =
            chrome::dress(&dressed, words().kit.chrome.project_tabs.althar.to_owned());
        let bar = chrome::window_chrome(&dressed);
        let framed = decorations == gpui_kit::WindowDecorations::Server;
        let options = WindowOptions {
            window_bounds: Some(bounds),
            window_min_size: Some(size(px(SMALLEST.0), px(SMALLEST.1))),
            titlebar: Some(titlebar),
            app_id: Some("althar".into()),
            // Its frame, or none, as the desktop has it (chrome.rs).
            window_decorations: Some(decorations),
            // Althar's icon for the window manager on X11, at the size its property takes (Electron's `windowIcon`).
            icon: window_icon(),
            ..Default::default()
        };
        dictation::set_up(&Places::here().profile, cx);
        let opens = Act(self.clone());
        computer::set_up(move |thread, cx| opens.open_thread(thread, cx), cx);
        let (elsewhere, workspaces) = (self.elsewhere.clone(), self.workspaces.clone());
        let async_cx = cx.to_async();
        let editors = move |id: &str| {
            let saved = elsewhere.controller().list().ok()?;
            let one = saved.into_iter().find(|one| one.id == id)?;
            Some(Rc::new(editors_elsewhere::AppEditorsElsewhere {
                reach: one.reach,
                workspaces: workspaces.clone(),
                cx: async_cx.clone(),
            }) as Rc<dyn WorkspaceEditors>)
        };
        set_editors_elsewhere(editors, cx);
        let elsewhere = self.elsewhere.clone();
        let updates = move |id: &str| {
            elsewhere.owner_of(id)?;
            Some(Rc::new(workspace_updates::UpdatesOf {
                id: id.to_owned(),
                elsewhere: elsewhere.clone(),
            }) as Rc<dyn UpdateHost>)
        };
        set_update_hosts(updates, cx);
        if !cx.has_global::<pages::Pages>() {
            pages::set_up(&Places::here().profile, cx);
            pages::reach_through(self.here.runtime().clone());
        }
        let shell = self.clone();
        let opening = gpui_kit::open_window(options, cx, move |window, cx| {
            window.on_next_frame(|_, _| println!("first frame"));
            if !framed {
                chrome::without_frame(window);
            }
            let workspaces = shell.workspaces.clone();
            let saved = shell.saved.clone();
            let zoom = shell.zoom.clone();
            let view = cx.new(|cx| {
                WindowView::new(
                    workspaces,
                    saved,
                    shell.host.clone(),
                    shell.stores.clone(),
                    cx,
                )
            });
            let services = shell.services.clone();
            let asked = shell.clone();
            // Which workspace is in front, for attention: the one shown, while the window is active.
            let hooks = shell.window_hooks.clone();
            hooks.focused(Some(attention_of(HERE)));
            view.update(cx, |view, cx| {
                view.set_chrome(bar, cx);
                // The runtime's background work and the first look for updates wait for it.
                view.on_first_screen(move |_| services.first_screen());
                view.on_workspaces_menu(asked.workspaces_menu());
                view.on_ask(move |ask, cx| asked.ask(ask, cx));
            });
            // The OS window draws the window shown among those it holds: a workspace's window parked behind another
            // stays alive in it, as GPUI can't hide or move an OS window once open.
            // The edge steps aside while it is in front, once the window's own update is over.
            let steps_aside = shell.clone();
            let fronted = shell.services.clone();
            let frame = cx.new(|cx| {
                cx.observe_window_activation(window, move |frame: &mut Frame, window, cx| {
                    let active = window.is_window_active();
                    hooks.focused(active.then(|| attention_of(frame.shown_id())));
                    if active {
                        fronted.usage().window_opened();
                        frame.shown().read(cx).came_forward(cx);
                    }
                    let shell = steps_aside.clone();
                    cx.defer(move |cx| {
                        let edge = shell.edge.borrow().clone();
                        if let Some(edge) = edge {
                            edge.front(active, cx);
                        }
                    });
                })
                .detach();
                // The system switched to dark or light: the windows follow it where the person has them do so. On Linux
                // the desktop's portal says it (`scheme_said`).
                let preferences = shell.services.preferences().clone();
                cx.observe_window_appearance(window, move |_, _, cx| {
                    if !cfg!(target_os = "linux")
                        && preferences.now().appearance == Appearance::System
                    {
                        window_host::show_appearance("system", cx);
                    }
                })
                .detach();
                Frame::new(HERE, view)
            });
            // Drawn at the zoom the person chose (zoom.rs).
            cx.new(|_| zoom::Zoomed::new(frame, zoom, framed))
        });
        let shell = self.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            let opened = opening.await;
            shell.opening.set(false);
            if let Err(error) = &opened {
                eprintln!("Althar's window didn't open: {error}");
            }
            if let Ok((window, frame)) = opened {
                let view = cx.update(|cx| frame.read(cx).frame.read(cx).shown().clone());
                *shell.window.borrow_mut() = Some((window, view.clone()));
                // The frame the shell shows its workspaces in is the one the zoom draws.
                *shell.frame.borrow_mut() = Some(cx.update(|cx| frame.read(cx).frame.clone()));
                cx.update(|cx| {
                    pages::show_beside(view.clone(), cx);
                    pages::open_from(&view, shell.services.preferences().clone(), cx);
                });
                shell.services.usage().window_opened();
                shell
                    .app_quit
                    .windows
                    .store(1, std::sync::atomic::Ordering::SeqCst);
                // Quit's question, if it waited for this window, is asked in it now.
                let waiting = shell.waiting_ask.borrow_mut().take();
                if let Some((asked, answered)) = waiting {
                    cx.update(|cx| ask_quit_in(&view, &asked, answered, cx));
                }
                let waiting = shell.waiting.take();
                cx.update(|cx| {
                    for then in waiting {
                        then(&shell, cx);
                    }
                });
                // Links held until there was a window go to it now.
                let held = shell.links.borrow_mut().windows_open();
                cx.update(|cx| {
                    for does in held {
                        shell.link_does(does, cx);
                    }
                });
                #[cfg(feature = "test-hooks")]
                cx.update(|cx| hooks::start(shell.clone(), cx));
                #[cfg(not(feature = "test-hooks"))]
                let _ = cx;
            }
        })
        .detach();
    }

    /// Dresses each window's bar again as the desktop changes: its buttons moved, its theme another.
    fn follow_chrome(self: &Rc<Shell>, cx: &mut App) {
        let (changed, changes) = async_channel::bounded(1);
        self.chrome.follow(changed);
        let shell = self.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            while changes.recv().await.is_ok() {
                cx.update(|cx| {
                    cx.set_global(shell.chrome.double_click());
                    let Some(frame) = shell.frame.borrow().clone() else {
                        return;
                    };
                    let bar = chrome::window_chrome(&shell.chrome.now());
                    let windows: Vec<_> = {
                        let frame = frame.read(cx);
                        frame
                            .ids()
                            .iter()
                            .filter_map(|id| frame.window(id).cloned())
                            .collect()
                    };
                    for window in windows {
                        window.update(cx, |window, cx| window.set_chrome(bar.clone(), cx));
                    }
                });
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
                self.show(HERE, cx);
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
        // What it takes the place of.
        self.connecting.set(false);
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
        let making = self.clone();
        let claiming = self.claims_experimental(cx);
        let view = cx.new(|cx| {
            ManageWorkspaces::new(model, move |_, cx| shell.manage(false, cx))
                .saying(Experimental::claim(claiming, cx))
                .on_connect(move |_, cx| connecting.connect_dialog(cx))
                .on_edit(host)
                .on_new_project(move |_, cx| making.new_project_here(cx))
        });
        frame.update(cx, |frame, cx| frame.show_over(Some(view.into()), cx));
    }

    /// This computer's window, on New project.
    fn new_project_here(self: &Rc<Shell>, cx: &mut App) {
        self.manage(false, cx);
        if let Some(view) = self.show(HERE, cx) {
            view.update(cx, |view, cx| view.new_project(cx));
        }
    }

    /// Shows a workspace's window in the place of the one shown, where the OS window holds it: attention hears which
    /// workspace is in front.
    fn show(&self, id: &str, cx: &mut App) -> Option<Entity<WindowView>> {
        let frame = self.frame.borrow().clone()?;
        if !frame.update(cx, |frame, cx| frame.show(id, cx)) {
            return None;
        }
        let window = self.window.borrow().as_ref().map(|(window, _)| *window);
        if window.is_some() && cx.active_window() == window {
            self.window_hooks.focused(Some(attention_of(id)));
        }
        Some(frame.read(cx).shown().clone())
    }

    /// Brings Althar's window forward on a workspace, a parked one taking its place back, and does `then` in it: now, or
    /// once the window opened for it is there to hear it (Electron's `forwardTelling`).
    fn in_window(
        self: &Rc<Shell>,
        id: &str,
        cx: &mut App,
        then: impl FnOnce(&Entity<WindowView>, &mut App) + 'static,
    ) {
        self.forward(cx);
        let id = id.to_owned();
        let does = move |shell: &Rc<Shell>, cx: &mut App| {
            if let Some(view) = shell.show(&id, cx) {
                then(&view, cx);
            }
        };
        if self.frame.borrow().is_some() {
            does(self, cx);
        } else if self.opening.get() {
            self.waiting.borrow_mut().push(Box::new(does));
        }
    }

    /// The desktop said its colour scheme (Linux's portal): the windows follow it where the person has them do so, and
    /// it is kept, so the next launch opens in it at once.
    fn scheme_said(&self, scheme: Option<Scheme>, cx: &mut App) {
        let Some(scheme) = scheme else { return };
        if self.services.preferences().now().appearance == Appearance::System {
            window_host::show_scheme(scheme, cx);
        }
        let kept = kept_scheme_in(Places::here().profile);
        cx.background_executor()
            .spawn(async move {
                if kept.read() != Some(scheme)
                    && let Err(error) = kept.write(scheme)
                {
                    eprintln!("the desktop's colour scheme wasn't kept: {error}");
                }
            })
            .detach();
    }

    /// Claims saying that workspaces are experimental, once for the profile; kept off the window's thread.
    fn claims_experimental(&self, cx: &App) -> BoxedLocal<bool> {
        let services = self.services.clone();
        (cx.background_executor())
            .spawn(async move { services.preferences().claim_homes_experimental() })
            .boxed_local()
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
                    go: Rc::new(move |id, _, _| going.go(id, None)),
                    reconnect: Rc::new(move |_, _| reconnecting.elsewhere.reconnect(&window)),
                    connect: Rc::new(move |_, cx| connecting.connect_dialog(cx)),
                    manage: Rc::new(move |_, cx| managing.manage(true, cx)),
                    // The window's own to say.
                    add_worker: None,
                    manage_workers: None,
                    pair: None,
                    on_problem: None,
                    // Its dialog open, the chip isn't shown: the dialog says it.
                    setup: (shell.elsewhere.setups.now())
                        .filter(|_| !shell.connecting.get())
                        .map(|setup| {
                            let show = shell.clone();
                            let show: althar_window::features::workspaces::menu_view::Then =
                                Rc::new(move |_, cx| show.connect_dialog(cx));
                            (setup, show)
                        }),
                    problem: None,
                },
            )
        }
    }

    /// Opens the workspaces' menu on the window on show; where it has no bar yet, Manage workspaces where there are
    /// some, else Connect a workspace.
    fn show_workspaces(self: &Rc<Shell>, cx: &mut App) {
        self.forward(cx);
        let Some(frame) = self.frame.borrow().clone() else {
            return;
        };
        let view = frame.read(cx).shown().clone();
        if view.update(cx, |view, cx| view.show_workspaces(cx)) {
            return frame.update(cx, |frame, cx| frame.show_over(None, cx));
        }
        let saved = self.elsewhere.controller().list();
        match saved.is_ok_and(|saved| !saved.is_empty()) {
            true => self.manage(true, cx),
            false => self.connect_dialog(cx),
        }
    }

    /// Shows Connect a workspace over the window on show, for its workspace.
    pub(crate) fn connect_dialog(self: &Rc<Shell>, cx: &mut App) {
        use althar_window::features::workspaces::manage::WorkspacesHost as _;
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
        // The person's first workspace: it opens on what a workspace is.
        let first = (host.overview()).is_some_and(|overview| overview.workspaces.is_empty());
        let (runtime, opens) = (self.stores.clone(), self.host.clone());
        let (frame_of, closing) = (frame.clone(), self.clone());
        self.connecting.set(true);
        let claiming = self.claims_experimental(cx);
        let view = cx.new(|cx| {
            let (scope, telling) = althar_window::views::live::hears(runtime, cx);
            let model = Connect::new(host, first, &scope);
            ConnectWorkspace::new(
                model,
                first,
                move |_, cx| {
                    closing.connecting.set(false);
                    frame_of.update(cx, |frame, cx| frame.show_over(None, cx));
                },
                Rc::new(move |url, _| opens.open_page(url)),
                telling,
            )
            .saying(Experimental::claim(claiming, cx))
        });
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
            let view = cx.new(|cx| {
                WindowView::new(
                    workspaces,
                    saved,
                    self.host.clone(),
                    self.stores.clone(),
                    cx,
                )
            });
            let asked = self.clone();
            let home = Place::on(id.clone(), At::Home { chat: None });
            let elsewhere = self.elsewhere.clone();
            let bar = chrome::window_chrome(&self.chrome.now());
            view.update(cx, |view, cx| {
                view.set_chrome(bar, cx);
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
                let shell = self.clone();
                let async_cx = cx.to_async();
                view.on_tools_here(move |id| shell.tools_here(id, &async_cx));
                view.go(home, cx);
            });
            frame.update(cx, |frame, cx| frame.park(id.clone(), view, cx));
        }
        // Manage workspaces, or the dialog it was connected in, was asked for it: over once its window shows.
        self.manage(false, cx);
        let Some(view) = self.show(&id, cx) else {
            return;
        };
        if opening.fresh {
            view.update(cx, |view, cx| view.new_project(cx));
        }
        if let Some(project_id) = opening.project_id {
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

    /// This computer's own MCP servers and skills, for a window on a saved workspace elsewhere.
    fn tools_here(
        &self,
        id: &str,
        cx: &AsyncApp,
    ) -> Option<Rc<dyn althar_window::host::ToolsHere>> {
        let saved = self.elsewhere.controller().list().ok()?;
        let one = saved.into_iter().find(|one| one.id == id)?;
        Some(Rc::new(tools_here::AppToolsHere {
            id: one.id,
            name: one.name,
            workspaces: self.workspaces.clone(),
            services: self.services.clone(),
            adding: Rc::default(),
            cx: cx.clone(),
        }))
    }

    /// Althar was opened again while open, as Electron's `second-instance`: a link among its arguments goes where it
    /// names, and with none the window comes forward.
    fn launched_again(self: &Rc<Shell>, arguments: Vec<String>, cx: &mut App) {
        self.linked(link_among(&arguments), cx);
    }

    /// A link to Althar was handed over, or a launch with none: done now where the window is open, else once it is.
    fn linked(self: &Rc<Shell>, url: Option<&str>, cx: &mut App) {
        let does = self.links.borrow_mut().handed(url);
        if let Some(does) = does {
            self.link_does(does, cx);
        }
    }

    /// What a link does, the window open: it comes forward, and a draft link's project is found and its task drafted
    /// in its composer (Electron's `althar:draft-link`; the window's `features/tabs/link_drafts.rs`). Any other link, or none, brings the window
    /// forward as it was.
    fn link_does(self: &Rc<Shell>, does: LinkDoes, cx: &mut App) {
        let LinkDoes::Open(link) = does else {
            return self.forward(cx);
        };
        self.in_window(HERE, cx, move |view, cx| {
            view.update(cx, |view, cx| Shell::follow(view, link, cx));
        });
    }

    /// Follows a draft link in this computer's window.
    fn follow(view: &mut WindowView, link: DraftLink, cx: &mut gpui_kit::Context<WindowView>) {
        match link {
            DraftLink::Draft { project, text } => {
                view.follow_link(Drafted { project, text }, cx);
            }
            DraftLink::Refused { why } => {
                let why = match why {
                    Refusal::NoProject => Unread::NoProject,
                    Refusal::TooLong => Unread::TooLong {
                        most: DRAFT_LINK_TEXT,
                    },
                    Refusal::Command => Unread::Command,
                };
                view.link_unread(why, cx);
            }
        }
    }

    /// What the services told the window's thread.
    fn told(self: &Rc<Shell>, told: Told, cx: &mut App) {
        match told {
            // A notification clicked opens its thread in its workspace's window, brought forward (Electron's
            // `openThread` and `openWorkspaceThread`); nothing where no window is on that workspace now.
            Told::OpenThread {
                workspace,
                thread_id,
            } => {
                let id = if workspace == ATTENTION_HERE {
                    HERE.to_owned()
                } else {
                    workspace
                };
                let held = (self.frame.borrow().as_ref())
                    .is_some_and(|frame| frame.read(cx).window(&id).is_some());
                if id != HERE && !held {
                    return;
                }
                let place = Place::on(id.clone(), At::Thread { thread_id });
                self.in_window(&id, cx, move |view, cx| {
                    view.update(cx, |view, cx| view.go(place, cx));
                });
            }
            Told::Forward => self.forward(cx),
            // Settings reads both as it draws.
            Told::SystemSaid => cx.refresh_windows(),
            Told::Waiting(count) => {
                // The Dock's badge, while the count is on (a Mac's; Linux's launcher count is attention's own).
                dock::badge(althar_shell::attention::notify::dock_count(
                    count,
                    &self.services.preferences().now(),
                ));
                if let Some(edge) = self.edge.borrow().clone() {
                    edge.waiting(count, cx);
                }
            }
        }
    }

    /// Shows the icon the person chose on the Dock (a Mac's), and Cobalt once a season's icon is over (dock.rs).
    fn show_dock_icon(self: &Rc<Shell>, cx: &mut App) {
        if !althar_shell::system::icons::has_dock() {
            return;
        }
        let now = jiff::Timestamp::now();
        let icon = althar_shell::system::icons::read_app_icon(&Places::here().profile, now);
        dock::show_icon(icon);
        if let Some(wait) = dock::until_it_ends(icon, now) {
            cx.spawn(async move |cx: &mut AsyncApp| {
                cx.background_executor().timer(wait).await;
                dock::show_icon(dock::after_season(icon, jiff::Timestamp::now()));
            })
            .detach();
        }
    }

    /// Holds Cmd/Ctrl+Shift+Esc from anywhere: it stops an agent using the computer (hotkey.rs).
    fn hold_stop_key(self: &Rc<Shell>, cx: &mut App) {
        let (pressed, presses) = async_channel::unbounded();
        let log = self.services.log().clone();
        *self._hotkey.borrow_mut() = hotkey::hold(pressed, |why| {
            log.warn(&format!("Cmd/Ctrl+Shift+Esc isn't held: {why}"), &[]);
        });
        let log = self.services.log().clone();
        cx.spawn(async move |_: &mut AsyncApp| {
            while presses.recv().await.is_ok() {
                if computer::stop(words().main.processes.computer.stopped_by_you) {
                    log.info("Computer use stopped with Cmd/Ctrl+Shift+Esc", &[]);
                }
            }
        })
        .detach();
    }

    /// Brings Althar's window forward from wherever the person is, opened again where it was closed.
    fn forward(self: &Rc<Shell>, cx: &mut App) {
        if self.quitting.get() {
            return;
        }
        let window = self.window.borrow().as_ref().map(|(window, _)| *window);
        let shown = window.is_some_and(|window| {
            window
                .update(cx, |_, window, _| window.activate_window())
                .is_ok()
        });
        #[cfg(feature = "test-hooks")]
        hooks::came_forward();
        if !shown && !self.opening.get() {
            self.open_window(cx);
        }
        cx.activate(true);
    }

    /// A window closed: the last one does as closing it does in Electron's main (`althar_shell::quit`): on a Mac
    /// nothing; elsewhere it stays in the tray where its mark is, saying so the first time, carries on where the person
    /// keeps Althar working in the background, and otherwise quits, asking first while work runs.
    fn closed(self: &Rc<Shell>, cx: &mut App) {
        // Althar's window still open: what closed was another (the tray's sheet).
        let open = self.window.borrow().as_ref().is_some_and(|(window, _)| {
            cx.windows()
                .iter()
                .any(|one| one.window_id() == window.window_id())
        });
        if open || self.quitting.get() {
            return;
        }
        *self.window.borrow_mut() = None;
        // What it held goes with it: a question is asked in the window opened next, never in one gone.
        *self.frame.borrow_mut() = None;
        // And every workspace elsewhere it held: none is followed, connected or heard with no window on it.
        self.elsewhere.windows_closed();
        computer::stop(words().main.processes.computer.window_closed);
        self.window_hooks.focused(None);
        if let Some(edge) = self.edge.borrow().clone() {
            edge.front(false, cx);
        }
        // With no window left to draw, the background work starts all the same (Electron's `window-all-closed`).
        self.services.launch().first_screen();
        // Quit's question went with it: a Cancel, which brings a window back where nothing else keeps Althar in reach.
        if !self.opening.get() {
            self.app_quit
                .windows
                .store(0, std::sync::atomic::Ordering::SeqCst);
        }
        let asked = self.quit_state.window_closed();
        // Another is on its way, asked for as this one went: Althar isn't left without one.
        if asked || self.opening.get() {
            return;
        }
        if !self.quit_testing.without_asking {
            self.quit_state.last_closed();
            return;
        }
        // The tests' quiet quitting: as a person's, with nothing asked or said.
        let tray = self
            .edge
            .borrow()
            .as_ref()
            .is_some_and(|edge| edge.in_tray());
        let keeping_on = self.services.preferences().now().keep_working_on_close;
        match last_closed_does(cfg!(target_os = "macos"), tray, keeping_on) {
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
        self.app_quit
            .quitting
            .store(true, std::sync::atomic::Ordering::SeqCst);
        self.here.close();
        self.elsewhere.close();
        dictation::stop(cx);
        computer::stop(words().main.processes.computer.quitting);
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
            self.keep_words();
            cx.quit();
            return;
        }
        // Now, in case the runtime takes its time and the computer doesn't wait, and again for what is typed meanwhile.
        self.drafts().write();
        let shell = self.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            let _ = waited.recv().await;
            shell.keep_words();
            cx.update(|cx| cx.quit());
        })
        .detach();
    }

    /// The window's drafts, for a link's words and for quitting.
    fn drafts(&self) -> Drafts {
        let scope = althar_window::model::Scope::new(self.stores.clone(), || {});
        Drafts::of(&self.saved, &scope)
    }

    /// The last words typed, on the disk before the app goes: drafts are written a moment behind, on a thread.
    fn keep_words(&self) {
        self.drafts().write();
        self.written.wait();
    }
}

/// The language Althar's words are in, put in use before anything says a word: the person's setting in desktop.json,
/// else the first of the system's languages there are words for (`althar_shell::preferences::language`). A build with
/// the tests' hooks takes `ALTHAR_LOCALE` before the setting, as Electron's does; the native words have no
/// pseudo-locale, so one asked for is the system's.
/// Quit's question and where its answer goes.
type WaitingAsk = (
    althar_shell::quit::QuitQuestion,
    Box<dyn FnOnce(QuitAnswer) + Send>,
);

/// Asks Quit's question in Althar's window, its answer to `answered` once; a window gone before it is a Cancel.
fn ask_quit_in(
    view: &Entity<WindowView>,
    asked: &althar_shell::quit::QuitQuestion,
    answered: Box<dyn FnOnce(QuitAnswer) + Send>,
    cx: &App,
) {
    view.read(cx).ask_quit(
        quitting::asked_of(asked),
        move |said| answered(quitting::answer_of(said)),
        cx,
    );
}

/// This computer's workspace, as attention names it.
const ATTENTION_HERE: &str = "local";

/// A workspace's window, by its id in the OS window, as attention names its workspace.
fn attention_of(id: &str) -> String {
    if id == HERE { ATTENTION_HERE } else { id }.to_owned()
}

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

/// Althar's icon, 128 pixels square: a full-size picture would silently overflow X11's property and leave the window
/// with none, as Electron's main found.
fn window_icon() -> Option<Arc<image::RgbaImage>> {
    let bytes = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../desktop/resources/icons/cobalt.png"
    ));
    let (width, height, pixels) = tray::rgba(bytes)?;
    let full = image::RgbaImage::from_raw(width, height, pixels)?;
    Some(Arc::new(image::imageops::resize(
        &full,
        128,
        128,
        image::imageops::FilterType::Triangle,
    )))
}

/// The window's size, where `ALTHAR_WINDOW_SIZE` says one (`1280x800`), as the specs and the budget ask.
fn window_size() -> Option<(f32, f32)> {
    let asked = std::env::var("ALTHAR_WINDOW_SIZE").ok()?;
    let (width, height) = asked.split_once('x')?;
    Some((width.trim().parse().ok()?, height.trim().parse().ok()?))
}

#[cfg(test)]
mod tests {
    #[test]
    fn gives_the_window_manager_althars_icon_at_the_size_x11_takes() {
        let icon = super::window_icon().expect("an icon");
        assert_eq!(icon.dimensions(), (128, 128));
    }
}
