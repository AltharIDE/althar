//! The app's web content (docs/plans/native.md, Webviews): one [`Web`] for every window, its helper started as the
//! first page opens and stopped a little after the last, CEF fetched into the profile's `web` folder the first time
//! (`althar_web::install`), through the shell's network (the system's proxy and certificates).
//!
//! What the runtime asks on the control channel is carried out here, each on a thread of its own, and answered as
//! Electron's main answered it (`main/browser/main.ts`): an agent's call on its owner's page ([`Beside`]), a
//! screenshot offscreen ([`shots`]), the ports no canvas may reach, and the pages of tasks settled. A page an agent
//! opens shows beside its conversation whenever that conversation is on show.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use althar_kit::ActiveTheme as _;
use althar_kit::theme::{Appearance, Theme};
use althar_kit_reads::markdown::{DiagramColours, Diagrams as KitDiagrams, DrawnDiagram};
use althar_shell::diagnostics::processes;
use althar_shell::net;
use althar_shell::places::heic;
use althar_shell::preferences::{CookieKeep as KeptFor, LinksOpen, Preferences};
use althar_shell::resources::or_built;
use althar_shell::runtime::{Answer, Runtime, ToRuntime};
use althar_shell::services::{Services, packaged};
use althar_tokens::Rgba;
use althar_web::addresses::shown_address;
use althar_web::beside::Beside;
use althar_web::canvases::boards::{
    GroundChange, GroundDownload, GroundPart, GroundPin, GroundTool, GroundZoom, boards_at,
};
use althar_web::canvases::drawn::{Download, DownloadFormat, Saves};
use althar_web::canvases::ground::{self, Laid};
use althar_web::canvases::manifest::{artifact_path, file_in, manifest_at};
use althar_web::canvases::shown::Canvases;
use althar_web::canvases::tokens::canvas_tokens;
use althar_web::canvases::views::CanvasTarget;
use althar_web::cookies::{CookieKeep, owner_of_str};
use althar_web::diagrams::{Diagrams, Face};
use althar_web::install::{CDN, Installer, State, Why, this_pin, url_of};
use althar_web::process::Launch;
use althar_web::protocol::PageId;
use althar_web::shots;
use althar_web::tunnels::Way;
use althar_web::viewer::{Bytes, Made, Viewed};
use althar_web::web::Web;
use althar_web_view::{Act, CanvasPage, Docked, FilePage, PageComments, PagePane, PageView};
use althar_window::features::browser::host::{
    CanvasAt, CanvasDownload, CanvasHand, CanvasNews, CanvasPlace, CanvasPointed, FileAt,
    HearsCanvas, OpensApp, PageHost, ShownBefore, set_page_host,
};
use althar_window::features::browser::opener::{Links, PageRun};
use althar_window::features::browser::pages::{Origin, Pages as ShownPages, Where};
use althar_window::features::canvases::actions::DownloadFormat as Format;
use althar_window::features::canvases::model::{BoardPart, BoardsKey, Pin};
use althar_window::navigation::{At, Place};
use althar_window::shared::cards::run_of::RunOpen;
use althar_window::shared::composer::picked::{Picked, Rect};
use althar_window::shared::files::shown::name_of;
use althar_window::shared::items::images::picture_url;
use althar_window::shared::items::images::{PictureType, ReadImage};
#[cfg(feature = "test-hooks")]
use althar_window::views::TaskScreen;
use althar_window::views::WindowView;
use althar_words::words;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use gpui_kit::{
    AnyView, App, AppContext, AsyncApp, Entity, Global, PathKind, PathPromptOptions, SharedString,
    Task, WeakEntity, Window,
};
use sha2::{Digest as _, Sha256};

use crate::control::PagesAsk;
use crate::conversation::Conversation;
use crate::page_comments::of_draft;
use crate::page_runs::PageRuns;
use crate::window_host::{a_folder, picking};

/// Althar's tokens, which a canvas may read at `/.althar/tokens.css`.
const TOKENS: &str = include_str!("../../../../../packages/ui/src/styles/tokens.css");
const NIGHT: &str = include_str!("../../../../../packages/ui/src/styles/dark.css");

/// The app's web content, as the window reaches it.
pub struct Pages {
    #[cfg_attr(
        not(feature = "test-hooks"),
        expect(dead_code, reason = "read by the driver's page commands")
    )]
    pub web: Web,
}

impl Global for Pages {}

/// What the control channel reaches, off the window's thread.
struct Core {
    web: Web,
    data: PathBuf,
    /// The agents' pages, where the in-page driver was found.
    beside: Option<Beside>,
    canvases: Canvases,
    /// What draws a thread's mermaid diagrams, where its script was found.
    diagrams: Option<Diagrams>,
    listening: Mutex<Vec<u16>>,
    /// Told as an agent's page opens or goes, for the window to show it.
    shown: Mutex<Option<async_channel::Sender<Shown>>>,
}

static CORE: OnceLock<Core> = OnceLock::new();

/// An owner's page opened (`Some`) or gone (`None`), for the window.
type Shown = (String, Option<PageId>);

/// The in-page driver: the one a packaged app carries, else `ALTHAR_OVERLAY`'s, else the desktop's build.
fn overlay() -> Option<String> {
    let given = std::env::var_os("ALTHAR_OVERLAY")
        .filter(|_| !packaged())
        .map(PathBuf::from);
    std::fs::read_to_string(given.unwrap_or_else(|| or_built("overlay/overlay.js"))).ok()
}

/// Has every page make no sound, a browser's, an output's and a worker's run's alike, until what it gives is dropped:
/// while the person dictates.
pub fn hush() -> Option<althar_web::web::Hushed> {
    CORE.get().map(|core| core.web.hush())
}

/// Sets up web content for the profile; nothing starts until a page opens.
pub fn set_up(profile: &Path, cx: &mut App) {
    let core = CORE.get_or_init(|| {
        let data = profile.to_owned();
        let cache = data.join("web").join("cache");
        let program = Launch::beside_this(PathBuf::new(), PathBuf::new()).program;
        let web = Web::new(program, cache, std::process::id().to_string());
        web.on_exit(|exited| match exited {
            Ok(status) => processes::stopped(processes::PAGES, status),
            Err(error) => processes::not_started(processes::PAGES, &error),
        });
        // A Linux desktop's proxy script is run here, for the app's own requests too.
        let runs = web.clone();
        net::run_scripts_by(move |script, address| althar_web::pac::run(&runs, script, address));
        web.through(net::ways_for, net::over_tls);
        if let Some(dir) = installer(&data).and_then(|installer| installer.installed()) {
            web.set_cef(dir);
        }
        if let Some(old) = installer(&data) {
            std::thread::spawn(move || old.sweep());
        }
        let beside = overlay().map(|overlay| Beside::new(web.clone(), overlay));
        if let Some(beside) = &beside {
            beside.on_change(Arc::new(|owner: &str, page| {
                if let Some(core) = CORE.get()
                    && let Some(shown) = core.shown.lock().ok().and_then(|shown| shown.clone())
                {
                    let _ = shown.send_blocking((owner.to_owned(), page));
                }
            }));
        }
        let canvases = Canvases::new(
            web.clone(),
            data.join("artifacts"),
            canvas_tokens(TOKENS, NIGHT),
        );
        let diagrams = Some(or_built("overlay/diagram.js"))
            .filter(|script| script.is_file())
            .map(|script| Diagrams::new(web.clone(), script, diagram_faces()));
        Core {
            web,
            canvases,
            diagrams,
            data,
            beside,
            listening: Mutex::new(Vec::new()),
            shown: Mutex::new(None),
        }
    });
    cx.set_global(Pages {
        web: core.web.clone(),
    });
    althar_web_view::share_clipboard(&core.web, cx);
    // Pages and canvases are light or dark as Althar is.
    core.web.set_dark(is_dark(cx));
    cx.observe_global::<Theme>(|cx| {
        if let Some(core) = CORE.get() {
            core.web.set_dark(is_dark(cx));
        }
    })
    .detach();
    hear_engine(cx);
    crate::stills::set_up(profile, cx);
    if core.diagrams.is_some() {
        draw_diagrams(cx);
    }
}

fn is_dark(cx: &App) -> bool {
    cx.global::<Theme>().appearance == Appearance::Dark
}

/// The faces a diagram's words are measured in, at the weights mermaid sets.
fn diagram_faces() -> Vec<Face> {
    [400, 500, 600, 700]
        .into_iter()
        .filter_map(|weight| Some((weight, althar_kit::fonts::file("Inter Variable", weight)?)))
        .collect()
}

/// A diagram's colours, as the page that draws it takes them.
fn colours_of(colours: &DiagramColours) -> serde_json::Value {
    let css = |colour: Rgba| {
        let [r, g, b, a] = colour.bytes();
        if a == 255 {
            format!("#{r:02x}{g:02x}{b:02x}")
        } else {
            format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
        }
    };
    serde_json::json!({
        "dark": colours.dark,
        "paper": css(colours.paper),
        "fill": css(colours.fill),
        "edge": css(colours.edge),
        "ink": css(colours.ink),
        "ink2": css(colours.ink2),
        "line": css(colours.line),
        "fill2": css(colours.fill2),
        "fill3": css(colours.fill3),
    })
}

/// Has the web helper draw the diagrams a thread shows, off the window's thread.
fn draw_diagrams(cx: &mut App) {
    KitDiagrams::set(
        move |source, colours, scale, cx| {
            let colours = colours_of(&colours);
            let (tell, told) = async_channel::bounded(1);
            // A thread of its own: it waits on a page, and on CEF the first time.
            let _ = std::thread::Builder::new()
                .name("diagram".into())
                .spawn(move || {
                    let _ = tell.send_blocking(draw_diagram(&source, &colours, scale));
                });
            cx.background_executor().spawn(async move {
                told.recv()
                    .await
                    .unwrap_or_else(|_| Err("The diagram's thread didn't start.".into()))
            })
        },
        cx,
    );
    KitDiagrams::get_ready_by(
        |scale, _| {
            let _ = std::thread::Builder::new()
                .name("diagram-ready".into())
                .spawn(move || ready_to_draw(scale));
        },
        cx,
    );
}

/// Opens the page that draws diagrams for one that is coming.
fn ready_to_draw(scale: f32) {
    if let Some(core) = CORE.get()
        && let Some(diagrams) = core.diagrams.as_ref()
        && ensure_cef(core).is_ok()
    {
        diagrams.ready(scale);
    }
}

fn draw_diagram(
    source: &str,
    colours: &serde_json::Value,
    scale: f32,
) -> Result<DrawnDiagram, SharedString> {
    let Some((core, diagrams)) = CORE
        .get()
        .and_then(|core| Some((core, core.diagrams.as_ref()?)))
    else {
        return Err("Nothing here draws diagrams.".into());
    };
    ensure_cef(core)?;
    let drawn = diagrams.draw(source, colours, scale)?;
    serde_json::from_value(drawn).map_err(|why| why.to_string().into())
}

/// Has pages reach runs on workers through this computer's runtime.
pub fn reach_through(runtime: Arc<Runtime>) {
    if let Some(beside) = CORE.get().and_then(|core| core.beside.as_ref()) {
        beside.set_tunnels(crate::tunnels::tunnels(runtime));
    }
}

/// What fetches CEF into `data`, where this platform has one.
pub(crate) fn installer(data: &Path) -> Option<Installer> {
    let pin = this_pin()?.clone();
    let cdn = std::env::var("ALTHAR_CEF_CDN").unwrap_or_else(|_| CDN.to_owned());
    let agent = net::agent_for(&url_of(&cdn, &pin), None);
    Some(Installer {
        data: data.to_owned(),
        pin,
        cdn,
        agent,
    })
}

fn answer_of(done: Result<serde_json::Value, String>) -> Answer {
    match done {
        Ok(value) => Answer {
            value: Some(value),
            error: None,
        },
        Err(error) => Answer {
            value: None,
            error: Some(error),
        },
    }
}

/// Carries out what the runtime asked, on a thread of its own, and answers it.
pub fn hear(ask: PagesAsk, runtime: Arc<Runtime>) {
    let Some(core) = CORE.get() else {
        // Asked before they are set up: answered in words all the same, as nothing else would.
        let not_yet = || answer_of(Err("Althar’s pages aren’t ready yet.".into()));
        match ask {
            PagesAsk::Page { request_id, .. } => {
                let answer = not_yet();
                runtime.post(ToRuntime::PageDone { request_id, answer });
            }
            PagesAsk::Shot { request_id, .. } => {
                let answer = not_yet();
                runtime.post(ToRuntime::ScreenshotTaken { request_id, answer });
            }
            _ => {}
        }
        return;
    };
    match ask {
        PagesAsk::Listening(ports) => {
            core.web.keep_from_canvases(ports.iter().copied());
            *core
                .listening
                .lock()
                .unwrap_or_else(|poison| poison.into_inner()) = ports
        }
        PagesAsk::Settled(owners) => {
            if let Some(beside) = &core.beside {
                beside.settle(&owners);
            }
        }
        PagesAsk::PageCancel(request_id) => {
            if let Some(gave_up) = going().remove(&request_id) {
                gave_up.store(true, Ordering::SeqCst);
            }
        }
        PagesAsk::Page {
            request_id,
            owner,
            call,
        } => {
            let gave_up = Arc::new(AtomicBool::new(false));
            // Said twice, it is done once: the first is under way.
            match going().entry(request_id.clone()) {
                std::collections::hash_map::Entry::Occupied(_) => return,
                std::collections::hash_map::Entry::Vacant(free) => {
                    free.insert(gave_up.clone());
                }
            }
            let _ = std::thread::Builder::new()
                .name("page-call".into())
                .spawn(move || {
                    let done = match (&core.beside, ensure_cef(core)) {
                        (_, Err(why)) => Err(why),
                        (None, _) => {
                            Err("Althar's in-page driver is missing from this build".into())
                        }
                        (Some(beside), Ok(())) => beside.call_unless(&owner, &call, &gave_up),
                    };
                    going().remove(&request_id);
                    // Nobody waits for the answer.
                    if gave_up.load(Ordering::SeqCst) {
                        return;
                    }
                    runtime.post(ToRuntime::PageDone {
                        request_id,
                        answer: answer_of(done),
                    });
                });
        }
        PagesAsk::Shot { request_id, shot } => {
            let _ = std::thread::Builder::new()
                .name("screenshot".into())
                .spawn(move || {
                    let done = shot_by(core, shot);
                    runtime.post(ToRuntime::ScreenshotTaken {
                        request_id,
                        answer: answer_of(done),
                    });
                });
        }
    }
}

/// Takes the screenshot asked for. Blocking.
fn shot_by(core: &Core, shot: serde_json::Value) -> Result<serde_json::Value, String> {
    ensure_cef(core)?;
    let shot: shots::Shot = serde_json::from_value(shot)
        .map_err(|why| format!("Althar couldn't read the screenshot asked for: {why}"))?;
    let listening = core
        .listening
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .clone();
    let taken = shots::take(&core.web, &shot, &listening, shots::WITHIN)?;
    serde_json::to_value(taken).map_err(|why| why.to_string())
}

/// A screenshot as the runtime asks for one, for the test hooks. Blocking.
#[cfg(feature = "test-hooks")]
pub fn shoot(shot: serde_json::Value) -> Result<serde_json::Value, String> {
    shot_by(CORE.get().ok_or("no web content")?, shot)
}

/// Althar listens on a port from now on, for the test hooks.
#[cfg(feature = "test-hooks")]
pub fn listens(port: u16) {
    if let Some(core) = CORE.get() {
        core.web.keep_from_canvases([port]);
        (core.listening.lock())
            .unwrap_or_else(|poison| poison.into_inner())
            .push(port);
    }
}

/// A page confined to one run on a worker, its tunnel's `ways` its own; none where this computer has no engine for it.
pub fn confined(url: String, ways: Vec<Way>, cx: &mut App) -> Option<Entity<PageView>> {
    let core = CORE.get()?;
    let installer = installer(&core.data);
    if !core.web.has_cef() && installer.is_none() {
        return None;
    }
    let web = core.web.clone();
    Some(cx.new(|cx| PageView::new(web, url, None, installer, cx).confined(ways)))
}

/// Why a page [`confined`] gives none for isn't there, as its window says.
pub fn no_engine() -> &'static str {
    Why::Unsupported.words()
}

/// The calls under way, by the runtime's request, each with whether the runtime gave up on it.
fn going() -> std::sync::MutexGuard<'static, HashMap<String, Arc<AtomicBool>>> {
    static GOING: OnceLock<Mutex<HashMap<String, Arc<AtomicBool>>>> = OnceLock::new();
    let going = GOING.get_or_init(Mutex::default);
    going.lock().unwrap_or_else(|poison| poison.into_inner())
}

/// CEF, fetched first where it isn't there yet (blocking, on the call's own thread).
fn ensure_cef(core: &Core) -> Result<(), String> {
    if core.web.has_cef() {
        return Ok(());
    }
    fetch_cef(core, &mut |_| ())
}

/// Fetches CEF (blocking), saying how it stands as it comes: to `told`, and in words to whatever on show waits on it.
fn fetch_cef(core: &Core, told: &mut dyn FnMut(State)) -> Result<(), String> {
    let installer = installer(&core.data).ok_or_else(|| Why::Unsupported.words())?;
    let fetched = installer.install(&mut |state| {
        say_engine(Some(&state));
        told(state);
    });
    say_engine(None);
    core.web.set_cef(fetched.map_err(|why| why.words())?);
    Ok(())
}

/// Tells the window's thread how the engine's download stands; with none, that it is over.
static SAYS_ENGINE: OnceLock<async_channel::Sender<Option<SharedString>>> = OnceLock::new();

fn say_engine(state: Option<&State>) {
    let said = &althar_words::words().app.projects.page_view.engine;
    let came = state.and_then(State::fraction);
    let percent = came.map(|came| f64::from((came * 100.).floor()));
    let words = percent.map(|percent| match state {
        Some(State::Unpacking { .. }) => said.unpacking(percent).into(),
        _ => said.downloading(percent).into(),
    });
    if let Some(says) = SAYS_ENGINE.get() {
        let _ = says.try_send(words);
    }
}

/// Hears [`say_engine`] on the window's thread, for the app's life.
fn hear_engine(cx: &mut App) {
    let (says, said) = async_channel::unbounded();
    if SAYS_ENGINE.set(says).is_err() {
        return;
    }
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Ok(mut words) = said.recv().await {
            // Only how it stands now matters: the megabytes said meanwhile are past.
            while let Ok(later) = said.try_recv() {
                words = later;
            }
            cx.update(|cx| althar_kit::engine::says(words, cx));
        }
    })
    .detach();
}

/// Whether the engine is there, or none is made for this computer: nothing to fetch ahead.
pub fn needs_no_engine() -> bool {
    CORE.get()
        .is_none_or(|core| core.web.has_cef() || this_pin().is_none())
}

/// Fetches the engine before anything needs it. Blocking. One that fails says so to whoever first needs it, not now.
pub fn fetch_ahead() {
    if let Some(core) = CORE.get() {
        let _ = ensure_cef(core);
    }
}

/// Shows an agent's page beside its conversation whenever that conversation is on show, for the window's life.
pub fn show_beside(view: Entity<WindowView>, cx: &mut App) {
    let Some(core) = CORE.get() else { return };
    // Where each page showed is kept past the app: those it no longer has are forgotten.
    let beside = core.beside.clone();
    (view.read(cx).pages())
        .keep_only(|owner| (beside.as_ref()).is_some_and(|beside| beside.has(owner)));
    cx.set_global(PageTabs {
        view: view.downgrade(),
        panes: HashMap::new(),
    });
    if let Some(beside) = &core.beside {
        beside.set_window(true);
        // A sign-in an agent asks a page for goes to the person's browser.
        let (outside, asked) = async_channel::unbounded::<String>();
        beside.set_outside(Arc::new(move |address: &str| {
            let _ = outside.try_send(address.to_owned());
        }));
        cx.spawn(async move |cx: &mut AsyncApp| {
            while let Ok(address) = asked.recv().await {
                cx.update(|cx| althar_kit::links::outside(&address, cx));
            }
        })
        .detach();
    }
    let (tell, told) = async_channel::unbounded();
    *core
        .shown
        .lock()
        .unwrap_or_else(|poison| poison.into_inner()) = Some(tell);
    // Neither keeps the window's view past the window: each ends once it is gone.
    let (view, shown) = (view.downgrade(), view.downgrade());
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Ok((owner, page)) = told.recv().await {
            let Some(view) = view.upgrade() else { return };
            cx.update(|cx| attach(&view, &owner, page, cx));
        }
    })
    .detach();
    // Whose conversation is on show, or page in a tab of its own, as the pages need it: one on show stays awake (and
    // one asleep wakes), one hidden may sleep past the few kept, and a page comes back beside its conversation as it
    // shows again.
    cx.spawn(async move |cx: &mut AsyncApp| {
        // Whose page, and whether in a tab of its own.
        let mut was: Option<(String, bool)> = None;
        loop {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(200))
                .await;
            let view = shown.upgrade();
            let closed = view.is_none();
            let now = view.and_then(|view| {
                cx.update(|cx| {
                    let owner = owner_on_show(&view, cx)?;
                    let tabbed = view.read(cx).page_tab(cx).is_some();
                    Some((owner, tabbed))
                })
            });
            // Its window closed with none beside it on show.
            if closed && was.is_none() {
                return;
            }
            if now == was {
                continue;
            }
            let Some(beside) = CORE.get().and_then(|core| core.beside.clone()) else {
                return;
            };
            let (before, after) = (was.take(), now.clone());
            was = now;
            // Off the window's thread: waking a page may start the helper.
            let woke = cx
                .background_executor()
                .spawn(async move {
                    if let Some((before, _)) = before
                        && (after.as_ref()).is_none_or(|(after, _)| *after != before)
                    {
                        beside.shown(&before, false);
                    }
                    after.and_then(|(after, tabbed)| {
                        beside.set_tabbed(&after, tabbed);
                        beside.shown(&after, true);
                        beside.page_of(&after).map(|page| (after, page))
                    })
                })
                .await;
            if let (Some((owner, page)), Some(shown)) = (woke, shown.upgrade()) {
                cx.update(|cx| {
                    // In its tab, its pane draws the page that woke.
                    if shown.read(cx).page_tab(cx).is_some() {
                        if let Some(pane) = tabbed_pane(&owner, cx) {
                            pane.update(cx, |pane, cx| pane.watch(cx));
                        }
                        return;
                    }
                    // Not one the person took away from beside it.
                    let placed = shown.read(cx).pages().place_of(&owner);
                    let bare = placed == Some(Where::Beside)
                        && Conversation::shown(&shown, cx)
                            .is_some_and(|shown| shown.beside(cx).is_none());
                    if bare {
                        attach(&shown, &owner, Some(page), cx);
                    }
                });
            }
        }
    })
    .detach();
}

/// Althar is quitting: a call of an agent's hears that the page is going, while its session is stopped.
pub fn quitting() {
    if let Some(beside) = CORE.get().and_then(|core| core.beside.as_ref()) {
        beside.set_quitting();
    }
}

/// Althar quits, the runtime stopped: what pages keep only until then goes. Blocking.
pub fn quit() {
    if let Some(beside) = CORE.get().and_then(|core| core.beside.as_ref()) {
        beside.quit();
    }
}

/// How long the runtime may take to say which owners are over.
const SETTLED_WITHIN: std::time::Duration = std::time::Duration::from_secs(30);

/// The runtime is ready: what pages kept for tasks settled while Althar wasn't running goes, off the window's thread.
pub fn look_for_settled(services: Arc<Services>) {
    let Some(beside) = CORE.get().and_then(|core| core.beside.clone()) else {
        return;
    };
    let _ = std::thread::Builder::new()
        .name("althar-pages-settled".into())
        .spawn(move || {
            let owners = beside.owners_kept();
            if !owners.is_empty() && beside.knows_keep() {
                beside.settle(&services.settled_among(owners, SETTLED_WITHIN));
            }
        });
}

/// Althar's window went: agents drive no page until one opens again.
pub fn window_closed() {
    if let Some(beside) = CORE.get().and_then(|core| core.beside.as_ref()) {
        beside.set_window(false);
    }
}

/// Whose page the window has on show: the one in the tab on show, else its conversation's, where it is beside it and the
/// conversation is the face shown.
fn owner_on_show(view: &Entity<WindowView>, cx: &App) -> Option<String> {
    let view_now = view.read(cx);
    if let Some(owner) = view_now.page_tab(cx) {
        return Some(owner);
    }
    let shown = Conversation::shown(view, cx).filter(|shown| shown.talks(cx))?;
    let owner = shown.owner(cx);
    (view_now.pages().place_of(&owner) == Some(Where::Beside)).then_some(owner)
}

/// The pane beside a task's conversation, where it is a page's.
#[cfg(feature = "test-hooks")]
pub fn pane_of(thread: &Entity<TaskScreen>, cx: &App) -> Option<Entity<PagePane>> {
    Conversation::Task(thread.clone()).pane(cx)
}

/// The pane for `owner`'s page beside its conversation: the one there already, else a new one put there.
fn pane_beside(shown: &Conversation, owner: &str, cx: &mut App) -> Option<Entity<PagePane>> {
    if let Some(pane) = (shown.pane(cx)).filter(|pane| pane.read(cx).owner() == owner) {
        return Some(pane);
    }
    let beside = CORE.get()?.beside.clone()?;
    let kind = owner_of_str(owner)?.kind;
    let (clears, leaves) = (shown.clears(), shown.clears());
    let runs = PageRuns::made(shown, owner, cx);
    let (closed, tabbed) = (owner.to_owned(), owner.to_owned());
    let comments = comments_of(&shown.origin(cx), cx);
    let pane = cx.new(|cx| {
        let pane = PagePane::new(beside, owner.to_owned(), kind, cx)
            .on_change_keep(|_, cx| to_browser_settings(cx))
            .on_close(move |_, cx| {
                clears(cx);
                if let Some(tabs) = PageTabs::of(cx) {
                    tabs.pages(cx).forget(&closed);
                }
            })
            // Its history and its session go with it: the page is the app's, wherever it shows.
            .docked(Docked::Beside, move |_, cx| {
                if let Some(tabs) = PageTabs::of(cx) {
                    tabs.pages(cx).place(&tabbed, Where::Tab, None);
                    leaves(cx);
                    tabs.shows(&tabbed, cx);
                }
            });
        let pane = match comments {
            Some(comments) => pane.commented(comments, cx),
            None => pane,
        };
        runs.on(pane, cx)
    });
    if !shown.set_beside(Some(pane.clone().into()), cx) {
        return None;
    }
    if let Some(tabs) = PageTabs::of(cx) {
        let origin = shown.origin(cx);
        tabs.pages(cx).place(owner, Where::Beside, Some(origin));
        cx.global_mut::<PageTabs>().panes.remove(owner);
    }
    Some(pane)
}

/// How long pages keep their cookies, as the person set it.
fn keep_of(preferences: &Preferences) -> CookieKeep {
    match preferences.now().browser_cookies {
        KeptFor::Page => CookieKeep::Page,
        KeptFor::Quit => CookieKeep::Quit,
        KeptFor::Task => CookieKeep::Task,
        KeptFor::Site => CookieKeep::Site,
    }
}

/// Settings › Browser, where how long pages keep their cookies is set.
fn to_browser_settings(cx: &mut App) {
    if let Some(tabs) = PageTabs::of(cx) {
        tabs.0
            .update(cx, |view, cx| view.go(Place::settings("browser"), cx));
    }
}

/// The comments that wait in the conversation a page came from.
fn comments_of(origin: &Origin, cx: &App) -> Option<Rc<dyn PageComments>> {
    let tabs = PageTabs::of(cx)?;
    let draft = match origin {
        Origin::Task { draft, .. } | Origin::Project { draft, .. } => draft.clone(),
    };
    Some(of_draft(tabs.0.read(cx).comments()?, draft))
}

/// The pages in tabs of their own, each with its pane.
struct PageTabs {
    view: WeakEntity<WindowView>,
    panes: HashMap<String, Entity<PagePane>>,
}

impl Global for PageTabs {}

/// The window its tabs are in.
struct Tabbed(Entity<WindowView>);

impl PageTabs {
    fn of(cx: &App) -> Option<Tabbed> {
        cx.try_global::<PageTabs>()?.view.upgrade().map(Tabbed)
    }

    /// The pane that draws `owner`'s page in its tab.
    fn pane(owner: &str, cx: &mut App) -> Option<Entity<PagePane>> {
        let tabs = PageTabs::of(cx)?;
        if let Some(pane) = cx.global::<PageTabs>().panes.get(owner) {
            return Some(pane.clone());
        }
        let beside = CORE.get()?.beside.clone()?;
        // One asleep wakes as its tab is gone to.
        if !beside.has(owner) {
            return None;
        }
        let kind = owner_of_str(owner)?.kind;
        let pages = tabs.pages(cx);
        let (closes, docks) = (pages.clone(), pages);
        let (closed, docked) = (owner.to_owned(), owner.to_owned());
        let origin = tabs.pages(cx).origin_of(owner);
        let comments = origin.and_then(|origin| comments_of(&origin, cx));
        let pane = cx.new(|cx| {
            let pane = PagePane::new(beside, owner.to_owned(), kind, cx)
                .on_change_keep(|_, cx| to_browser_settings(cx))
                .on_close(move |_, _| closes.forget(&closed))
                .docked(Docked::Tab, move |_, _| {
                    docks.place(&docked, Where::Beside, None)
                });
            match comments {
                Some(comments) => pane.commented(comments, cx),
                None => pane,
            }
        });
        // Its tab says its title as it comes.
        let view = tabs.0.downgrade();
        cx.observe(&pane, move |_, cx| {
            let _ = view.update(cx, |_, cx| cx.notify());
        })
        .detach();
        let panes = &mut cx.global_mut::<PageTabs>().panes;
        panes.insert(owner.to_owned(), pane.clone());
        Some(pane)
    }
}

impl Tabbed {
    fn pages(&self, cx: &App) -> ShownPages {
        self.0.read(cx).pages()
    }

    /// Goes to the page's tab.
    fn shows(&self, owner: &str, cx: &mut App) {
        let owner = owner.to_owned();
        self.0.update(cx, |view, cx| {
            let workspace = view.navigator().asked().workspace.clone();
            view.go(Place::on(workspace, At::Page { owner }), cx);
        });
    }
}

/// Puts the owner's page beside the conversation on show, where that conversation is the owner's; a page gone takes
/// its pane with it.
fn attach(view: &Entity<WindowView>, owner: &str, page: Option<PageId>, cx: &mut App) {
    // One that closed (its task settled) takes its tab with it, whatever conversation is on show.
    if page.is_none() && cx.has_global::<PageTabs>() {
        let pages = view.read(cx).pages();
        if pages.place_of(owner) == Some(Where::Tab) {
            pages.forget(owner);
        }
        cx.global_mut::<PageTabs>().panes.remove(owner);
    }
    let Some(shown) = Conversation::shown(view, cx).filter(|shown| shown.is_of(owner, cx)) else {
        return;
    };
    // One in a tab of its own is left there.
    let tabbed = PageTabs::of(cx).and_then(|tabs| tabs.pages(cx).place_of(owner));
    match page {
        Some(_) if tabbed == Some(Where::Tab) => {}
        Some(_) => {
            if let Some(pane) = pane_beside(&shown, owner, cx) {
                pane.update(cx, |pane, cx| pane.watch(cx));
            }
        }
        None => {
            if (shown.pane(cx)).is_some_and(|pane| pane.read(cx).owner() == owner) {
                shown.set_beside(None, cx);
            }
        }
    }
}

/// Opens an address beside the conversation on show at the person's word, on its owner's page (a task's or a
/// project's id), as a link in the conversation or an address typed opens one: the pane shows at once, the browser
/// engine is fetched first where it isn't there yet, and the page goes there. `None` where the owner gets no page.
#[cfg(feature = "test-hooks")]
pub fn open_beside(
    thread: &Entity<TaskScreen>,
    url: String,
    owner: &str,
    cx: &mut App,
) -> Option<Entity<PagePane>> {
    open_on(&Conversation::Task(thread.clone()), url, owner, cx)
}

fn open_on(
    shown: &Conversation,
    url: String,
    owner: &str,
    cx: &mut App,
) -> Option<Entity<PagePane>> {
    let core = CORE.get()?;
    let pane = pane_beside(shown, owner, cx)?;
    pane.update(cx, |pane, cx| pane.set_unopened(None, cx));
    let again: Act = {
        let (shown, url, owner) = (shown.clone(), url.clone(), owner.to_owned());
        Rc::new(move |_, cx| {
            open_on(&shown, url.clone(), &owner, cx);
        })
    };
    let (shown, owner) = (pane.downgrade(), owner.to_owned());
    let closes = (core.beside.as_ref()).map_or(0, |beside| beside.closes(&owner));
    cx.spawn(async move |cx: &mut AsyncApp| {
        // The engine's download, said as it comes: off the window's thread, its progress heard on it.
        let (tell, told) = async_channel::unbounded::<f32>();
        let opening = cx.background_executor().spawn(async move {
            let cef = if core.web.has_cef() {
                Ok(())
            } else {
                fetch_cef(core, &mut |state| {
                    if let Some(fraction) = state.fraction() {
                        let _ = tell.send_blocking(fraction);
                    }
                })
            };
            cef.and_then(|()| match &core.beside {
                Some(beside) => (beside.person_open_after(&owner, &url, closes)).map(|_| ()),
                None => Err("Althar's in-page driver is missing from this build".into()),
            })
        });
        let fetching = shown.clone();
        let progress = cx.spawn(async move |cx: &mut AsyncApp| {
            while let Ok(fraction) = told.recv().await {
                let _ = fetching.update(cx, |pane, cx| pane.set_fetching(Some(fraction), cx));
            }
        });
        let opened = opening.await;
        progress.await;
        let _ = shown.update(cx, |pane, cx| {
            pane.set_fetching(None, cx);
            if let Err(why) = opened {
                pane.set_unopened(Some((why.into(), again)), cx);
            }
            pane.watch(cx);
        });
    })
    .detach();
    Some(pane)
}

/// What opens a page from a conversation, as the window's screens ask it (`features::browser`).
struct Opening {
    view: WeakEntity<WindowView>,
    preferences: Arc<Preferences>,
}

impl Opening {
    /// The page beside the conversation on show.
    fn beside_now(&self, cx: &App) -> Option<Entity<PagePane>> {
        Conversation::shown(&self.view.upgrade()?, cx)?.pane(cx)
    }
}

/// The page on show: in the tab on show, else beside the conversation.
#[cfg(feature = "test-hooks")]
pub fn on_show(view: &Entity<WindowView>, cx: &mut App) -> Option<Entity<PagePane>> {
    match view.read(cx).page_tab(cx) {
        Some(owner) => tabbed_pane(&owner, cx),
        None => Conversation::shown(view, cx)?.pane(cx),
    }
}

/// The pane of `owner`'s page, where it shows in its tab.
fn tabbed_pane(owner: &str, cx: &mut App) -> Option<Entity<PagePane>> {
    let at = PageTabs::of(cx)?.pages(cx).place_of(owner);
    (at == Some(Where::Tab)).then(|| PageTabs::pane(owner, cx))?
}

impl PageHost for Opening {
    fn links(&self) -> Links {
        match self.preferences.now().browser_links {
            LinksOpen::Local => Links::Local,
            LinksOpen::Beside => Links::Beside,
            LinksOpen::Outside => Links::Outside,
        }
    }

    fn reopen(&self, owner: &str, id: &str, cx: &mut App) {
        let beside = (self.beside_now(cx)).filter(|pane| pane.read(cx).owner() == owner);
        if let Some(pane) = beside.or_else(|| tabbed_pane(owner, cx)) {
            pane.update(cx, |pane, cx| pane.reopen(id, cx));
        }
    }

    fn comment(&self, tab: Option<&str>, window: &mut Window, cx: &mut App) {
        let pane = match tab {
            Some(owner) => tabbed_pane(owner, cx),
            None => self.beside_now(cx),
        };
        if let Some(pane) = pane {
            pane.update(cx, |pane, cx| pane.point(window, cx));
        }
    }

    fn toggle(&self, owner: &str, cx: &mut App) -> bool {
        if (self.beside_now(cx)).is_some_and(|pane| pane.read(cx).owner() == owner) {
            self.hide(owner, cx);
            return true;
        }
        let Some(beside) = CORE.get().and_then(|core| core.beside.clone()) else {
            return false;
        };
        let Some(view) = self.view.upgrade() else {
            return false;
        };
        if !beside.has(owner) {
            return false;
        }
        view.read(cx).pages().place(owner, Where::Beside, None);
        match beside.page_of(owner) {
            Some(page) => attach(&view, owner, Some(page), cx),
            // Asleep, it wakes first, off the window's thread, as that may start the helper.
            None => {
                let (woken, owner) = (owner.to_owned(), owner.to_owned());
                let waking = cx.background_executor().spawn(async move {
                    beside.shown(&woken, true);
                    beside.page_of(&woken)
                });
                cx.spawn(async move |cx: &mut AsyncApp| {
                    if let Some(page) = waking.await {
                        cx.update(|cx| attach(&view, &owner, Some(page), cx));
                    }
                })
                .detach();
            }
        }
        true
    }

    fn hide(&self, owner: &str, cx: &mut App) {
        let shown = (self.view.upgrade()).and_then(|view| Conversation::shown(&view, cx));
        if let Some(shown) = shown
            && (shown.pane(cx)).is_some_and(|pane| pane.read(cx).owner() == owner)
        {
            shown.set_beside(None, cx);
        }
        if let Some(tabs) = PageTabs::of(cx) {
            tabs.pages(cx).hide(owner);
        }
    }

    fn tab(&self, owner: &str, cx: &mut App) -> Option<AnyView> {
        PageTabs::pane(owner, cx).map(Into::into)
    }

    fn title(&self, owner: &str) -> Option<String> {
        let state = CORE.get()?.beside.as_ref()?.state(owner)?;
        let title = state.title.trim();
        let said = if title.is_empty() {
            shown_address(&state.address)
        } else {
            title.to_owned()
        };
        Some(said).filter(|said| !said.is_empty())
    }

    fn close(&self, owner: &str, cx: &mut App) {
        if let Some(beside) = CORE.get().and_then(|core| core.beside.as_ref()) {
            beside.close(owner);
        }
        if cx.has_global::<PageTabs>() {
            cx.global_mut::<PageTabs>().panes.remove(owner);
        }
    }

    fn again(&self, owner: &str, run: &PageRun, address: &str, cx: &mut App) -> bool {
        let Some(runs) = PageRuns::of(owner, cx) else {
            return false;
        };
        runs.runs_again(run.clone(), address, cx);
        true
    }

    fn beside(&self, owner: &str, address: &str, run: Option<&RunOpen>, cx: &mut App) -> bool {
        // This build has no in-page driver, or no engine is made for this computer: the person's browser has it.
        let draws = CORE.get().is_some_and(|core| {
            core.beside.is_some() && (core.web.has_cef() || this_pin().is_some())
        });
        // Pressed in a window on a workspace elsewhere, whose conversation may be this computer's window's too, where it is
        // this computer's own workspace reached from outside: never beside that one, behind it.
        if !draws || !althar_window::views::host(cx).shows_pages() {
            return false;
        }
        let shown = (self.view.upgrade()).and_then(|view| Conversation::shown(&view, cx));
        let Some(shown) = shown.filter(|shown| shown.is_of(owner, cx)) else {
            return false;
        };
        let opened = open_on(&shown, address.to_owned(), owner, cx).is_some();
        if let Some(runs) = PageRuns::of(owner, cx) {
            runs.again.opened(run);
        }
        opened
    }

    fn outside(&self, address: &str, cx: &mut App) {
        // A run on a worker, in a window with no page beside its conversations: a window of its own.
        if althar_window::views::host(cx).open_preview(address, cx) {
            return;
        }
        // As the window it is pressed in may: one on a workspace elsewhere opens only what the web reaches.
        althar_window::views::host(cx).open_thread_link(address);
    }

    fn canvas(
        &self,
        at: CanvasAt,
        before: ShownBefore,
        hears: HearsCanvas,
        cx: &mut App,
    ) -> Option<CanvasPlace> {
        let core = CORE.get()?;
        if !core.web.has_cef() && this_pin().is_none() {
            return None;
        }
        let laid = match at.boards {
            // A canvas of boards whose boards can't be read has nothing to lay out.
            true => Some(Laid {
                script: ground_script()?,
                boards: boards_at(&core.data.join("artifacts"), &at.manifest)?,
                locale: althar_words::locale().tag().to_owned(),
                chip: (at.chip).map(|chip| ground::Chip {
                    title: chip.title,
                    comment: chip.comment,
                }),
                wanted: before,
            }),
            false => None,
        };
        let target = CanvasTarget {
            project_id: at.project_id,
            canvas_id: at.canvas_id,
            version: at.version,
            manifest: at.manifest,
            boards: laid.is_some(),
        };
        #[cfg(feature = "test-hooks")]
        let profile = althar_web::canvases::shown::profile_of(&target.project_id);
        let canvases = core.canvases.clone();
        canvases.set_listening(
            core.listening
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .clone(),
        );
        let ready = move |cx: &mut App| {
            cx.background_executor()
                .spawn(async move { ensure_cef(core) })
        };
        // The page's own, for the board whose Download is pressed in it: known once it is made.
        let drawn: Rc<RefCell<Option<WeakEntity<CanvasPage>>>> = Rc::default();
        let (pressed, downloading) = (drawn.clone(), (canvases.clone(), target.clone()));
        let manifest = target.manifest.clone();
        let page = cx.new(|cx| {
            CanvasPage::new(
                core.web.clone(),
                canvases,
                target,
                laid,
                ready,
                Rc::new(move |news, cx| {
                    if let ground::News::Download(board) = &news {
                        let (canvases, target) = downloading.clone();
                        if let Some(page) = pressed.borrow().clone() {
                            download_board(page, canvases, target, *board, cx);
                        }
                    }
                    if let (ground::News::Drawn, Some(page)) = (&news, pressed.borrow().clone()) {
                        crate::stills::keep(page, manifest.clone(), cx);
                    }
                    if let Some(news) = said_of(news) {
                        hears(news, cx);
                    }
                }),
                cx,
            )
        });
        *drawn.borrow_mut() = Some(page.downgrade());
        #[cfg(feature = "test-hooks")]
        CANVAS.with(|shown| *shown.borrow_mut() = Some((page.downgrade(), profile)));
        Some(CanvasPlace {
            view: page.clone().into(),
            hand: Rc::new(Hand(page)),
        })
    }

    fn viewer(
        &self,
        at: FileAt,
        opens_app: Option<OpensApp>,
        drawn: Rc<dyn Fn(&mut App)>,
        cx: &mut App,
    ) -> Option<AnyView> {
        let core = CORE.get()?;
        let bundle = or_built("viewer");
        if !core.web.has_cef() && this_pin().is_none() || !bundle.join("index.html").is_file() {
            return None;
        }
        let store = core.data.join("artifacts");
        let own_app = opens_app.is_some();
        let asks = move |cx: &mut App| {
            let (store, at) = (store.clone(), at.clone());
            let found = cx.background_executor().spawn(async move {
                let (name, bytes) = match at {
                    FileAt::Pieces { name, pieces } => (
                        name,
                        Bytes::Pieces {
                            size: pieces.size,
                            read: pieces.read,
                        },
                    ),
                    FileAt::Artifact { manifest, path } => {
                        let manifest = manifest_at(&store, &manifest)?;
                        let file = file_in(&manifest, &path)?;
                        (
                            name_of(&file.path).to_owned(),
                            Bytes::At(artifact_path(&store, &file.sha256)),
                        )
                    }
                };
                let photo = heic::is_photo(&name).then(|| match &bytes {
                    Bytes::At(at) => heic::to_jpeg(at),
                    Bytes::Pieces { size, read } => heic::to_jpeg_of(*size, &**read),
                });
                let made = photo.flatten().map(|jpeg| Made {
                    at: jpeg.path(),
                    kept: Arc::new(jpeg),
                });
                Some(Viewed {
                    name,
                    bytes,
                    own_app,
                    made,
                })
            });
            let ready = cx
                .background_executor()
                .spawn(async move { ensure_cef(core) });
            (found, ready)
        };
        let web = core.web.clone();
        Some(
            cx.new(|cx| FilePage::new(web, bundle, asks, opens_app, drawn, cx))
                .into(),
        )
    }

    fn forget_canvas(&self, project_id: &str, canvas_id: &str, cx: &mut App) {
        let Some(core) = CORE.get() else { return };
        let (canvases, project, canvas) = (
            core.canvases.clone(),
            project_id.to_owned(),
            canvas_id.to_owned(),
        );
        cx.background_executor()
            .spawn(async move {
                if !canvases.keeps(&project) {
                    return;
                }
                // A canvas may go before the engine drew anything this time.
                let cleared = ensure_cef(core).and_then(|()| canvases.forget(&project, &canvas));
                if let Err(why) = cleared {
                    eprintln!("a deleted canvas's storage wasn't cleared: {why}");
                }
            })
            .detach();
    }

    fn downloads(&self) -> bool {
        (CORE.get()).is_some_and(|core| core.web.has_cef() || this_pin().is_some())
    }

    fn download(&self, asked: CanvasDownload, cx: &mut App) -> Task<Result<(), String>> {
        let Some(core) = CORE.get() else {
            return Task::ready(Ok(()));
        };
        let said = althar_words::words().main.app.canvases;
        let target = CanvasTarget {
            project_id: asked.at.project_id,
            canvas_id: asked.at.canvas_id,
            version: asked.at.version,
            manifest: asked.at.manifest,
            boards: false,
        };
        let format = match asked.format {
            Format::Source => DownloadFormat::Source,
            Format::Svg => DownloadFormat::Svg,
            Format::Png => DownloadFormat::Png,
            Format::Pdf => DownloadFormat::Pdf,
            Format::Files => DownloadFormat::Files,
        };
        // A diagram downloads as its panel shows it: drawn whole, in the window's theme.
        let diagram = (asked.diagram).filter(|_| format != DownloadFormat::Source);
        let colours = colours_of(&DiagramColours::of(cx.theme().appearance));
        let (canvases, name) = (core.canvases.clone(), asked.name);
        cx.spawn(async move |cx: &mut AsyncApp| {
            let checking = canvases.clone();
            let checked = cx.background_executor().spawn(async move {
                let svg = match diagram {
                    Some(source) => {
                        ensure_cef(core)?;
                        let diagrams = core.diagrams.as_ref().ok_or(said.not_drawn)?;
                        Some(
                            diagrams
                                .whole(&source, &colours)
                                .map_err(|_| said.not_drawn)?,
                        )
                    }
                    None => None,
                };
                checking.download(&target, &name, format, svg)
            });
            let download = checked.await?;
            save_download(canvases, download, cx).await.map(|_| ())
        })
    }

    fn canvas_file(&self, manifest: &str, path: &str, cx: &mut App) -> Task<Option<Vec<u8>>> {
        let Some(core) = CORE.get() else {
            return Task::ready(None);
        };
        let (store, manifest, path) = (
            core.data.join("artifacts"),
            manifest.to_owned(),
            path.to_owned(),
        );
        cx.background_executor().spawn(async move {
            let manifest = manifest_at(&store, &manifest)?;
            std::fs::read(artifact_path(&store, &file_in(&manifest, &path)?.sha256)).ok()
        })
    }
}

/// The ground's script for a canvas of boards: the package's, else the desktop's build.
fn ground_script() -> Option<String> {
    std::fs::read_to_string(or_built("overlay/ground.js")).ok()
}

/// Downloads the board whose button was pressed: asks where to save it, draws it there, and tells its ground how that
/// went, which its button says.
fn download_board(
    page: WeakEntity<CanvasPage>,
    canvases: Canvases,
    target: CanvasTarget,
    board: GroundDownload,
    cx: &mut App,
) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        let checking = (canvases.clone(), target.clone());
        let checked = cx
            .background_executor()
            .spawn(async move { checking.0.board_download(&checking.1, &board) })
            .await;
        let done = match checked {
            Ok(download) => save_download(canvases, download, cx).await.map(|_| ()),
            Err(why) => Err(why),
        };
        let _ = page.update(cx, |page, _| {
            if let Some(ground) = page.ground() {
                let why = done.as_ref().err().map(String::as_str);
                ground.downloaded(board.page, board.board, why);
            }
        });
    })
    .detach();
}

/// The one kind of file a save offers, as its dialog calls it.
pub(crate) fn kind_of(name: String, extension: &str) -> PathKind {
    PathKind {
        name: name.into(),
        extension: extension.to_owned().into(),
    }
}

/// Where the person saves a file named `name`, from the system's dialog, or as a spec said; none where they called it off.
pub(crate) async fn save_as(
    folder: &std::path::Path,
    name: &str,
    kind: PathKind,
    cx: &AsyncApp,
) -> Option<PathBuf> {
    #[cfg(feature = "test-hooks")]
    if let Some(into) = crate::hooks::saved_into(&folder.join(name)) {
        return Some(into.join(name));
    }
    let asked = cx.update(|cx| cx.prompt_for_new_file(folder, Some(name), kind));
    althar_kit::files::picker::answered(asked.await.ok(), cx)
}

/// Asks the person where a download goes, and makes it there: what was saved, or nothing where they called it off.
async fn save_download(
    canvases: Canvases,
    download: Download,
    cx: &mut AsyncApp,
) -> Result<Option<PathBuf>, String> {
    let folder = althar_shell::system::open::downloads();
    let chosen = match &download.saves {
        Saves::File { name, extension } => {
            let name = format!("{name}.{extension}");
            let kind = kind_of(
                words().main.app.canvases.kind(&extension.to_uppercase()),
                extension,
            );
            (save_as(&folder, &name, kind, cx).await).map(|at| with_extension(at, extension))
        }
        Saves::Folder => picking(
            PathPromptOptions {
                directory: Some(folder),
                ..a_folder()
            },
            cx,
        )
        .await
        .into_iter()
        .next(),
    };
    let Some(at) = chosen else { return Ok(None) };
    cx.background_executor()
        .spawn(async move { canvases.save(&download, &at) })
        .await
        .map(Some)
}

/// Where a file is saved, by its kind's own extension where the person's name for it has none, as the system's dialog adds
/// it for Electron's filters.
fn with_extension(at: PathBuf, extension: &str) -> PathBuf {
    if at.extension().is_some() {
        return at;
    }
    at.with_extension(extension)
}

/// What a canvas's view says, as the window hears it; a board's download is the app's own ([`download_board`]).
fn said_of(news: ground::News) -> Option<CanvasNews> {
    Some(match news {
        ground::News::Drawn => CanvasNews::Drawn,
        ground::News::Pin(n) => CanvasNews::Pin(n),
        ground::News::Key(key) => CanvasNews::Key(key),
        ground::News::Pointed(pointed) => CanvasNews::Pointed(Box::new(pointed_of(*pointed))),
        ground::News::State(state) => CanvasNews::Shown(state),
        ground::News::Download(_) => return None,
    })
}

/// A part of a board pointed at, as the window has it.
fn pointed_of(pointed: ground::Pointed) -> CanvasPointed {
    let picked = pointed.picked;
    let at = rect(pointed.at);
    CanvasPointed {
        part: BoardPart {
            page: pointed.page,
            board: pointed.board,
            selector: picked.selector.clone(),
        },
        at,
        crop: pointed.crop.as_deref().map(crop_of),
        picked: picked_as(picked),
    }
}

/// An element pointed at, as the composer's comments have it.
pub(crate) fn picked_as(picked: althar_web::picked::Picked) -> Picked {
    Picked {
        selector: picked.selector,
        label: picked.label,
        text: picked.text,
        rect: rect(picked.rect),
        font: picked.font,
        colour: picked.colour,
        background: picked.background,
        page: (picked.page.width, picked.page.height),
    }
}

/// A comment's element, as the page it is on has one pointed at.
pub(crate) fn as_picked(picked: &Picked) -> althar_web::picked::Picked {
    let (width, height) = picked.page;
    althar_web::picked::Picked {
        selector: picked.selector.clone(),
        label: picked.label.clone(),
        text: picked.text.clone(),
        rect: althar_web::picked::BoxRect {
            x: picked.rect.x,
            y: picked.rect.y,
            width: picked.rect.width,
            height: picked.rect.height,
        },
        font: picked.font.clone(),
        colour: picked.colour.clone(),
        background: picked.background.clone(),
        page: althar_web::picked::PageSize { width, height },
    }
}

fn rect(at: althar_web::picked::BoxRect) -> Rect {
    Rect {
        x: at.x,
        y: at.y,
        width: at.width,
        height: at.height,
    }
}

/// A picture of what a comment is on, a PNG, as an image waiting to be sent.
pub(crate) fn crop_of(png: &[u8]) -> ReadImage {
    let data = STANDARD.encode(png);
    // Its size is in its head, after the signature and the chunk's length and name.
    let side = |at: usize| {
        let bytes: Option<[u8; 4]> = png.get(at..at + 4).and_then(|side| side.try_into().ok());
        bytes.map(|side| f64::from(u32::from_be_bytes(side)))
    };
    let digest: String = (Sha256::digest(png).iter())
        .map(|byte| format!("{byte:02x}"))
        .collect();
    crate::pictures::remember(&digest, png.to_vec());
    ReadImage {
        name: "comment.png".into(),
        media_type: PictureType::Png,
        src: picture_url(&digest, true),
        digest,
        bytes: png.len(),
        width: side(16),
        height: side(20),
        data,
    }
}

#[cfg(feature = "test-hooks")]
thread_local! {
    /// The canvas last drawn in its own page, and the profile it keeps what it stores in, for the test hooks.
    static CANVAS: RefCell<Option<(WeakEntity<CanvasPage>, String)>> = const { RefCell::new(None) };
}

/// The canvas's page on show, and its profile; none where none is open.
#[cfg(feature = "test-hooks")]
pub fn canvas_shown(cx: &App) -> Option<(althar_web::protocol::PageId, String)> {
    let (_, profile) = CANVAS.with(|shown| shown.borrow().clone())?;
    Some((canvas_page(cx)?.read(cx).id()?, profile))
}

/// The canvas last drawn in its own page, while it is there.
#[cfg(feature = "test-hooks")]
pub fn canvas_page(_: &App) -> Option<Entity<CanvasPage>> {
    CANVAS.with(|shown| shown.borrow().as_ref()?.0.upgrade())
}

/// What the window does to a canvas drawn here.
struct Hand(Entity<CanvasPage>);

impl CanvasHand for Hand {
    fn reload(&self, cx: &mut App) {
        self.0.read(cx).reload();
    }

    fn pins(&self, pins: &[Pin], cx: &mut App) {
        let Some(ground) = self.0.read(cx).ground() else {
            return;
        };
        ground.pins(
            (pins.iter())
                .map(|pin| GroundPin {
                    n: pin.n.into(),
                    page: pin.part.page.clone(),
                    board: pin.part.board.clone(),
                    selector: pin.part.selector.clone(),
                    answered: pin.answered,
                    draft: pin.draft,
                })
                .collect(),
        );
    }

    fn find(&self, part: &BoardPart, cx: &mut App) -> Task<Option<Box<CanvasPointed>>> {
        let Some(ground) = self.0.read(cx).ground() else {
            return Task::ready(None);
        };
        let part = GroundPart {
            page: part.page.clone(),
            board: part.board.clone(),
            selector: part.selector.clone(),
        };
        let (tell, told) = async_channel::bounded(1);
        ground.find(part, move |found| {
            let _ = tell.send_blocking(found.map(|found| Box::new(pointed_of(found))));
        });
        cx.background_executor()
            .spawn(async move { told.recv().await.ok().flatten() })
    }

    fn clear(&self, cx: &mut App) {
        if let Some(ground) = self.0.read(cx).ground() {
            ground.clear();
        }
    }

    fn asked(&self, asked: BoardsKey, cx: &mut App) {
        let Some(ground) = self.0.read(cx).ground() else {
            return;
        };
        let tool = |tool| GroundChange {
            tool: Some(tool),
            ..GroundChange::default()
        };
        let zoom = |zoom| GroundChange {
            zoom: Some(zoom),
            ..GroundChange::default()
        };
        ground.change(&match asked {
            BoardsKey::Point => tool(GroundTool::Point),
            BoardsKey::Hand => tool(GroundTool::Hand),
            BoardsKey::Use => tool(GroundTool::Use),
            BoardsKey::Fit => zoom(GroundZoom::Fit),
            BoardsKey::Actual => zoom(GroundZoom::Scale(1.0)),
            BoardsKey::In => zoom(GroundZoom::In),
            BoardsKey::Out => zoom(GroundZoom::Out),
        });
    }
}

/// Gives the window's conversations the app's pages: what a link or a run's address pressed in one opens.
pub fn open_from(view: &Entity<WindowView>, preferences: Arc<Preferences>, cx: &mut App) {
    let view = view.downgrade();
    if let Some(beside) = CORE.get().and_then(|core| core.beside.as_ref()) {
        let kept = preferences.clone();
        beside.set_keep(Arc::new(move || keep_of(&kept)));
    }
    set_page_host(Rc::new(Opening { view, preferences }), cx);
}

/// What clears what every page beside a conversation kept, run off the window's thread: whether it all went. None where
/// this Althar has no pages.
pub fn clears_all() -> Option<impl FnOnce() -> bool + Send + 'static> {
    let beside = CORE.get()?.beside.clone()?;
    Some(move || match beside.clear_all() {
        Ok(()) => true,
        Err(why) => {
            eprintln!("Not all that the pages kept was cleared: {why}");
            false
        }
    })
}

/// The agents' pages, for the test hooks.
#[cfg(feature = "test-hooks")]
pub fn beside() -> Option<Beside> {
    CORE.get().and_then(|core| core.beside.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_saved_under_a_name_with_no_extension_gets_its_kinds() {
        let said = |name: &str| with_extension(name.into(), "png").display().to_string();
        assert_eq!(said("Plan"), "Plan.png");
        assert_eq!(said("Plan.png"), "Plan.png");
        assert_eq!(said("Plan.jpeg"), "Plan.jpeg");
    }
}
