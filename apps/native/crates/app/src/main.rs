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
mod displays;
mod dock;
mod edge;
mod editor_icons;
mod editors_elsewhere;
mod elsewhere;
mod elsewhere_host;
mod engine_ahead;
mod executor;
mod freed;
mod heard;
mod here;
#[cfg(feature = "test-hooks")]
mod hooks;
mod hotkey;
mod instance;
mod island;
mod keys;
mod menus;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod older_glibc;
mod page_comments;
#[cfg(feature = "test-hooks")]
mod page_hooks;
mod page_runs;
mod pages;
mod picture;
mod pictures;
mod places;
mod previews;
mod prompts;
mod quiet;
mod quitting;
mod save_picture;
#[cfg(target_os = "linux")]
mod screens;
mod setups;
mod signals;
mod slow_frames;
mod spelling;
mod stills;
mod task_folders;
mod time_zone;
mod tools_here;
mod tray;
mod trial;
mod tunnels;
mod unopened;
mod unpacked;
mod unstarted;
mod updating;
mod window_host;
mod windows;
#[cfg(target_os = "macos")]
mod words;
mod worker_copy;
mod workers;
mod workspace_updates;
mod zoom;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use althar_client::elsewhere::store::SavedWorkspaces;
use althar_client::{HERE, Workspaces};
use althar_shell::activation;
use althar_shell::links::{
    DRAFT_LINK_TEXT, DraftLink, HeldLinks, LinkApp, LinkDoes, Refusal, link_among,
};
use althar_shell::places::task_folders::Starts;
use althar_shell::preferences::flags::HeldFlags;
use althar_shell::preferences::language::{put_language_in_use, saved_language, system_languages};
use althar_shell::preferences::read_app_preferences;
use althar_shell::preferences::{AccentSource, Appearance};
use althar_shell::quit::{QuitAnswer, QuitTesting, Quitting};
use althar_shell::runtime::{
    AfterExit, FromRuntime, Runtime, RuntimeEvent, RuntimeOptions, ToRuntime,
};
use althar_shell::services::{Services, ServicesOptions, packaged};
use althar_shell::windows::caret::follow_caret_blink;
use althar_shell::windows::contrast::follow_contrast;
use althar_shell::windows::motion::follow_less_motion;
use althar_shell::windows::scheme::{Scheme, kept_scheme_in};
use althar_window::features::report::words::About;
use althar_window::features::tabs::link_drafts::{Drafted, Unread};
use althar_window::features::workspaces::connect::Connect;
use althar_window::features::workspaces::connect_view::ConnectWorkspace;
use althar_window::features::workspaces::experimental::Experimental;
use althar_window::features::workspaces::manage::Manage;
use althar_window::features::workspaces::manage_view::ManageWorkspaces;
use althar_window::host::Hosted;
use althar_window::navigation::place::{At, Place};
use althar_window::shared::composer::drafts::Drafts;
use althar_window::state::{self, Saved};
use althar_window::views::{Ask, WindowView};
use althar_words::{dates, words};
use futures_lite::future::{BoxedLocal, FutureExt as _};
use gpui_kit::{AnyWindowHandle, App, AppContext, AsyncApp, Entity, PromptButton, PromptLevel};

use edge::{Edge, EdgeDoes};
use elsewhere::Elsewhere;
use heard::{Told, WindowHooks};
use here::Here;
use menus::MenuDoes;
use places::Places;
use quitting::{AppQuit, QuitTold};
use updating::UpdateAsk;

/// How long after the last word typed a field's caret stops blinking.
const CARET_RESTS: std::time::Duration = std::time::Duration::from_secs(10);

fn main() {
    let started = Instant::now();
    freed::large_things();
    // SAFETY: nothing else runs yet.
    #[cfg(target_os = "linux")]
    unsafe {
        althar_shell::system::graphics::load_only_its_drivers()
    };
    #[cfg(feature = "test-hooks")]
    hooks::fix_clock();
    // Before anything of the person's is read, or an Althar that is open hears of it.
    if trial::asked() {
        trial::run();
    }
    let places = Places::here();
    // One Althar for each profile: a second launch hands its arguments to the first, which comes forward, and goes.
    let launches = match instance::claim(
        &places.window,
        &activation::handing(
            &althar_shell::arguments()[1..],
            activation::of_this_launch().as_deref(),
        ),
    ) {
        Ok(instance::Claimed::First(launches)) => {
            if instance::took_over() && unpacked::starts_over() {
                return;
            }
            Some(launches)
        }
        Ok(instance::Claimed::Second) => {
            unpacked::leaves_the_files();
            return;
        }
        Err(error) => {
            eprintln!("Althar can't tell whether it is open already, and opens: {error}");
            None
        }
    };
    language(&places);
    // After a launch with no display has handed what it was asked to an Althar that is open on one.
    #[cfg(target_os = "linux")]
    if let Some(why) = unopened::no_display() {
        eprintln!("{why}");
        std::process::exit(1);
    }
    // How the desktop dresses a window, read while the rest starts.
    let chrome = Rc::new(chrome::Chrome::start(&places.profile));
    let preferences = read_app_preferences(&places.profile);
    // What Electron's main starts before its runtime: main.log, crash reports, usage data, attention, updates and Report
    // a problem (`althar_shell::services`).
    // What the services need of the window: what is in front, a notification clicked, what waits.
    let (told, telling) = async_channel::unbounded();
    let window_hooks = Arc::new(WindowHooks::new(
        told,
        // As the person keeps it here, never as the workspace says it.
        |id| {
            let saved = SavedWorkspaces::new(Places::here().profile).list().ok()?;
            saved
                .into_iter()
                .find(|one| one.id == id)
                .map(|one| one.name)
        },
    ));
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
    let argv = althar_shell::arguments();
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
            // The runtime's words are in the window's language, as it is by then.
            locale: althar_words::locale().tag().to_owned(),
            // The person's Althar account, behind its feature flag.
            accounts: accounts.now().accounts,
            env: Vec::new(),
        }
    };
    let (runtime, events) = match Runtime::start(options) {
        Ok(started) => started,
        Err(error) => {
            eprintln!("Althar's runtime didn't start: {error}");
            let why = error.to_string();
            let log = services.log();
            log.error("Runtime can't be started", &[("reason", why.into())]);
            unstarted::say(&Places::here().profile);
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
    let reach = Arc::new(edge::Reach::default());
    let (quit_told, quit_telling) = async_channel::unbounded();
    let end_asked = quit_told.clone();
    let app_quit = Arc::new(AppQuit::new(
        services.clone(),
        runtime.clone(),
        reach.clone(),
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
        let at_login = althar_shell::preferences::login::opened_at_login(&argv);
        services.usage().opened(at_login);
        let background = packaged() && at_login;
        watch_lag(services.log().clone(), cx);
        quiet::start(cx);
        gpui_kit::base::init(cx);
        // A field's caret rests, showing, once nothing was typed for ten seconds, as GTK's does: each blink draws the window.
        let blink = gpui_kit::base::input::CursorBlink::default();
        gpui_kit::base::Theme::global_mut(cx).cursor_blink = blink.with_idle_timeout(CARET_RESTS);
        // By which Windows keeps Althar's windows and its Start menu entry one in the taskbar.
        cx.set_app_identity(althar_shell::APP_ID, "Althar");
        althar_window::views::init(cx);
        althar_kit::show_scrollbars(None, cx);
        prompts::set_up(cx);
        let workspaces = Workspaces::new();
        let log = services.log().clone();
        let opened = state::open(
            &window_folder,
            std::sync::Arc::new(move |why| log.error("Window state", &[("error", why.into())])),
        );
        // The first launch over the Electron app's profile, which kept its zoom apart from the rest.
        if opened.moved
            && let Some(was) = state::electron::zoom(&window_folder)
        {
            zoom::moved(&opened.saved, was);
        }
        althar_window::shared::composer::crops::keep_in(&opened.saved, &window_folder);
        let stores = executor::runtime(
            cx.background_executor().clone(),
            cx.foreground_executor().clone(),
        );
        let (overview_changed, overview_changes) = async_channel::bounded(1);
        let (elsewhere, openings) = Elsewhere::new(
            &profile,
            &window_folder,
            workspaces.clone(),
            stores.clone(),
            services.clone(),
            flags.clone(),
            overview_changed,
            cx,
        );
        // With less motion where the person asked their system for it, now and as they change it.
        let (asked, asks) = async_channel::unbounded();
        follow_less_motion(move |less| {
            let _ = asked.send_blocking(less);
        });
        cx.spawn(async move |cx: &mut AsyncApp| {
            while let Ok(less) = asks.recv().await {
                cx.update(|cx| {
                    cx.set_reduce_motion(less);
                    cx.refresh_windows();
                });
            }
        })
        .detach();
        // A caret that blinks as it does in the rest of their system, and rests all the same.
        let (asked, asks) = async_channel::unbounded();
        follow_caret_blink(move |phase| {
            let _ = asked.send_blocking(phase);
        });
        cx.spawn(async move |cx: &mut AsyncApp| {
            while let Ok(phase) = asks.recv().await {
                cx.update(|cx| {
                    let blink = gpui_kit::base::input::CursorBlink::blinking(phase);
                    gpui_kit::base::Theme::global_mut(cx).cursor_blink =
                        blink.with_idle_timeout(CARET_RESTS);
                });
            }
        })
        .detach();
        // Light or dark from the first frame, as Settings › Appearance says.
        let chosen = match services.preferences().now().appearance {
            Appearance::Light => "light",
            Appearance::Dark => "dark",
            Appearance::System => "system",
        };
        window_host::show_appearance(chosen, cx);
        window_host::show_accent(accent_source(&services), chrome.accent(), cx);
        // The person's contrast theme over all of it, now and as they change it.
        let (asked, asks) = async_channel::unbounded();
        follow_contrast(move |contrast| {
            let _ = asked.send_blocking(contrast);
        });
        while let Ok(contrast) = asks.try_recv() {
            window_host::show_contrast(contrast, cx);
        }
        cx.spawn(async move |cx: &mut AsyncApp| {
            while let Ok(contrast) = asks.recv().await {
                cx.update(|cx| window_host::show_contrast(contrast, cx));
            }
        })
        .detach();
        // On Linux the desktop says it a moment later: as it last said meanwhile, so the window never opens light on a
        // dark desktop.
        if cfg!(target_os = "linux")
            && chosen == "system"
            && let Some(scheme) = kept_scheme_in(&profile).read().or_else(first_scheme)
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
        let saved_in = elsewhere.clone();
        let identity = move |id: &str| Some(saved_in.saved_of(id)?.workspace_id);
        let pictures = pictures::serve(
            sent.clone(),
            &data.profile,
            workspaces.clone(),
            identity,
            cx,
        );
        let (update_asks, update_asked) = async_channel::unbounded();
        let told_edge = window_host::ToldEdge::default();
        let relays = elsewhere.clone();
        let host: Hosted = Rc::new(window_host::AppHost::new(
            services.clone(),
            data,
            sent,
            window_host::Reaches {
                pictures: pictures.of(None),
                flags,
                runtime: runtime.clone(),
                chrome: chrome.clone(),
                updates: update_asks,
                update_changes,
                relays_off: Rc::new(move || relays.connections.relays_off()),
                elsewhere: elsewhere.clone(),
            },
            task_root,
            told_edge.clone(),
            cx,
        ));
        cx.set_global(chrome.double_click());
        spelling::set_up(prefers(), cx);
        let shell = Rc::new(Shell {
            chrome,
            here: Here::new(runtime, workspaces.clone(), services.launch().clone()),
            previews: previews::Previews::new(workspaces.clone(), cx),
            workspaces,
            elsewhere,
            pictures,
            windows: windows::Windows::default(),
            quitting: Cell::new(false),
            services,
            quit_state,
            app_quit,
            quit_testing,
            waiting_ask: RefCell::new(None),
            stores,
            reported: RefCell::default(),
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
        let language = shell.clone();
        cx.set_global(window_host::ChangesLanguage(Rc::new(move |setting, cx| {
            language.change_language(setting, cx)
        })));
        let edge = Edge::start(Rc::new(Act(shell.clone())), reach, cx);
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
        #[cfg(feature = "test-hooks")]
        hooks::start(shell.clone(), cx);
        shell.follow_chrome(cx);
        shell.hold_stop_key(cx);
        time_zone::follow(cx);
        shell.show_dock_icon(cx);
        // Opened by the system at login, Althar starts in the background with no window: the runtime and its
        // automations run, and a window opens as the person asks (Electron's `startedAtLogin`).
        if background {
            // An agent may ask for a picture of a page meanwhile, and the runtime says once which ports no canvas may reach.
            shell.set_up_windows(cx);
            shell.services.launch().first_screen();
            let held = shell.links.borrow_mut().windows_open();
            for does in held {
                shell.link_does(does, cx);
            }
        } else {
            shell.open_here(cx);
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
                    cx.update(|cx| shell.reopened(cx));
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
        // What every window draws of the person's workspaces (its menu, Home's others, Manage workspaces) is drawn again.
        cx.spawn(async move |cx: &mut AsyncApp| {
            while overview_changes.recv().await.is_ok() {
                cx.update(|cx| cx.refresh_windows());
            }
        })
        .detach();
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
        shell.here.unserved(cx);
        {
            let shell = shell.clone();
            cx.spawn(async move |cx: &mut AsyncApp| {
                while let Ok(event) = heard.recv().await {
                    cx.update(|cx| shell.runtime_said(event, cx));
                }
            })
            .detach();
        }
        if let Some(stopping) = stopping {
            let shell = shell.clone();
            cx.spawn(async move |cx: &mut AsyncApp| {
                while let Ok(asked) = stopping.recv().await {
                    match asked {
                        // A second never comes here: it ends the process (signals.rs).
                        signals::Asked::ToQuit => {
                            cx.update(|cx| shell.ask_quit(cx));
                            continue;
                        }
                        signals::Asked::SessionEnds => shell.services.updates().session_ends(),
                        signals::Asked::ToStop => {}
                    }
                    cx.update(|cx| shell.quit(cx));
                }
            })
            .detach();
        }
        if let Some(launches) = launches {
            let shell = shell.clone();
            cx.spawn(async move |cx: &mut AsyncApp| {
                while let Ok(launched) = launches.recv().await {
                    // Quitting, it isn't heard: the launch waits for this Althar to go, and opens in its place.
                    if !shell.quitting.get() {
                        cx.update(|cx| shell.launched_again(launched.heard(), cx));
                    }
                }
            })
            .detach();
        }
        {
            let shell = shell.clone();
            cx.on_window_closed(move |cx, _| shell.closed(cx)).detach();
        }
        // A failure in Althar's own code ends the press or the frame it was in, and nothing else (windows.rs).
        let shell_here = shell.clone();
        cx.carry_on_after_panics(move |panicked, cx| shell_here.panicked(panicked, cx));
        // The system's own asking (a Mac's Dock, a logout, a shutdown) is Quit's: it waits while Althar asks, and until
        // the runtime has stopped.
        cx.on_end_asked(words().kit.chrome.quit_work.may_stop, move || {
            let _ = end_asked.try_send(quitting::QuitTold::EndAsked);
        });
        {
            let shell = shell.clone();
            cx.on_app_quit(move |_| {
                instance::quits();
                shell.ended();
                async {}
            })
            .detach();
        }
    });
}

/// The app's own state: the workspaces, this computer's among them and those elsewhere, and the window.
pub(crate) struct Shell {
    /// How the desktop dresses a window.
    chrome: Rc<chrome::Chrome>,
    here: Rc<Here>,
    workspaces: Rc<Workspaces>,
    pub(crate) elsewhere: Rc<Elsewhere>,
    /// Althar's OS windows, and which workspace's window shows in each (windows.rs).
    pub(crate) windows: windows::Windows,
    /// Quitting: the runtime is stopping, and the app quits once it has.
    quitting: Cell<bool>,
    services: Arc<Services>,
    /// Quitting, as the shell decides it.
    quit_state: Quitting,
    app_quit: Arc<AppQuit>,
    quit_testing: QuitTesting,
    /// Quit's question, waiting for the window it is asked in to open.
    waiting_ask: RefCell<Option<WaitingAsk>>,
    /// What each window last told of its workspace's projects.
    reported: RefCell<std::collections::HashMap<String, serde_json::Value>>,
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
    /// What serves each window its own workspace's pictures.
    pictures: pictures::Pictures,
    /// The runs on workers seen from windows of workspaces elsewhere.
    previews: Rc<previews::Previews>,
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
        // Only this computer's window reports a problem, opened where it is closed.
        self.0.forward_here(cx);
        self.0
            .on_here(|view, cx| view.read(cx).report(About::Asked, cx), cx);
    }
    fn workspaces(&self, cx: &mut App) {
        self.0.show_workspaces(cx);
    }
    fn zoom(&self, change: zoom::Zoom, cx: &mut App) {
        let Some(front) = self.0.front(cx) else {
            return;
        };
        let saved = front.frame.read(cx).shown().read(cx).saved().clone();
        let zoom = zoom::zoomed(zoom::kept(&saved), change);
        zoom::keep(&saved, zoom);
        let _ = (front.handle).update(cx, |_, window, cx| window.set_page_zoom(zoom, cx));
    }
    fn in_front(&self, cx: &App) -> Option<AnyWindowHandle> {
        cx.active_window()
            .or_else(|| self.0.front(cx).map(|window| window.handle))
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
                for window in self.os_windows() {
                    let _ = window
                        .handle
                        .update(cx, |_, window, _| window.remove_window());
                }
            }
            QuitTold::Quit => self.quit(cx),
            // As Quit is asked; quitting already, it is answered as the app goes.
            QuitTold::EndAsked => self.ask_quit(cx),
            QuitTold::Stays => {
                self.services.updates().stays();
                cx.stay();
            }
        }
    }

    /// Dresses each window's bar again as the desktop changes: its buttons moved, its theme another.
    fn follow_chrome(self: &Rc<Shell>, cx: &mut App) {
        let (changed, changes) = async_channel::bounded(1);
        self.chrome.follow(changed);
        // What the desktop said since the accent was first shown, before anything heard it.
        window_host::show_accent(accent_source(&self.services), self.chrome.accent(), cx);
        let shell = self.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            while changes.recv().await.is_ok() {
                cx.update(|cx| {
                    cx.set_global(shell.chrome.double_click());
                    let source = accent_source(&shell.services);
                    window_host::show_accent(source, shell.chrome.accent(), cx);
                    // Settings says at its row where the accent can't be used.
                    cx.refresh_windows();
                    let bar = chrome::window_chrome(&shell.chrome.now());
                    let windows: Vec<_> = (shell.os_windows().iter())
                        .flat_map(|window| window.views(cx))
                        .collect();
                    for (_, window) in windows {
                        window.update(cx, |window, cx| window.set_chrome(bar.clone(), cx));
                    }
                });
            }
        })
        .detach();
    }

    /// What the person asks of a workspace that couldn't open.
    fn ask(self: &Rc<Shell>, ask: Ask, cx: &mut App) {
        match ask {
            Ask::TryAgain(workspace) if workspace == HERE => self.here.try_again(cx),
            Ask::ShowBackup(workspace) if workspace == HERE => self.here.show_backup(),
            // A workspace elsewhere: Try again and Reconnect connect it again, as the person asks.
            Ask::TryAgain(workspace) => self.elsewhere.reconnect(&workspace),
            Ask::ShowBackup(_) => {}
            // Back to the window it took the place of, or, opened apart, away.
            Ask::GoBack(workspace) => self.go_back(&workspace, cx),
            Ask::DrawAgain(workspace) => {
                let before = self.view_of(&workspace, cx);
                let made = self.remake(&workspace, Some(At::Home { chat: None }), cx);
                if let (Some(before), Ok(since)) = (before, made) {
                    windows::made_again(&before, &since);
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

    /// Shows Manage workspaces over a workspace's window, or takes it away.
    pub(crate) fn manage(self: &Rc<Shell>, on: &str, open: bool, cx: &mut App) {
        let Some(frame) = self.holding(on, cx).map(|window| window.frame) else {
            return;
        };
        // What it takes the place of.
        self.connecting.set(false);
        if !open {
            frame.update(cx, |frame, cx| frame.show_over(None, cx));
            return;
        }
        let Some(owner) = self.elsewhere.owner_of(on) else {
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
        let (closes, connects) = (on.to_owned(), on.to_owned());
        let claiming = self.claims_experimental(cx);
        let view = cx.new(|cx| {
            ManageWorkspaces::new(model, move |_, cx| shell.manage(&closes, false, cx))
                .saying(Experimental::claim(claiming, cx))
                .on_connect(move |_, cx| connecting.connect_dialog(&connects, cx))
                .on_edit(host)
        });
        frame.update(cx, |frame, cx| frame.show_over(Some(view.into()), cx));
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
            let remote = shell.elsewhere.saved_of(id);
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
            let on: Rc<str> = id.into();
            let (connects, manages) = (on.clone(), on.clone());
            Some(
                althar_window::features::workspaces::menu_view::WorkspacesMenu {
                    remote,
                    dropped,
                    connecting: coming_back,
                    overview: host.overview(),
                    now,
                    go: Rc::new(move |id, apart, _, _| going.go(id, None, apart)),
                    reconnect: Rc::new(move |_, _| reconnecting.elsewhere.reconnect(&window)),
                    connect: Rc::new(move |_, cx| connecting.connect_dialog(&connects, cx)),
                    manage: Rc::new(move |_, cx| managing.manage(&manages, true, cx)),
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
                                Rc::new(move |_, cx| show.connect_dialog(&on, cx));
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
        let Some(frame) = self.front(cx).map(|window| window.frame) else {
            return;
        };
        let (on, view) = {
            let frame = frame.read(cx);
            (frame.shown_id().to_owned(), frame.shown().clone())
        };
        if view.update(cx, |view, cx| view.show_workspaces(cx)) {
            return frame.update(cx, |frame, cx| frame.show_over(None, cx));
        }
        let saved = self.elsewhere.controller().list();
        match saved.is_ok_and(|saved| !saved.is_empty()) {
            true => self.manage(&on, true, cx),
            false => self.connect_dialog(&on, cx),
        }
    }

    /// Shows Connect a workspace over a workspace's window.
    pub(crate) fn connect_dialog(self: &Rc<Shell>, on: &str, cx: &mut App) {
        use althar_window::features::workspaces::manage::WorkspacesHost as _;
        let Some(frame) = self.holding(on, cx).map(|window| window.frame) else {
            return;
        };
        let Some(owner) = self.elsewhere.owner_of(on) else {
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

    /// What every window reads on its workspace, told again: as Manage workspaces opens, for where this computer's
    /// projects are on their code hosts, which is read by then.
    fn report_projects(&self, cx: &App) {
        let windows: Vec<_> = (self.os_windows().iter())
            .flat_map(|window| window.views(cx))
            .collect();
        for (id, window) in windows {
            self.report_of(&id, &window, cx);
        }
    }

    /// What a window reads on its workspace, told as it changes, so every window draws each workspace by its projects
    /// and what waits there (`WorkspaceReport`).
    fn report_of(&self, id: &str, window: &Entity<WindowView>, cx: &App) {
        let Some(owner) = self.elsewhere.owner_of(id) else {
            return;
        };
        let window = window.read(cx);
        let Some(projects) = window.projects_of(id) else {
            return;
        };
        // Only this computer's projects say where their code is: another workspace's are cloned there already.
        let reads = (id == HERE)
            .then(|| Some(window.live()?.read(cx).workspace().reads().clone()))
            .flatten();
        let told: Vec<serde_json::Value> = projects
            .iter()
            .map(|project| {
                let mut told = serde_json::json!({
                    "id": project.id,
                    "name": project.name,
                    "ink": project.ink,
                    "working": project.working.0.max(0.0) as u64,
                    "yours": project.yours.0.max(0.0) as u64,
                });
                if let Some(reads) = &reads {
                    // As read so far, and read for the next time it's told.
                    let read = althar_client::reads::keys::repositories(&project.id);
                    reads.read_ahead(&read);
                    let remotes = reads
                        .get::<Vec<althar_contract::ProjectRepository>>(&read.key)
                        .map(|repositories| {
                            althar_window::features::workspaces::report::remotes_of(&repositories)
                        })
                        .unwrap_or_default();
                    told["remotes"] = serde_json::json!(remotes);
                }
                told
            })
            .collect();
        let told = serde_json::json!(told);
        if self.reported.borrow().get(id) == Some(&told) {
            return;
        }
        if let Err(why) = self.elsewhere.controller().report(owner, &told) {
            eprintln!("a window's projects weren't told: {why}");
        }
        (self.reported.borrow_mut()).insert(id.to_owned(), told);
    }

    /// This computer's own MCP servers and skills, for a window on a saved workspace elsewhere.
    fn tools_here(
        &self,
        id: &str,
        cx: &AsyncApp,
    ) -> Option<Rc<dyn althar_window::host::ToolsHere>> {
        let one = self.elsewhere.saved_of(id)?;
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
        activation::handed(&arguments);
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
        // A draft is this computer's, as is why it can't be followed: its window comes forward, whatever workspace shows.
        match &does {
            LinkDoes::Open(_) => self.forward_here(cx),
            _ => self.forward(cx),
        }
        let LinkDoes::Open(link) = does else {
            return;
        };
        self.on_here(
            move |view, cx| {
                view.update(cx, |view, cx| match link {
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
                });
            },
            cx,
        );
    }

    /// What the services told the window's thread.
    fn told(self: &Rc<Shell>, told: Told, cx: &mut App) {
        match told {
            // A notification clicked opens its thread in its workspace's window, brought forward out from behind
            // another (Electron's `openThread`, `openWorkspaceThread`): this computer's opened where it has none;
            // another workspace's only where a window is on it still.
            Told::OpenThread {
                workspace,
                thread_id,
            } => {
                let id = if workspace == ATTENTION_HERE {
                    HERE
                } else {
                    &workspace
                };
                let thread = Place::on(id.to_owned(), At::Thread { thread_id });
                if id == HERE {
                    self.forward_here(cx);
                    self.on_here(
                        move |view, cx| view.update(cx, |view, cx| view.go(thread, cx)),
                        cx,
                    );
                } else if let Some(view) = self.view_of(id, cx) {
                    self.reveal(id, cx);
                    view.update(cx, |view, cx| view.go(thread, cx));
                }
            }
            Told::Forward => self.forward(cx),
            // Settings reads both as it draws.
            Told::SystemSaid => cx.refresh_windows(),
            // The Dock's badge, a Mac's; Linux's launcher count is attention's own.
            Told::Badge(count) => dock::badge(count),
            Told::Waiting(count) => {
                if let Some(edge) = self.edge.borrow().clone() {
                    edge.waiting(count, cx);
                }
            }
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

    /// Shows the icon the person chose on the Dock (a Mac's), and Cobalt once a season's icon is over (dock.rs).
    fn show_dock_icon(self: &Rc<Shell>, cx: &mut App) {
        if !althar_shell::system::icons::has_dock() {
            return;
        }
        let now = jiff::Timestamp::now();
        let icon = althar_shell::system::icons::read_app_icon(&Places::here().profile, now);
        dock::wear(icon, cx);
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

    /// What the runtime's host says: this computer's workspace hears it, and what the app does of it besides.
    fn runtime_said(self: &Rc<Shell>, event: RuntimeEvent, cx: &mut App) {
        let gave_up = match &event {
            RuntimeEvent::Exited {
                next: AfterExit::GiveUp,
                code,
                ..
            } => Some(*code),
            _ => None,
        };
        if matches!(event, RuntimeEvent::Said(FromRuntime::RuntimeReady)) {
            pages::look_for_settled(self.services.clone());
        }
        self.here.hear(event, cx);
        if let Some(code) = gave_up {
            self.stopped_for_good(code, cx);
        }
    }

    /// The runtime kept stopping: Althar says so, in the window in front, or one opened to say it in, and quits
    /// (Electron's error box, then `app.quit`).
    fn stopped_for_good(self: &Rc<Shell>, code: Option<i32>, cx: &mut App) {
        if self.quitting.get() {
            return;
        }
        let shell = self.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            // It writes there to see, so never on this thread.
            let detail = cx
                .background_spawn(async move {
                    unstarted::why(&Places::here().profile, code.unwrap_or(-1))
                })
                .await;
            if let Some(window) = shell.window_to_ask_in(cx).await {
                let said = words().main.app.runtime;
                let ok = [PromptButton::ok(words().main.app.updates.ok)];
                let asked = window.update(cx, |_, window, cx| {
                    window.prompt(
                        PromptLevel::Critical,
                        said.stopped_title,
                        Some(&detail),
                        &ok,
                        cx,
                    )
                });
                if let Ok(asked) = asked {
                    let _ = asked.await;
                }
            }
            cx.update(|cx| shell.quit(cx));
        })
        .detach();
    }

    /// Stops the runtime as the person quitting does (every session stopped and recorded, 20 seconds at most), off the
    /// window's thread, then quits: GPUI gives what runs as it quits too little time for it. Asked again meanwhile, it
    /// waits for the first, which quits once the runtime has stopped. Nothing connecting holds the runtime: it stops
    /// wherever it is shared.
    fn quit(self: &Rc<Shell>, cx: &mut App) {
        if self.quitting.replace(true) {
            return;
        }
        instance::quits();
        self.app_quit
            .quitting
            .store(true, std::sync::atomic::Ordering::SeqCst);
        pages::quitting();
        self.chrome.stop();
        self.services.log().info("Althar quitting", &[]);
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
                pages::quit();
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

    /// The app ends, the runtime stopped already where it quit. Where the system ends it without waiting, both are done
    /// here, for as long as the system gives.
    fn ended(&self) {
        self.keep_words();
        self.here.runtime().stop();
    }

    /// This computer's window's drafts, for a link's words and for quitting.
    fn drafts(&self) -> Drafts {
        self.drafts_in(&self.saved)
    }

    fn drafts_in(&self, saved: &Saved) -> Drafts {
        let scope = althar_window::model::Scope::new(self.stores.clone(), || {});
        Drafts::of(saved, &scope)
    }

    /// The last words typed, on the disk before the app goes: drafts are written a moment behind, on a thread.
    fn keep_words(&self) {
        self.drafts().write();
        for saved in self.saved.workspaces() {
            self.drafts_in(&saved).write();
        }
        self.written.wait();
    }
}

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

/// Whose accent Settings › Appearance says: `system`, or Althar's own.
fn accent_source(services: &Services) -> &'static str {
    match services.preferences().now().accent {
        AccentSource::System => "system",
        AccentSource::Althar => "althar",
    }
}

/// The language Althar's words are in, put in use before anything says a word: the person's setting in desktop.json,
/// else the first of the system's languages there are words for (`althar_shell::preferences::language`).
fn language(places: &Places) {
    // While the words are English, dates keep to the system's own way of writing them.
    dates::write_in(dates::shipped_for(
        &prefers().iter().map(String::as_str).collect::<Vec<_>>(),
    ));
    put_in_use(&saved_language(&places.profile));
}

/// The system's languages, most preferred first. A Mac and Windows list the person's themselves; elsewhere the
/// environment does.
fn prefers() -> Vec<String> {
    if cfg!(any(target_os = "macos", target_os = "windows")) {
        sys_locale::get_locales().collect()
    } else {
        system_languages(&|name| std::env::var(name).ok())
    }
}

/// Puts the words of a setting in use, and says which locale that is.
pub(crate) fn put_in_use(setting: &str) -> &'static str {
    let system = prefers();
    let system: Vec<&str> = system.iter().map(String::as_str).collect();
    put_language_in_use(setting, &system)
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

/// The desktop's scheme on a first launch, which kept none: once the portal says it, a moment at most.
fn first_scheme() -> Option<althar_shell::windows::scheme::Scheme> {
    #[cfg(target_os = "linux")]
    return althar_shell::windows::portal::first_scheme(
        althar_shell::windows::scheme::FIRST_SCHEME_WAIT,
    );
    #[cfg(not(target_os = "linux"))]
    None
}

/// How often this thread is asked for a turn, to hear how late it gives one.
const LAG_LOOKS: std::time::Duration = std::time::Duration::from_millis(50);

/// Says in main.log each few seconds in which this thread, which draws every window, ran late (`lag.ts`).
fn watch_lag(log: althar_shell::diagnostics::logs::MainLog, cx: &App) {
    let meter = althar_shell::diagnostics::lag::LagMeter::default();
    meter.watch(log);
    cx.spawn(async move |cx| {
        loop {
            let asked = std::time::Instant::now();
            cx.background_executor().timer(LAG_LOOKS).await;
            meter.ran_late(asked.elapsed().saturating_sub(LAG_LOOKS));
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    #[test]
    fn gives_the_window_manager_althars_icon_at_the_size_x11_takes() {
        let icon = super::window_icon().expect("an icon");
        assert_eq!(icon.dimensions(), (128, 128));
    }
}
