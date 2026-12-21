//! The app's web content (docs/plans/native.md, Webviews): one [`Web`] for every window, its helper started as the
//! first page opens and stopped a little after the last, CEF fetched into the profile's `web` folder the first time
//! (`althar_web::install`), through the shell's network (the system's proxy and certificates).
//!
//! What the runtime asks on the control channel is carried out here, each on a thread of its own, and answered as
//! Electron's main answered it (`main/browser/main.ts`): an agent's call on its owner's page ([`Beside`]), a
//! screenshot offscreen ([`shots`]), the ports no canvas may reach, and the pages of tasks settled. A page an agent
//! opens shows beside its conversation whenever that conversation is on show.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use althar_shell::runtime::{Answer, Runtime, ToRuntime};
use althar_web::beside::Beside;
use althar_web::install::{CDN, Installer, this_pin, url_of};
use althar_web::process::Launch;
use althar_web::protocol::PageId;
use althar_web::shots;
use althar_web::web::Web;
use althar_web_view::PageView;
use althar_window::views::{ThreadScreen, WindowView};
use gpui_kit::{App, AppContext, AsyncApp, Entity, Global};

use crate::control::PagesAsk;

/// The app's web content, as the window reaches it.
pub struct Pages {
    pub web: Web,
    /// Where CEF is fetched to and its profiles kept.
    #[cfg_attr(
        not(feature = "test-hooks"),
        allow(dead_code, reason = "only the test hooks open a page yet")
    )]
    pub data: PathBuf,
}

impl Global for Pages {}

/// What the control channel reaches, off the window's thread.
struct Core {
    web: Web,
    data: PathBuf,
    /// The agents' pages, where the in-page driver was found.
    beside: Option<Beside>,
    listening: Mutex<Vec<u16>>,
    /// Told as an agent's page opens or goes, for the window to show it.
    shown: Mutex<Option<async_channel::Sender<Shown>>>,
}

static CORE: OnceLock<Core> = OnceLock::new();

/// An owner's page opened (`Some`) or gone (`None`), for the window.
type Shown = (String, Option<PageId>);

/// Where the in-page driver is: `ALTHAR_OVERLAY`, else beside the app's binary as a packaged app keeps its resources,
/// else, in development, the desktop's build (as the runtime's bundle is found, althar_shell::runtime::launch).
fn overlay() -> Option<String> {
    let mut places: Vec<PathBuf> = Vec::new();
    if let Some(given) = std::env::var_os("ALTHAR_OVERLAY") {
        places.push(given.into());
    }
    if let Some(folder) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    {
        places.push(folder.join("resources/overlay/overlay.js"));
        places.push(folder.join("../Resources/overlay/overlay.js"));
    }
    places.push(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../desktop/dist/overlay/overlay.js"),
    );
    places
        .iter()
        .find_map(|place| std::fs::read_to_string(place).ok())
}

/// Sets up web content for the profile; nothing starts until a page opens.
pub fn set_up(profile: &Path, cx: &mut App) {
    let core = CORE.get_or_init(|| {
        let data = profile.to_owned();
        let cache = data.join("web").join("cache");
        let program = Launch::beside_this(PathBuf::new(), PathBuf::new()).program;
        let web = Web::new(program, cache, std::process::id().to_string());
        if let Some(dir) = installer(&data).and_then(|installer| installer.installed()) {
            web.set_cef(dir);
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
        Core {
            web,
            data,
            beside,
            listening: Mutex::new(Vec::new()),
            shown: Mutex::new(None),
        }
    });
    cx.set_global(Pages {
        web: core.web.clone(),
        data: core.data.clone(),
    });
}

/// What fetches CEF into `data`, where this platform has one.
fn installer(data: &Path) -> Option<Installer> {
    let pin = this_pin()?.clone();
    let cdn = std::env::var("ALTHAR_CEF_CDN").unwrap_or_else(|_| CDN.to_owned());
    let agent = althar_shell::net::agent_for(&url_of(&cdn, &pin), None);
    Some(Installer {
        data: data.to_owned(),
        pin,
        cdn,
        agent,
    })
}

impl Pages {
    /// What fetches CEF, where this platform has one.
    #[cfg_attr(
        not(feature = "test-hooks"),
        allow(dead_code, reason = "only the test hooks open a page yet")
    )]
    pub fn installer(&self) -> Option<Installer> {
        installer(&self.data)
    }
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
    let Some(core) = CORE.get() else { return };
    match ask {
        PagesAsk::Listening(ports) => {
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
        PagesAsk::Page {
            request_id,
            owner,
            call,
        } => {
            let _ = std::thread::Builder::new()
                .name("page-call".into())
                .spawn(move || {
                    let done = match (&core.beside, ensure_cef(core)) {
                        (_, Err(why)) => Err(why),
                        (None, _) => {
                            Err("Althar's in-page driver is missing from this build".into())
                        }
                        (Some(beside), Ok(())) => beside.call(&owner, &call),
                    };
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
                    let done = ensure_cef(core).and_then(|()| {
                        let shot: shots::Shot = serde_json::from_value(shot).map_err(|why| {
                            format!("Althar couldn't read the screenshot asked for: {why}")
                        })?;
                        let listening = core
                            .listening
                            .lock()
                            .unwrap_or_else(|poison| poison.into_inner())
                            .clone();
                        let taken = shots::take(&core.web, &shot, &listening, shots::WITHIN)?;
                        serde_json::to_value(taken).map_err(|why| why.to_string())
                    });
                    runtime.post(ToRuntime::ScreenshotTaken {
                        request_id,
                        answer: answer_of(done),
                    });
                });
        }
    }
}

/// CEF, fetched first where it isn't there yet (blocking, on the call's own thread).
fn ensure_cef(core: &Core) -> Result<(), String> {
    if core.web.has_cef() {
        return Ok(());
    }
    let installer =
        installer(&core.data).ok_or("Althar has no browser engine for this computer")?;
    let dir = installer
        .install(&mut |_| ())
        .map_err(|why| format!("Althar couldn't fetch its browser engine: {why:?}"))?;
    core.web.set_cef(dir);
    Ok(())
}

/// Shows an agent's page beside its conversation whenever that conversation is on show, for the window's life.
pub fn show_beside(view: Entity<WindowView>, cx: &mut App) {
    let Some(core) = CORE.get() else { return };
    let (tell, told) = async_channel::unbounded();
    *core
        .shown
        .lock()
        .unwrap_or_else(|poison| poison.into_inner()) = Some(tell);
    let shown = view.clone();
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Ok((owner, page)) = told.recv().await {
            cx.update(|cx| attach(&view, &owner, page, cx));
        }
    })
    .detach();
    // Which conversation is on show, as the pages beside them need it: one on show stays awake (and one asleep
    // wakes), one hidden may sleep past the few kept, and a page comes back beside its conversation as it shows again.
    cx.spawn(async move |cx: &mut AsyncApp| {
        let mut was: Option<String> = None;
        loop {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(500))
                .await;
            let now = cx.update(|cx| {
                let thread = shown.read(cx).shown_thread()?;
                let thread = thread.read(cx);
                Some(thread.task().unwrap_or(thread.thread_id()).to_owned())
            });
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
                    if let Some(before) = before {
                        beside.shown(&before, false);
                    }
                    after.and_then(|after| {
                        beside.shown(&after, true);
                        beside.page_of(&after).map(|page| (after, page))
                    })
                })
                .await;
            if let Some((owner, page)) = woke {
                cx.update(|cx| {
                    let bare = shown
                        .read(cx)
                        .shown_thread()
                        .is_some_and(|thread| thread.read(cx).beside().is_none());
                    if bare {
                        attach(&shown, &owner, Some(page), cx);
                    }
                });
            }
        }
    })
    .detach();
}

/// Puts the owner's page beside the conversation on show, where that conversation is the owner's.
fn attach(view: &Entity<WindowView>, owner: &str, page: Option<PageId>, cx: &mut App) {
    let Some(thread) = view.read(cx).shown_thread() else {
        return;
    };
    let ours = {
        let thread = thread.read(cx);
        thread.task() == Some(owner) || thread.thread_id() == owner
    };
    if !ours {
        return;
    }
    let shown = match (page, CORE.get().and_then(|core| core.beside.as_ref())) {
        (Some(_), Some(beside)) => beside.watch(owner).map(|(page, events)| {
            let web = cx.global::<Pages>().web.clone();
            cx.new(|cx| PageView::watching(web, page, events, cx))
                .into()
        }),
        _ => None,
    };
    thread.update(cx, |thread, cx| thread.set_beside(shown, cx));
}

/// Opens a page beside the conversation on show, for its owner's profile.
#[cfg_attr(
    not(feature = "test-hooks"),
    allow(dead_code, reason = "only the test hooks open a page yet")
)]
pub fn open_beside(
    thread: &Entity<ThreadScreen>,
    url: String,
    owner: Option<String>,
    cx: &mut App,
) -> Entity<PageView> {
    let pages = cx.global::<Pages>();
    let web = pages.web.clone();
    let installer = pages.installer();
    let page = cx.new(|cx| PageView::new(web, url, owner, installer, cx));
    let shown = page.clone().into();
    thread.update(cx, |thread, cx| thread.set_beside(Some(shown), cx));
    page
}

/// The agents' pages, for the test hooks.
#[cfg(feature = "test-hooks")]
pub fn beside() -> Option<Beside> {
    CORE.get().and_then(|core| core.beside.clone())
}
