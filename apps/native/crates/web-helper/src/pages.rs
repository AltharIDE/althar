//! The helper's pages, each a windowless CEF browser, all on CEF's UI thread: what the window's lines do to them.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

use althar_web::frames::Frames;
use althar_web::protocol::{Button, FromHelper, KeyKind, MouseKind, PageId, Purpose, ToHelper};
use althar_web::tunnels;
use cef::*;

use crate::cef_page::{self, SILENT, Shared, View};
use crate::dragging;
use crate::say;

/// A page as the UI thread holds it.
struct Page {
    browser: Browser,
    shared: Arc<Shared>,
    /// Held while the page lives: its DevTools messages come back through it.
    _devtools: Option<Registration>,
}

thread_local! {
    static PAGES: RefCell<HashMap<PageId, Page>> = RefCell::new(HashMap::new());
    static QUITTING: Cell<bool> = const { Cell::new(false) };
    /// Profiles whose cookies are being written to disk.
    static KEEPING: Cell<u32> = const { Cell::new(0) };
    /// Pages whose context is being made, and what they were told meanwhile.
    static PENDING: RefCell<HashMap<PageId, Vec<ToHelper>>> = RefCell::new(HashMap::new());
    /// What each of those waits for, said where it waits long ([`Late`]).
    static WAITS: RefCell<HashMap<PageId, &'static str>> = RefCell::new(HashMap::new());
}

static CACHE: OnceLock<PathBuf> = OnceLock::new();

/// CEF's invalid range (`CefRange::InvalidRange()`): replace nothing, where its C API refuses a null one.
const NO_RANGE: Range = Range {
    from: u32::MAX,
    to: u32::MAX,
};

/// The root every profile goes under, as CEF was started with it.
pub fn set_cache(cache: PathBuf) {
    let _ = CACHE.set(cache);
}

wrap_task! {
    struct Run {
        message: ToHelper,
    }

    impl Task {
        fn execute(&self) {
            handle(self.message.clone());
        }
    }
}

/// Hands a line of the window's to CEF's UI thread.
pub fn post(message: ToHelper) {
    let mut task = Run::new(message);
    post_task(ThreadId::UI, Some(&mut task));
}

/// A page closed: forget it, and end the helper if it was told to and this was the last.
pub fn closed(page: PageId) {
    let left = PAGES.with(|pages| {
        let mut pages = pages.borrow_mut();
        if let Some(gone) = pages.remove(&page) {
            crate::schemes::page_is(gone.browser.identifier(), None);
        }
        pages.len()
    });
    say(&FromHelper::Closed { page });
    if left == 0 {
        quit_if_done();
    }
}

/// Told to, the helper ends once its last page has closed and what their cookies say is on disk: Chromium writes them half
/// a minute after they change, and a sign-in made just before the app quits is one the person made.
fn quit_if_done() {
    let open = PAGES.with(|pages| !pages.borrow().is_empty());
    if QUITTING.with(Cell::get) && !open && KEEPING.with(Cell::get) == 0 {
        quit_message_loop();
    }
}

/// How long the helper, told to end, waits for its pages to close and their cookies to be kept.
const ENDS: i64 = 3_000;

wrap_completion_callback! {
    struct Forgot;

    impl CompletionCallback {}
}

wrap_task! {
    struct End;

    impl Task {
        fn execute(&self) {
            quit_message_loop();
        }
    }
}

wrap_completion_callback! {
    // Holds the profile until it is told: gone before, it never would be.
    struct Kept {
        context: RequestContext,
    }

    impl CompletionCallback {
        fn on_complete(&self) {
            KEEPING.with(|keeping| keeping.set(keeping.get().saturating_sub(1)));
            quit_if_done();
        }
    }
}

/// Writes the cookies of a page's profile to disk, as the page closes.
fn keep_cookies(host: &BrowserHost) {
    let Some(context) = host.request_context() else {
        return;
    };
    let Some(cookies) = context.cookie_manager(None) else {
        return;
    };
    KEEPING.with(|keeping| keeping.set(keeping.get() + 1));
    let mut kept = Kept::new(context);
    // Not asked, it is never told.
    if cookies.flush_store(Some(&mut kept)) == 0 {
        KEEPING.with(|keeping| keeping.set(keeping.get().saturating_sub(1)));
    }
}

/// Acts on a page, if it is open. The page is taken out of the table first: what CEF does with it may call back into
/// the table at once (closing a page tells `on_before_close` before `close_browser` returns).
fn with_page(page: PageId, act: impl FnOnce(&Browser, &Arc<Shared>)) {
    let found = PAGES.with(|pages| {
        pages
            .borrow()
            .get(&page)
            .map(|found| (found.browser.clone(), found.shared.clone()))
    });
    if let Some((browser, shared)) = found {
        act(&browser, &shared);
    }
}

fn host(page: PageId, act: impl FnOnce(&BrowserHost)) {
    with_page(page, |browser, _| {
        if let Some(host) = browser.host() {
            act(&host);
        }
    });
}

/// Escape's Windows key code.
const ESCAPE: i32 = 0x1b;

/// A mouse button held, as CEF's flags say it (`EVENTFLAG_LEFT_MOUSE_BUTTON` and its kin).
const fn flag(button: Button) -> u32 {
    match button {
        Button::Left => 1 << 4,
        Button::Middle => 1 << 5,
        Button::Right => 1 << 6,
    }
}

fn text(value: &str) -> CefString {
    CefString::from(value)
}

/// What a page waits on while its request context is made: CEF makes a context apart from the global one
/// asynchronously; the page is made once CEF says its context is ready, with the canvas scheme served in it. (A
/// canvas's requests are answered per request too, `schemes.rs`, as a factory isn't always in place for a first load.)
struct Making {
    page: PageId,
    url: String,
    shared: Arc<Shared>,
    /// A canvas's way out, by its port.
    gate: Option<u16>,
    /// The first page of its profile since Althar started.
    fresh: bool,
}

/// A page made once its profile's session cookies are gone. CEF lets go of a visitor as it has seen every cookie, and
/// calls it for none where there are none, so the page is made as the visitor goes.
struct Forgotten(Mutex<Option<(Making, RequestContext)>>);

impl Drop for Forgotten {
    fn drop(&mut self) {
        let waiting = self.0.get_mut().ok().and_then(Option::take);
        if waiting.is_some() {
            let mut makes = Makes::new(Arc::new(Mutex::new(waiting)));
            post_task(ThreadId::UI, Some(&mut makes));
        }
    }
}

wrap_task! {
    struct Makes {
        waiting: Arc<Mutex<Option<(Making, RequestContext)>>>,
    }

    impl Task {
        fn execute(&self) {
            if let Some((making, mut context)) = self.waiting.lock().ok().and_then(|mut waiting| waiting.take()) {
                make(making, &mut context);
            }
        }
    }
}

/// How long a page may take to be made before the log says what it waits for: one that never is only looks as if it loads.
const LATE: i64 = 10_000;

wrap_task! {
    struct Late {
        page: PageId,
    }

    impl Task {
        fn execute(&self) {
            if let Some(what) = WAITS.with(|waits| waits.borrow().get(&self.page).copied()) {
                eprintln!("althar-web-helper: page {} isn't made after {} s: it waits for {what}", self.page, LATE / 1000);
            }
        }
    }
}

wrap_cookie_visitor! {
    struct SessionCookies {
        _then: Arc<Forgotten>,
    }

    impl CookieVisitor {
        fn visit(&self, cookie: Option<&Cookie>, _count: i32, _total: i32, delete_cookie: Option<&mut i32>) -> i32 {
            if let (Some(cookie), Some(delete)) = (cookie, delete_cookie) {
                *delete = i32::from(cookie.has_expires == 0);
            }
            1
        }
    }
}

/// Makes a page, its profile's session cookies gone first where it is the first since Althar started. They are kept on
/// disk so that they outlive a page put to sleep and a helper started again (`context_for`), but not Althar's quitting.
fn make_fresh(making: Making, context: &mut RequestContext) {
    if !making.fresh {
        return make(making, context);
    }
    let Some(cookies) = context.cookie_manager(None) else {
        return make(making, context);
    };
    WAITS.with(|waits| waits.borrow_mut().insert(making.page, "its cookies"));
    let then = Forgotten(Mutex::new(Some((making, context.clone()))));
    // Refused, the visitor goes at once, and the page is made all the same.
    cookies.visit_all_cookies(Some(&mut SessionCookies::new(Arc::new(then))));
}

wrap_request_context_handler! {
    struct PageContext {
        making: Arc<Mutex<Option<Making>>>,
    }

    impl RequestContextHandler {
        fn on_request_context_initialized(&self, request_context: Option<&mut RequestContext>) {
            let (Some(context), Some(making)) = (request_context, self.making.lock().ok().and_then(|mut making| making.take())) else {
                return;
            };
            crate::schemes::serve_in(context);
            let confined = match making.shared.purpose {
                Purpose::Preview => confined(context, &making.shared.allowed),
                Purpose::Canvas => making.gate.is_some_and(|port| gated(context, port)),
                Purpose::Beside | Purpose::Shot => true,
            };
            if !confined {
                WAITS.with(|waits| waits.borrow_mut().remove(&making.page));
                // What it was told waits for nothing now, its closing among it.
                let waited = (PENDING.with(|pending| pending.borrow_mut().remove(&making.page)))
                    .unwrap_or_default();
                let closes = (waited.iter()).any(|said| matches!(said, ToHelper::Close { .. }));
                if closes {
                    say(&FromHelper::Closed { page: making.page });
                    return;
                }
                // Never opened with more in reach than its run, or with Althar's own listeners.
                say(&FromHelper::Crashed {
                    page: making.page,
                    why: "CEF couldn't confine the page".into(),
                });
                return;
            }
            make_fresh(making, context);
        }
    }
}

/// Has nothing of a context's pages reach any host but those of `allowed`: what isn't one of them goes to a proxy that is
/// no host at all. A WebSocket never passes the handler that refuses a page's other requests (`schemes.rs`), and WebRTC
/// passes neither. Whether the context took it.
fn confined(context: &RequestContext, allowed: &[String]) -> bool {
    let hosts = allowed.iter().filter_map(|one| tunnels::host_of(one));
    // This computer's own addresses skip a proxy unless told not to.
    let bypass: Vec<String> = std::iter::once("<-loopback>".to_owned())
        .chain(hosts)
        .collect();
    proxied(context, "http://nowhere.invalid:9", &bypass.join(","))
}

/// Has everything a context's pages connect to go through the gate on `port`, this computer's own addresses too, which
/// refuses Althar's own listeners (`althar_web::gate`). Whether the context took it.
fn gated(context: &RequestContext, port: u16) -> bool {
    proxied(
        context,
        &format!("socks5://127.0.0.1:{port}"),
        "<-loopback>",
    )
}

/// Sends a context's connections through a proxy but for the hosts of `bypass`, and WebRTC's nowhere past it.
fn proxied(context: &RequestContext, server: &str, bypass: &str) -> bool {
    let Some(proxy) = dictionary_value_create() else {
        return false;
    };
    for (key, value) in [
        ("mode", "fixed_servers"),
        ("server", server),
        ("bypass_list", bypass),
    ] {
        proxy.set_string(Some(&text(key)), Some(&text(value)));
    }
    let set = |name: &str, fill: &mut dyn FnMut(&Value)| {
        let Some(mut value) = value_create() else {
            return false;
        };
        fill(&value);
        // CEF takes none without somewhere to say why not.
        let mut why = CefString::from("");
        let set = context.set_preference(Some(&text(name)), Some(&mut value), Some(&mut why)) == 1;
        if !set {
            eprintln!("althar-web-helper: {name} wasn't set: {why}");
        }
        set
    };
    let mut proxy = proxy;
    set("proxy", &mut |value| {
        value.set_dictionary(Some(&mut proxy));
    }) && set("webrtc.ip_handling_policy", &mut |value| {
        value.set_string(Some(&text("disable_non_proxied_udp")));
    })
}

/// Where a page's cookies and storage go: a profile folder under the cache root, or nowhere (kept in memory) for one
/// that keeps nothing. The page is made as the context is ready.
fn context_for(purpose: Purpose, profile: Option<&str>, making: Making) {
    let cache_path = match (purpose, profile, CACHE.get()) {
        (Purpose::Beside | Purpose::Canvas, Some(profile), Some(root)) => {
            let path = Path::new(profile);
            // CEF keeps a profile only under its root, in a folder that is there already (it makes none: "Cannot
            // create profile"); anything else is kept in memory.
            (path.starts_with(root) && std::fs::create_dir_all(path).is_ok())
                .then(|| CefString::from(path.to_string_lossy().as_ref()))
        }
        _ => None,
    };
    let settings = RequestContextSettings {
        cache_path: cache_path.unwrap_or_default(),
        persist_session_cookies: 1,
        ..Default::default()
    };
    let page = making.page;
    let mut handler = PageContext::new(Arc::new(Mutex::new(Some(making))));
    PENDING.with(|pending| pending.borrow_mut().insert(page, Vec::new()));
    WAITS.with(|waits| waits.borrow_mut().insert(page, "its profile"));
    post_delayed_task(ThreadId::UI, Some(&mut Late::new(page)), LATE);
    if request_context_create_context(Some(&settings), Some(&mut handler)).is_none() {
        PENDING.with(|pending| pending.borrow_mut().remove(&page));
        WAITS.with(|waits| waits.borrow_mut().remove(&page));
        say(&FromHelper::Crashed {
            page,
            why: "CEF didn't make the page's context".into(),
        });
    }
}

/// Makes a page's browser in its ready context, then does what the window asked of it meanwhile.
fn make(making: Making, context: &mut RequestContext) {
    let Making {
        page, url, shared, ..
    } = making;
    let mut client = cef_page::client(shared.clone());
    let window = WindowInfo {
        windowless_rendering_enabled: 1,
        runtime_style: RuntimeStyle::ALLOY,
        ..Default::default()
    };
    let settings = BrowserSettings {
        windowless_frame_rate: 60,
        ..Default::default()
    };
    WAITS.with(|waits| waits.borrow_mut().remove(&page));
    let waited = PENDING
        .with(|pending| pending.borrow_mut().remove(&page))
        .unwrap_or_default();
    if QUITTING.with(Cell::get) {
        return;
    }
    let Some(browser) = browser_host_create_browser_sync(
        Some(&window),
        Some(&mut client),
        Some(&text(&url)),
        Some(&settings),
        None,
        Some(context),
    ) else {
        say(&FromHelper::Crashed {
            page,
            why: "CEF didn't make the page".into(),
        });
        return;
    };
    let devtools = browser.host().and_then(|host| {
        let mut observer = cef_page::devtools_observer(page);
        host.add_dev_tools_message_observer(Some(&mut observer))
    });
    crate::schemes::page_is(browser.identifier(), Some(page));
    PAGES.with(|pages| {
        pages.borrow_mut().insert(
            page,
            Page {
                browser,
                shared,
                _devtools: devtools,
            },
        );
    });
    for message in waited {
        handle(message);
    }
}

/// The page a line is about, where it is about one.
fn page_in(message: &ToHelper) -> Option<PageId> {
    match message {
        ToHelper::Open { .. }
        | ToHelper::Respond { .. }
        | ToHelper::Rest { .. }
        | ToHelper::Silent { .. }
        | ToHelper::Quit => None,
        ToHelper::Resize { page, .. }
        | ToHelper::Navigate { page, .. }
        | ToHelper::Move { page, .. }
        | ToHelper::ForgetSignIns { page }
        | ToHelper::Working { page, .. }
        | ToHelper::Mouse { page, .. }
        | ToHelper::Accessible { page, .. }
        | ToHelper::Ways { page, .. }
        | ToHelper::Drag { page, .. }
        | ToHelper::Wheel { page, .. }
        | ToHelper::Key { page, .. }
        | ToHelper::Compose { page, .. }
        | ToHelper::Text { page, .. }
        | ToHelper::Focus { page, .. }
        | ToHelper::Shown { page, .. }
        | ToHelper::Muted { page }
        | ToHelper::Devtools { page, .. }
        | ToHelper::Answer { page, .. }
        | ToHelper::Chosen { page, .. }
        | ToHelper::Close { page } => Some(*page),
    }
}

fn handle(message: ToHelper) {
    // A page still waiting on its context hears what it was told once it is made.
    if let Some(page) = page_in(&message) {
        let queued = PENDING.with(|pending| match pending.borrow_mut().get_mut(&page) {
            Some(waiting) => {
                waiting.push(message.clone());
                true
            }
            None => false,
        });
        if queued {
            return;
        }
    }
    match message {
        ToHelper::Open {
            page,
            url,
            width,
            height,
            scale,
            purpose,
            frames,
            profile,
            fresh,
            listening,
            allowed,
            ways,
            gate,
        } => {
            if QUITTING.with(Cell::get) || PAGES.with(|pages| pages.borrow().contains_key(&page)) {
                return;
            }
            let frames = match Frames::open(Path::new(&frames)) {
                Ok(frames) => Some(frames),
                // Its place in the window outgrew them while the engine started, and the window took them away: the larger
                // ones come with the size it is told next.
                Err(why) if why.kind() == std::io::ErrorKind::NotFound => None,
                Err(why) => {
                    say(&FromHelper::Crashed {
                        page,
                        why: format!("its frames can't be opened: {why}"),
                    });
                    return;
                }
            };
            let shared = Arc::new(Shared {
                page,
                purpose,
                listening,
                allowed,
                view: Mutex::new(View {
                    width,
                    height,
                    scale,
                    frames,
                    slot: 0,
                    last: None,
                    popup: None,
                    dragged: None,
                }),
                dialog: Mutex::new(None),
                choosing: Mutex::new(None),
                buttons: AtomicU32::new(0),
                drag: Mutex::new(None),
                fell: Mutex::new(None),
                ways: Mutex::new(ways),
                sent: Mutex::new(None),
                moved: AtomicBool::new(false),
                popped: AtomicBool::new(false),
                failed: AtomicBool::new(false),
                muted: AtomicBool::new(false),
                working: AtomicBool::new(false),
                setting_out: Mutex::default(),
                stands_at: Mutex::default(),
            });
            context_for(
                purpose,
                profile.as_deref(),
                Making {
                    page,
                    url,
                    shared,
                    gate,
                    fresh,
                },
            );
        }
        ToHelper::Resize {
            page,
            width,
            height,
            scale,
            frames,
        } => {
            with_page(page, |browser, shared| {
                let mut view = shared
                    .view
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner());
                let scale_changed = (view.scale - scale).abs() > f32::EPSILON;
                view.width = width;
                view.height = height;
                view.scale = scale;
                if let Some(frames) = frames.and_then(|path| Frames::open(Path::new(&path)).ok()) {
                    view.frames = Some(frames);
                }
                drop(view);
                if let Some(host) = browser.host() {
                    if scale_changed {
                        host.notify_screen_info_changed();
                    }
                    host.was_resized();
                }
            });
        }
        ToHelper::Working { page, working } => with_page(page, |_, shared| {
            shared.working.store(working, Ordering::SeqCst)
        }),
        ToHelper::Navigate { page, url } => with_page(page, |browser, shared| {
            shared.popped.store(false, Ordering::SeqCst);
            if let Some(frame) = browser.main_frame() {
                frame.load_url(Some(&text(&url)));
            }
        }),
        ToHelper::Move { page, to } => with_page(page, |browser, shared| {
            shared.moved.store(to != "stop", Ordering::SeqCst);
            match to.as_str() {
                "back" => browser.go_back(),
                "forward" => browser.go_forward(),
                "reload" => browser.reload(),
                "stop" => browser.stop_load(),
                _ => {}
            }
        }),
        ToHelper::ForgetSignIns { page } => with_page(page, |browser, _| {
            if let Some(context) = browser.host().and_then(|host| host.request_context()) {
                // CEF calls back whatever it is given, none too.
                context.clear_http_auth_credentials(Some(&mut Forgot::new()));
            }
        }),
        ToHelper::Mouse {
            page,
            kind,
            x,
            y,
            button,
            clicks,
            modifiers,
        } => with_page(page, |browser, shared| {
            let Some(host) = browser.host() else { return };
            let button = button.unwrap_or(Button::Left);
            // The buttons held, which a page reads as the pointer moves: without them, nothing is selected or dragged.
            let held = match kind {
                MouseKind::Down => shared.buttons.fetch_or(flag(button), Relaxed) | flag(button),
                MouseKind::Up => shared.buttons.fetch_and(!flag(button), Relaxed) & !flag(button),
                MouseKind::Move | MouseKind::Leave => shared.buttons.load(Relaxed),
            };
            let event = MouseEvent {
                x: x.round() as i32,
                y: y.round() as i32,
                modifiers: modifiers | held,
            };
            if dragging::mouse(shared, &host, kind, &event) {
                return;
            }
            match kind {
                MouseKind::Move => host.send_mouse_move_event(Some(&event), 0),
                MouseKind::Leave => host.send_mouse_move_event(Some(&event), 1),
                MouseKind::Down | MouseKind::Up => {
                    let button = match button {
                        Button::Left => MouseButtonType::LEFT,
                        Button::Middle => MouseButtonType::MIDDLE,
                        Button::Right => MouseButtonType::RIGHT,
                    };
                    host.send_mouse_click_event(
                        Some(&event),
                        button,
                        i32::from(kind == MouseKind::Up),
                        clicks.clamp(1, 3) as i32,
                    );
                }
            }
        }),
        ToHelper::Ways { page, ways } => with_page(page, |_, shared| {
            *shared
                .ways
                .lock()
                .unwrap_or_else(|poison| poison.into_inner()) = ways;
        }),
        ToHelper::Accessible { page, on } => host(page, |host| {
            host.set_accessibility_state(if on { State::ENABLED } else { State::DISABLED });
        }),
        ToHelper::Drag {
            page,
            kind,
            x,
            y,
            files,
            text,
            modifiers,
        } => with_page(page, |browser, shared| {
            let Some(host) = browser.host() else { return };
            let event = MouseEvent {
                x: x.round() as i32,
                y: y.round() as i32,
                modifiers: modifiers | flag(Button::Left),
            };
            dragging::from_outside(shared, &host, kind, &files, &text, &event);
        }),
        ToHelper::Wheel {
            page,
            x,
            y,
            dx,
            dy,
            modifiers,
        } => host(page, |host| {
            let event = MouseEvent {
                x: x.round() as i32,
                y: y.round() as i32,
                modifiers,
            };
            host.send_mouse_wheel_event(Some(&event), dx.round() as i32, dy.round() as i32);
        }),
        ToHelper::Key {
            page,
            kind,
            key_code,
            native,
            character,
            modifiers,
        } => with_page(page, |browser, shared| {
            let Some(host) = browser.host() else { return };
            // Escape gives up what the page drags, and is the drag's alone.
            if key_code == ESCAPE && kind == KeyKind::Down && dragging::give_up(shared, &host) {
                return;
            }
            let unit = character.map(|c| {
                let mut units = [0u16; 2];
                c.encode_utf16(&mut units);
                units[0]
            });
            // On macOS CEF makes the key from the Mac's own code and the characters AppKit would give, not from the
            // Windows code: a key with neither is read as a modifier changing (`althar_web::mac_keys`).
            #[cfg(target_os = "macos")]
            let (native, unit) = match althar_web::mac_keys::of(key_code) {
                Some((code, typed)) if native == 0 => (code, unit.or(typed)),
                _ => (native, unit),
            };
            let event = KeyEvent {
                type_: match kind {
                    KeyKind::Down => KeyEventType::RAWKEYDOWN,
                    KeyKind::Up => KeyEventType::KEYUP,
                    KeyKind::Char => KeyEventType::CHAR,
                },
                modifiers,
                windows_key_code: if kind == KeyKind::Char {
                    i32::from(unit.unwrap_or(0))
                } else {
                    key_code
                },
                native_key_code: native,
                character: unit.unwrap_or(0),
                unmodified_character: unit.unwrap_or(0),
                ..Default::default()
            };
            host.send_key_event(Some(&event));
            // And Command+C and its kin are the app's to carry out there: the page has heard the key, then the frame
            // with the focus is told, as a browser's Edit menu tells it.
            #[cfg(target_os = "macos")]
            if let (KeyKind::Down, Some(edit)) =
                (kind, althar_web::mac_keys::edit_of(key_code, modifiers))
                && let Some(frame) = host.browser().and_then(|browser| browser.focused_frame())
            {
                use althar_web::mac_keys::Edit;
                match edit {
                    Edit::Copy => frame.copy(),
                    Edit::Cut => frame.cut(),
                    Edit::Paste => frame.paste(),
                    Edit::SelectAll => frame.select_all(),
                    Edit::Undo => frame.undo(),
                    Edit::Redo => frame.redo(),
                }
            }
        }),
        ToHelper::Compose {
            page,
            text: words,
            from,
            to,
        } => host(page, |host| {
            if words.is_empty() {
                host.ime_cancel_composition();
                return;
            }
            let length = words.encode_utf16().count() as u32;
            let underline = CompositionUnderline {
                range: Range {
                    from: 0,
                    to: length,
                },
                color: 0xff00_0000,
                background_color: 0,
                thick: 0,
                ..Default::default()
            };
            let selection = Range {
                from: from.min(length),
                to: to.min(length),
            };
            host.ime_set_composition(
                Some(&text(&words)),
                Some(&[underline]),
                Some(&NO_RANGE),
                Some(&selection),
            );
        }),
        ToHelper::Text { page, text: words } => host(page, |host| {
            host.ime_commit_text(Some(&text(&words)), Some(&NO_RANGE), 0);
        }),
        ToHelper::Focus { page, focused } => host(page, |host| host.set_focus(i32::from(focused))),
        ToHelper::Shown { page, shown } => host(page, |host| host.was_hidden(i32::from(!shown))),
        ToHelper::Muted { page } => with_page(page, |browser, shared| {
            shared.muted.store(true, Ordering::SeqCst);
            if let Some(host) = browser.host() {
                host.set_audio_muted(1);
            }
        }),
        ToHelper::Silent { silent } => {
            SILENT.store(silent, Ordering::SeqCst);
            let open: Vec<(Browser, Arc<Shared>)> = PAGES.with(|pages| {
                let pages = pages.borrow();
                (pages.values())
                    .map(|page| (page.browser.clone(), page.shared.clone()))
                    .collect()
            });
            for (browser, shared) in open {
                if let Some(host) = browser.host() {
                    host.set_audio_muted(i32::from(shared.quiet()));
                }
            }
        }
        ToHelper::Devtools { page, message } => host(page, |host| {
            host.send_dev_tools_message(Some(message.as_bytes()));
        }),
        ToHelper::Respond {
            request,
            status,
            headers,
            body,
            length,
        } => {
            crate::schemes::respond(request, status, headers, body, length);
        }
        ToHelper::Rest { request, body } => crate::schemes::rest(request, body),
        ToHelper::Answer {
            page,
            accept,
            text: answer,
        } => with_page(page, |_, shared| {
            let held = shared
                .dialog
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .take();
            if let Some(cef_page::Held(callback)) = held {
                callback.cont(i32::from(accept), answer.as_deref().map(text).as_ref());
                say(&FromHelper::DialogClosed { page });
            }
        }),
        ToHelper::Chosen { page, paths } => with_page(page, |_, shared| {
            let held = shared
                .choosing
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .take();
            let Some(cef_page::Held(callback)) = held else {
                return;
            };
            if paths.is_empty() {
                callback.cancel();
                return;
            }
            let mut chosen = CefStringList::new();
            for path in &paths {
                chosen.append(path);
            }
            callback.cont(Some(&mut chosen));
        }),
        // One that was never made has nothing to close, and the window waits to hear that it is.
        ToHelper::Close { page } if !PAGES.with(|pages| pages.borrow().contains_key(&page)) => {
            say(&FromHelper::Closed { page });
        }
        ToHelper::Close { page } => host(page, |host| {
            keep_cookies(host);
            host.close_browser(1);
        }),
        ToHelper::Quit => {
            QUITTING.with(|quitting| quitting.set(true));
            // However a page takes it, the helper goes: the one started next has its profiles only then.
            post_delayed_task(ThreadId::UI, Some(&mut End::new()), ENDS);
            let hosts: Vec<BrowserHost> = PAGES.with(|pages| {
                pages
                    .borrow()
                    .values()
                    .filter_map(|page| page.browser.host())
                    .collect()
            });
            if hosts.is_empty() {
                quit_if_done();
            }
            for host in hosts {
                keep_cookies(&host);
                host.close_browser(1);
            }
        }
    }
}
