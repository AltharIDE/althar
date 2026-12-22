//! The pages beside the conversations, as the runtime's tools reach them (`main/browser/pages.ts`, `bridge.ts`): one
//! page for each owner (a task, or a project), in the owner's own profile, opened where an agent asks for one and
//! kept while its task runs. A call the runtime sends is read, every field checked ([`crate::bridge`]), then carried
//! out: what the window's pages.ts did itself (what is open, going somewhere, back and forward, the viewport, the
//! logs) here, and what reads or drives the page by the agent's driver ([`crate::agent`]).
//!
//! The viewport an agent chooses is emulated, as Electron's was: the page lays out at the device's size while the view
//! keeps its own (scaled to fit it is not yet done: the page shows at 1x from the top left).
//!
//! A window shows an owner's page by watching it ([`Beside::watch`]): its frames and lines go to every watcher, and
//! the newest frame to one that starts watching. The page is the agent's whether or not a window shows it, as in
//! Electron, where a page kept running in the background beside a conversation not on show.
//!
//! Blocking: each call is carried out on a thread of the shell's own.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::addresses::{FrameKind, Refusal, SignInService, refusal_of, sign_in_of, typed_address};
use crate::agent::{Agent, Answer};
use crate::bridge::{LogKind as AskedLogs, PageCall, PageMoveWord, PageViewport, read_request};
use crate::cookies::{Owner, OwnerKind, owner_of_str, partition_of};
use crate::devices::{Viewport, browser_agent, device_of, mobile_agent};
use crate::drive::logs::{
    CAPACITY, LogKind, Logs, MOST_READ, Which, log_words, logs_of, read_logs,
};
use crate::drive::words::{NO_TUNNEL, Whose, nothing_open};
use crate::protocol::{FromHelper, PageId, Purpose, ToHelper};
use crate::tunnels::{Tunnels, target_of};
use crate::web::{Opening, PageEvent, Web};

/// The size a page an agent opens is laid out at before a window shows it (`fit`: the window's, once it does).
pub const UNSHOWN: (u32, u32) = (1280, 800);
/// How long a page may take to load before the call that opened it answers anyway.
const LOAD: Duration = Duration::from_secs(15);

/// How a page stands, as its owner's calls see it.
#[derive(Default)]
pub(crate) struct Standing {
    pub(crate) url: String,
    title: String,
    loading: bool,
    /// Bumped each time a load ends, so a call can wait for the one it started.
    pub(crate) loads: u64,
    failed: Option<String>,
    /// The dialog the page shows: its kind and words.
    dialog: Option<(String, String)>,
    back: bool,
    forward: bool,
    /// The size it is laid out at, and how much smaller than that the window draws it.
    pub(crate) viewport: Viewport,
    pub(crate) scale: f64,
    /// The person is pointing at it, to comment on it.
    pub(crate) pointing: bool,
    /// Its comments' pins are drawn on it.
    pub(crate) pinned: bool,
    /// What it is emulated as now (`emulate`), so the same isn't asked twice.
    emulating: Option<String>,
    mobile: bool,
    line: Option<Line>,
    /// The files that came from a run on a worker during this load.
    preview_files: usize,
    /// What a download refused was of, where it has a web address the person's browser can fetch.
    download: Option<String>,
}

/// The one quiet line under the page's bar, where something was refused, sent out, asked for or went wrong
/// (page.ts's `PageLine`).
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    /// An address that isn't a web page: the page stays where it was.
    Refused(Refusal),
    /// A sign-in to one of Althar's services, opened in the person's browser instead.
    SignIn(SignInService),
    /// A permission the page asked for, which pages here never get.
    Asked { asked: String, host: String },
    /// A download, never kept here: offered to the person's browser where it has a web address.
    Download { name: String, offered: bool },
    /// The address didn't answer.
    Failed { host: String },
    /// A script or a stylesheet the page of a run on a worker needs failed.
    Preview,
    /// The page's process stopped.
    Gone,
}

/// A page beside a conversation as the window sees it (page.ts's `PageState`).
#[derive(Clone, Debug, PartialEq)]
pub struct PageState {
    /// What it shows now; empty before anything loaded.
    pub address: String,
    pub title: String,
    pub loading: bool,
    pub back: bool,
    pub forward: bool,
    pub viewport: Viewport,
    pub line: Option<Line>,
    /// The lead (or the coordinator, beside its conversation) is acting on it now.
    pub working: bool,
    /// The person is pointing at it, to comment on it.
    pub pointing: bool,
    /// Of the page of a run on a worker, the files that came during its load, for progress before the app draws.
    pub preview_files: Option<usize>,
}

/// Where the person sends a page from its bar (page.ts's `PageMove`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageMove {
    Back,
    Forward,
    Reload,
    Stop,
}

/// The host and port an address answers at; empty where it has none (pages.ts's `hostOf`).
pub fn host_of(address: &str) -> String {
    let Some((_, rest)) = address.split_once("://") else {
        return String::new();
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    authority.rsplit('@').next().unwrap_or("").to_owned()
}

/// The address a page with nothing loaded yet stands at.
const BLANK: &str = "about:blank";

struct Held {
    page: PageId,
    standing: Arc<Mutex<Standing>>,
    watchers: Arc<Mutex<Vec<Sender<PageEvent>>>>,
    newest: Arc<Mutex<Option<PageEvent>>>,
    logs: Arc<Mutex<Logs>>,
    /// Whether its conversation is on show, and since when it hasn't been.
    shown: bool,
    hidden_since: Instant,
    /// Calls under way on it: a page an agent is at work on stays awake.
    calls: usize,
    /// Those of them that act on it, as the window says who is at work.
    acting: usize,
}

/// Where a page that went to sleep was, to open there again.
#[derive(Clone, Debug)]
struct Asleep {
    url: String,
    title: String,
}

/// How many pages whose conversations aren't on show are kept awake; past them, those hidden longest sleep
/// (pages.ts's `KEPT_HIDDEN`).
pub const KEPT_HIDDEN: usize = 3;

/// What a window is told as a page opens or goes for an owner.
pub type Told = Arc<dyn Fn(&str, Option<PageId>) + Send + Sync>;

/// The pages beside the conversations.
#[derive(Clone)]
pub struct Beside {
    web: Web,
    overlay: Arc<String>,
    mac: bool,
    pages: Arc<Mutex<HashMap<String, Held>>>,
    asleep: Arc<Mutex<HashMap<String, Asleep>>>,
    told: Arc<Mutex<Option<Told>>>,
    /// The ways to runs on workers, once the app gives them.
    tunnels: Arc<OnceLock<Tunnels>>,
}

pub(crate) fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

fn whose(owner: &Owner) -> Whose {
    match owner.kind {
        OwnerKind::Task => Whose::Task,
        OwnerKind::Project => Whose::Project,
    }
}

impl Beside {
    /// `overlay` is the in-page driver's script (Electron's `dist/overlay/overlay.js`).
    pub fn new(web: Web, overlay: String) -> Self {
        Self {
            web,
            overlay: Arc::new(overlay),
            mac: cfg!(target_os = "macos"),
            pages: Arc::default(),
            asleep: Arc::default(),
            told: Arc::default(),
            tunnels: Arc::default(),
        }
    }

    /// How pages reach runs on workers; given once, before one opens.
    pub fn set_tunnels(&self, tunnels: Tunnels) {
        let _ = self.tunnels.set(tunnels);
    }

    /// The address a page loads for one asked for: a run on a worker's is its tunnel's, made where there is none yet.
    /// `None` where it can't be made.
    fn through(&self, owner: &str, address: &str) -> Option<String> {
        match target_of(address) {
            None => Some(address.to_owned()),
            Some(target) => self.tunnels.get()?.reach(owner, &target).ok(),
        }
    }

    /// Sends a page to an address, its helper told first of the tunnels its owner's pages opened.
    pub(crate) fn go(&self, owner: &str, page: PageId, url: &str) {
        self.say_ways(owner, page);
        self.web.send(ToHelper::Navigate {
            page,
            url: url.to_owned(),
        });
    }

    fn say_ways(&self, owner: &str, page: PageId) {
        let ways = (self.tunnels.get()).map_or_else(Vec::new, |tunnels| tunnels.ways(owner));
        if !ways.is_empty() {
            self.web.send(ToHelper::Ways { page, ways });
        }
    }

    /// The in-page driver's script.
    pub(crate) fn overlay(&self) -> &str {
        &self.overlay
    }

    pub(crate) fn mac(&self) -> bool {
        self.mac
    }

    /// The web content its pages open in.
    pub fn web(&self) -> Web {
        self.web.clone()
    }

    /// Who is told as a page opens (`Some`) or goes (`None`) for an owner's id.
    pub fn on_change(&self, told: Told) {
        *locked(&self.told) = Some(told);
    }

    fn tell(&self, owner: &str, page: Option<PageId>) {
        let told = locked(&self.told).clone();
        if let Some(told) = told {
            told(owner, page);
        }
    }

    /// The page open for an owner's id.
    pub fn page_of(&self, owner: &str) -> Option<PageId> {
        locked(&self.pages).get(owner).map(|held| held.page)
    }

    /// Watches an owner's page: its frames and lines from now, the newest frame first.
    pub fn watch(&self, owner: &str) -> Option<(PageId, Receiver<PageEvent>)> {
        let pages = locked(&self.pages);
        let held = pages.get(owner)?;
        let (tell, heard) = mpsc::channel();
        if let Some(newest) = locked(&held.newest).clone() {
            let _ = tell.send(newest);
        }
        let standing = locked(&held.standing);
        let _ = tell.send(PageEvent::Said(FromHelper::Address {
            page: held.page,
            url: standing.url.clone(),
            can_back: standing.back,
            can_forward: standing.forward,
            loading: standing.loading,
        }));
        let _ = tell.send(PageEvent::Said(FromHelper::Title {
            page: held.page,
            title: standing.title.clone(),
        }));
        drop(standing);
        locked(&held.watchers).push(tell);
        Some((held.page, heard))
    }

    /// Closes the pages of owners whose tasks are settled or projects removed (`settled`/`forget` in main).
    pub fn settle(&self, owners: &[String]) {
        for owner in owners {
            locked(&self.asleep).remove(owner);
            let held = locked(&self.pages).remove(owner);
            if let Some(held) = held {
                self.web.close(held.page);
                self.tell(owner, None);
            }
            if let Some(tunnels) = self.tunnels.get() {
                tunnels.release(owner);
            }
            // What its pages kept goes with it, once CEF has let go of the files.
            let folder = owner_of_str(owner).and_then(|owner| {
                self.web
                    .profile_dir(partition_of(&owner).trim_start_matches("persist:"))
            });
            if let Some(folder) = folder {
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(2));
                    let _ = std::fs::remove_dir_all(folder);
                });
            }
        }
    }

    /// Carries out a call the runtime sent for `owner`: the answer's value (`{ text, picture? }`) or why not.
    pub fn call(&self, owner: &Value, call: &Value) -> Result<Value, String> {
        let (owner, call) = read_request(owner, call)?;
        let answer = self.run(&owner, &call)?;
        let mut value = json!({ "text": answer.text });
        if let Some(picture) = answer.picture {
            value["picture"] =
                json!({ "png": picture.png, "width": picture.width, "height": picture.height });
        }
        Ok(value)
    }

    fn said(text: String) -> Result<Answer, String> {
        Ok(Answer {
            text,
            picture: None,
        })
    }

    fn run(&self, owner: &Owner, call: &PageCall) -> Result<Answer, String> {
        let asleep = locked(&self.asleep).get(&owner.id).cloned();
        if let (Some(asleep), None) = (&asleep, self.page_of(&owner.id)) {
            if matches!(call, PageCall::State) {
                let title = if asleep.title.is_empty() {
                    String::new()
                } else {
                    format!(", “{}”", asleep.title)
                };
                return Self::said(format!(
                    "At {}{title}, asleep; it wakes where it was when a tool needs it.",
                    asleep.url
                ));
            }
            // Woken where it was, its profile as it was, before the call is carried out.
            let (page, standing) = self.open(owner, &asleep.url)?;
            self.loaded(page, &standing, Some(0))?;
        }
        // A page hidden draws nothing: while an agent acts on it, it draws (off screen), and is hidden again after.
        let hidden = locked(&self.pages).get_mut(&owner.id).and_then(|held| {
            held.calls += 1;
            (!held.shown && held.calls == 1).then_some(held.page)
        });
        if let Some(page) = hidden {
            self.web.send(ToHelper::Shown { page, shown: true });
        }
        // The window says who is at work on the page while a call acts on it.
        let acts = !matches!(call, PageCall::State | PageCall::Logs { .. });
        if acts {
            self.working(&owner.id, 1);
        }
        let done = self.run_awake(owner, call);
        if acts {
            self.working(&owner.id, -1);
        }
        let still_hidden = locked(&self.pages).get_mut(&owner.id).and_then(|held| {
            held.calls = held.calls.saturating_sub(1);
            (!held.shown && held.calls == 0).then_some(held.page)
        });
        if let (Some(page), Some(_)) = (still_hidden, hidden) {
            self.web.send(ToHelper::Shown { page, shown: false });
        }
        self.sleep();
        done
    }

    /// Whether an owner's conversation is on show: a page shown is kept awake, and one asleep wakes where it was; a
    /// page hidden may go to sleep, past the few kept.
    pub fn shown(&self, owner: &str, shown: bool) {
        let asleep = locked(&self.asleep).get(owner).cloned();
        if let (true, Some(asleep), Some(named)) = (shown, asleep, owner_of_str(owner))
            && self.page_of(owner).is_none()
        {
            let _ = self.open(&named, &asleep.url);
        }
        let told = locked(&self.pages).get_mut(owner).map(|held| {
            if held.shown && !shown {
                held.hidden_since = Instant::now();
            }
            held.shown = shown;
            held.page
        });
        // Hidden, a page draws nothing and its timers slow, as a hidden view's in Electron.
        if let Some(page) = told {
            self.web.send(ToHelper::Shown { page, shown });
        }
        self.sleep();
    }

    /// Whether an owner's page is asleep.
    pub fn is_asleep(&self, owner: &str) -> bool {
        locked(&self.asleep).contains_key(owner)
    }

    /// Closes the pages hidden longest, past the few kept, remembering where each was (pages.ts's `sleep`). Asleep, a
    /// page isn't closed for the person: it opens again where it was, its profile as it was.
    fn sleep(&self) {
        let mut pages = locked(&self.pages);
        let mut hidden: Vec<(String, Instant)> = pages
            .iter()
            .filter(|(_, held)| !held.shown && held.calls == 0)
            .map(|(owner, held)| (owner.clone(), held.hidden_since))
            .collect();
        hidden.sort_by_key(|(_, since)| *since);
        let sleeping = hidden.len().saturating_sub(KEPT_HIDDEN);
        for (owner, _) in hidden.into_iter().take(sleeping) {
            if let Some(held) = pages.remove(&owner) {
                let standing = locked(&held.standing);
                locked(&self.asleep).insert(
                    owner,
                    Asleep {
                        url: standing.url.clone(),
                        title: standing.title.clone(),
                    },
                );
                drop(standing);
                self.web.close(held.page);
            }
        }
    }

    fn run_awake(&self, owner: &Owner, call: &PageCall) -> Result<Answer, String> {
        let held = locked(&self.pages)
            .get(&owner.id)
            .map(|held| (held.page, held.standing.clone(), held.logs.clone()));
        // A dialog holds everything in the page until it is answered.
        let dialog = held
            .as_ref()
            .and_then(|(_, standing, _)| locked(standing).dialog.clone());
        if let (Some((kind, words)), false) = (
            &dialog,
            matches!(call, PageCall::State | PageCall::Dialog { .. }),
        ) {
            return Err(format!(
                "The page shows a {kind} (“{words}”), which holds everything in it until it is answered: page_dialog answers it."
            ));
        }
        // Every press in it is the person's while they point at it to comment.
        let pointing = held
            .as_ref()
            .is_some_and(|(_, standing, _)| locked(standing).pointing);
        let reads = matches!(
            call,
            PageCall::State
                | PageCall::Logs { .. }
                | PageCall::Snapshot { .. }
                | PageCall::Screenshot { .. }
                | PageCall::Wait { .. }
        );
        if pointing && !reads {
            return Err(crate::drive::words::POINTING.to_owned());
        }
        match (call, held) {
            (PageCall::State, None) => Self::said(nothing_open(whose(owner))),
            (PageCall::State, Some((_, standing, _))) => {
                let standing = locked(&standing);
                Self::said(format!(
                    "Open at {}{}{}{}.",
                    standing.url,
                    if standing.title.is_empty() {
                        String::new()
                    } else {
                        format!(", “{}”", standing.title)
                    },
                    if standing.loading {
                        ", still loading"
                    } else {
                        ""
                    },
                    match &standing.dialog {
                        Some((kind, words)) => format!(", showing a {kind}: “{words}”"),
                        None => String::new(),
                    },
                ))
            }
            (PageCall::Open { url }, held) => {
                let url = self.through(&owner.id, url).ok_or(NO_TUNNEL)?;
                // The loads counted before the page is asked to go: one that ends before the wait for it begins
                // (a local page, on a slow start) is still the load this call started.
                let (page, standing, before) = match held {
                    Some((page, standing, _)) => {
                        let before = locked(&standing).loads;
                        self.go(&owner.id, page, &url);
                        (page, standing, before)
                    }
                    None => {
                        let (page, standing) = self.open(owner, &url)?;
                        (page, standing, 0)
                    }
                };
                self.loaded(page, &standing, Some(before))
            }
            (_, None) => Err(nothing_open(whose(owner))),
            (PageCall::Dialog { accept, text }, Some((page, standing, _))) => {
                if locked(&standing).dialog.take().is_none() {
                    return Err("No dialog is showing.".into());
                }
                self.web.send(ToHelper::Answer {
                    page,
                    accept: *accept,
                    text: text.clone(),
                });
                Self::said(
                    if *accept {
                        "Accepted the dialog."
                    } else {
                        "Dismissed the dialog."
                    }
                    .into(),
                )
            }
            (PageCall::Move { r#move }, Some((page, standing, _))) => {
                let before = locked(&standing).loads;
                let to = match r#move {
                    PageMoveWord::Back => "back",
                    PageMoveWord::Forward => "forward",
                    PageMoveWord::Reload => "reload",
                    PageMoveWord::Stop => "stop",
                };
                self.web.send(ToHelper::Move {
                    page,
                    to: to.into(),
                });
                if matches!(r#move, PageMoveWord::Stop) {
                    return Self::said("Stopped loading.".into());
                }
                self.loaded(page, &standing, Some(before))
            }
            (PageCall::Viewport { viewport }, Some((page, standing, _))) => {
                let viewport = match viewport {
                    PageViewport::Fit => Viewport::Fit,
                    PageViewport::Desktop => Viewport::Desktop,
                    PageViewport::Laptop => Viewport::Laptop,
                    PageViewport::Tablet => Viewport::Tablet,
                    PageViewport::Phone => Viewport::Phone,
                };
                locked(&standing).viewport = viewport;
                let done = self.emulate(page, &standing);
                self.changed(&owner.id);
                done
            }
            (PageCall::Logs { since, kind }, Some((_, _, logs))) => {
                let which = match kind {
                    AskedLogs::All => Which::All,
                    AskedLogs::Console => Which::Console,
                    AskedLogs::Network => Which::Network,
                };
                let logs = locked(&logs);
                let read = read_logs(&logs, *since, which, MOST_READ);
                Self::said(log_words(&read, *since, which))
            }
            (call, Some((page, _, _))) => {
                let devtools = self.web.devtools(page).ok_or("the page closed")?;
                Agent::new(&devtools, &self.overlay, self.mac).run(call)
            }
        }
    }

    /// Lays the page out at its viewport's size and draws it at its scale, as pages.ts's `emulate` does: a device's
    /// size, with a mobile browser's touch and user agent for a phone or a tablet, drawn `scale` smaller where the
    /// window's place for it is smaller than the device; or as the view is (`fit`), the emulation cleared.
    fn emulate(&self, page: PageId, standing: &Arc<Mutex<Standing>>) -> Result<Answer, String> {
        let (viewport, scale, was_mobile, emulating) = {
            let standing = locked(standing);
            (
                standing.viewport,
                standing.scale,
                standing.mobile,
                standing.emulating.clone(),
            )
        };
        let device = device_of(viewport);
        let key = device.map(|_| format!("{}:{scale:.4}", viewport.as_str()));
        let said = |device: Option<crate::devices::Device>| match device {
            None => "The page fits the view again.".to_owned(),
            Some(device) => format!("The page is {} by {} now.", device.width, device.height),
        };
        if key == emulating && (device.is_some() || !was_mobile) {
            return Self::said(said(device));
        }
        let devtools = self.web.devtools(page).ok_or("the page closed")?;
        let within = Duration::from_secs(10);
        let version = devtools.call("Browser.getVersion", json!({}), within)?;
        let agent = browser_agent(version["userAgent"].as_str().unwrap_or(""));
        let mobile = device.is_some_and(|device| device.mobile);
        {
            let mut standing = locked(standing);
            standing.emulating = key;
            standing.mobile = mobile;
        }
        let Some(device) = device else {
            devtools.call("Emulation.clearDeviceMetricsOverride", json!({}), within)?;
            devtools.call(
                "Emulation.setTouchEmulationEnabled",
                json!({ "enabled": false }),
                within,
            )?;
            devtools.call(
                "Emulation.setEmitTouchEventsForMouse",
                json!({ "enabled": false }),
                within,
            )?;
            devtools.call(
                "Emulation.setUserAgentOverride",
                json!({ "userAgent": agent }),
                within,
            )?;
            if was_mobile {
                self.web.send(ToHelper::Move {
                    page,
                    to: "reload".into(),
                });
            }
            return Self::said(said(None));
        };
        devtools.call(
            "Emulation.setDeviceMetricsOverride",
            json!({
                "width": device.width, "height": device.height, "deviceScaleFactor": 0, "mobile": device.mobile,
                "scale": scale, "screenWidth": device.width, "screenHeight": device.height,
            }),
            within,
        )?;
        devtools.call(
            "Emulation.setTouchEmulationEnabled",
            json!({ "enabled": device.mobile, "maxTouchPoints": if device.mobile { 5 } else { 0 } }),
            within,
        )?;
        devtools.call(
            "Emulation.setEmitTouchEventsForMouse",
            json!({ "enabled": device.mobile, "configuration": "mobile" }),
            within,
        )?;
        let chrome = version["product"]
            .as_str()
            .unwrap_or("")
            .trim_start_matches("Chrome/")
            .to_owned();
        let user_agent = if device.mobile {
            mobile_agent(&chrome, device)
        } else {
            agent
        };
        devtools.call(
            "Emulation.setUserAgentOverride",
            json!({ "userAgent": user_agent }),
            within,
        )?;
        // A site reads the agent as it serves the page: a change between a phone's and a computer's is seen from the
        // next load.
        if device.mobile != was_mobile {
            self.web.send(ToHelper::Move {
                page,
                to: "reload".into(),
            });
        }
        Self::said(said(Some(device)))
    }

    /// Tells an owner's watchers that what is said of its page changed.
    pub(crate) fn changed(&self, owner: &str) {
        let watchers = locked(&self.pages)
            .get(owner)
            .map(|held| held.watchers.clone());
        if let Some(watchers) = watchers {
            locked(&watchers).retain(|watcher| watcher.send(PageEvent::Changed).is_ok());
        }
    }

    /// A call that acts on the page starts (`1`) or ends (`-1`): the window says who is at work on it meanwhile.
    fn working(&self, owner: &str, by: i32) {
        let told = locked(&self.pages).get_mut(owner).is_some_and(|held| {
            let was = held.acting > 0;
            held.acting = if by > 0 {
                held.acting + 1
            } else {
                held.acting.saturating_sub(1)
            };
            was != (held.acting > 0)
        });
        if told {
            self.changed(owner);
        }
    }

    pub(crate) fn held(&self, owner: &str) -> Option<(PageId, Arc<Mutex<Standing>>)> {
        locked(&self.pages)
            .get(owner)
            .map(|held| (held.page, held.standing.clone()))
    }

    fn say(&self, owner: &str, line: Option<Line>) {
        if let Some((_, standing)) = self.held(owner) {
            locked(&standing).line = line;
            self.changed(owner);
        }
    }

    /// How an owner's page stands, as its bar shows it; `None` where none is open.
    pub fn state(&self, owner: &str) -> Option<PageState> {
        let pages = locked(&self.pages);
        let held = pages.get(owner)?;
        let standing = locked(&held.standing);
        Some(PageState {
            address: if standing.url == BLANK {
                String::new()
            } else {
                standing.url.clone()
            },
            title: standing.title.clone(),
            loading: standing.loading,
            back: standing.back,
            forward: standing.forward,
            viewport: standing.viewport,
            line: standing.line.clone(),
            working: held.acting > 0,
            pointing: standing.pointing,
            preview_files: (self.tunnels.get())
                .and_then(|tunnels| tunnels.run_of(&standing.url))
                .map(|_| standing.preview_files),
        })
    }

    /// Opens what the person typed, or a link they pressed, beside an owner's conversation (pages.ts's `open`): the
    /// owner's page goes there, opened first where it has none, or its line says why not. `false` for no owner.
    pub fn person_open(&self, owner: &str, address: &str) -> Result<bool, String> {
        let Some(named) = owner_of_str(owner) else {
            return Ok(false);
        };
        let run = target_of(address).is_some();
        let Some(address) = self.through(owner, address) else {
            // A run whose tunnel can't be made didn't answer.
            if self.held(owner).is_none() {
                self.open(&named, BLANK)?;
            }
            let host = "localhost".to_owned();
            self.say(owner, Some(Line::Failed { host }));
            return Ok(true);
        };
        let typed = typed_address(&address);
        let verdict = typed
            .as_deref()
            .map(|typed| (refusal_of(typed, FrameKind::Top), sign_in_of(typed)));
        let goes = match (&typed, verdict) {
            (Some(typed), Some((None, None))) => Some(typed.clone()),
            _ => None,
        };
        let there = self.held(owner);
        let opened_already = there.is_some();
        let held = match there {
            Some(held) => held,
            None => self.open(&named, goes.as_deref().unwrap_or(BLANK))?,
        };
        match (typed, verdict) {
            (None, _) | (_, None) => self.say(owner, Some(Line::Refused(Refusal::Address))),
            (_, Some((Some(refusal), _))) => self.say(owner, Some(Line::Refused(refusal))),
            (Some(_), Some((None, Some(service)))) => self.say(owner, Some(Line::SignIn(service))),
            (Some(typed), Some((None, None))) => {
                locked(&held.1).line = None;
                // A run opened again loads again, as it may have started since.
                if opened_already && (run || locked(&held.1).url != typed) {
                    self.go(owner, held.0, &typed);
                }
                self.changed(owner);
            }
        }
        Ok(true)
    }

    /// The sign-in the person's browser opens instead, where what they typed is one.
    pub fn sign_in(address: &str) -> Option<String> {
        let typed = typed_address(address)?;
        (refusal_of(&typed, FrameKind::Top).is_none() && sign_in_of(&typed).is_some())
            .then_some(typed)
    }

    /// Sends an owner's page back, forward, to load again or to stop loading (pages.ts's `going`).
    pub fn person_move(&self, owner: &str, to: PageMove) {
        let Some((page, standing)) = self.held(owner) else {
            return;
        };
        let to = match to {
            PageMove::Back => "back",
            PageMove::Forward => "forward",
            PageMove::Reload => "reload",
            PageMove::Stop => "stop",
        };
        self.web.send(ToHelper::Move {
            page,
            to: to.into(),
        });
        let cleared = {
            let mut standing = locked(&standing);
            let clears = matches!(
                standing.line,
                Some(Line::Failed { .. } | Line::Preview | Line::Gone)
            );
            if clears {
                standing.line = None;
            }
            clears
        };
        if cleared {
            self.changed(owner);
        }
    }

    /// Lays an owner's page out at a viewport's size (pages.ts's `viewport`), drawn `scale` smaller where its place in
    /// the window is smaller than the device. Blocking: it asks the page's DevTools.
    pub fn set_viewport(&self, owner: &str, viewport: Viewport, scale: f64) {
        let Some((page, standing)) = self.held(owner) else {
            return;
        };
        {
            let mut standing = locked(&standing);
            standing.viewport = viewport;
            standing.scale = scale;
        }
        self.changed(owner);
        let _ = self.emulate(page, &standing);
    }

    /// Takes the line under an owner's page's bar away.
    pub fn dismiss(&self, owner: &str) {
        self.say(owner, None);
    }

    /// The address the person's browser opens for an owner's page: the page's own, or, with a refused download, the
    /// download's, which is then done with (pages.ts's `outside`).
    pub fn outside(&self, owner: &str, download: bool) -> Option<String> {
        let (_, standing) = self.held(owner)?;
        let address = {
            let mut standing = locked(&standing);
            if download {
                standing.line = None;
                standing.download.take()
            } else {
                Some(standing.url.clone())
            }
        };
        if download {
            self.changed(owner);
        }
        address.filter(|address| refusal_of(address, FrameKind::Top).is_none())
    }

    /// Closes an owner's page at the person's word: it isn't kept asleep, and its watchers hear it gone.
    pub fn close(&self, owner: &str) {
        locked(&self.asleep).remove(owner);
        let held = locked(&self.pages).remove(owner);
        if let Some(held) = held {
            self.web.close(held.page);
            self.tell(owner, None);
        }
        if let Some(tunnels) = self.tunnels.get() {
            tunnels.release(owner);
        }
    }

    /// Clears what an owner's pages kept (cookies, storage, cache) at the person's word, and loads its page again
    /// (pages.ts's `clear`). Blocking: it asks the page's DevTools.
    pub fn clear(&self, owner: &str) -> Result<(), String> {
        let (page, _) = self.held(owner).ok_or("no page is open")?;
        let devtools = self.web.devtools(page).ok_or("the page closed")?;
        let within = Duration::from_secs(10);
        devtools.call("Network.clearBrowserCookies", json!({}), within)?;
        devtools.call("Network.clearBrowserCache", json!({}), within)?;
        devtools.call(
            "Storage.clearDataForOrigin",
            json!({ "origin": "*", "storageTypes": "all" }),
            within,
        )?;
        self.web.send(ToHelper::Move {
            page,
            to: "reload".into(),
        });
        Ok(())
    }

    /// Opens an owner's page, in its own profile, keeping what it says.
    fn open(&self, owner: &Owner, url: &str) -> Result<(PageId, Arc<Mutex<Standing>>), String> {
        let standing = Arc::new(Mutex::new(Standing {
            url: url.to_owned(),
            loading: url != BLANK,
            scale: 1.0,
            ..Standing::default()
        }));
        let watchers: Arc<Mutex<Vec<Sender<PageEvent>>>> = Arc::default();
        let newest: Arc<Mutex<Option<PageEvent>>> = Arc::default();
        let logs = Arc::new(Mutex::new(logs_of(CAPACITY, 0)));
        let (keep, kept) = (
            standing.clone(),
            (watchers.clone(), newest.clone(), logs.clone()),
        );
        let pages = self.pages.clone();
        let owner_id = owner.id.clone();
        // The folder Electron's partition kept it in (`task-<hex>`), so what a page kept is found the same way.
        let profile = partition_of(owner)
            .trim_start_matches("persist:")
            .to_owned();
        let ways = (self.tunnels.get()).map_or_else(Vec::new, |tunnels| tunnels.ways(&owner.id));
        let page = self
            .web
            .open_through(
                Opening {
                    url: url.to_owned(),
                    width: UNSHOWN.0,
                    height: UNSHOWN.1,
                    scale: 1.0,
                    purpose: Purpose::Beside,
                    profile: Some(profile),
                    listening: Vec::new(),
                    allowed: Vec::new(),
                },
                ways,
                move |event| {
                    let (watchers, newest, logs) = &kept;
                    match &event {
                        PageEvent::Frame { .. } => *locked(newest) = Some(event.clone()),
                        PageEvent::Said(FromHelper::Address {
                            url,
                            loading,
                            can_back,
                            can_forward,
                            ..
                        }) => {
                            let mut standing = locked(&keep);
                            if !url.is_empty() {
                                standing.url = url.clone();
                            }
                            if standing.loading && !loading {
                                standing.loads += 1;
                            }
                            if *loading {
                                standing.failed = None;
                            }
                            // A new page clears what was said of the last.
                            if *loading && !standing.loading {
                                standing.line = None;
                                standing.preview_files = 0;
                            }
                            standing.loading = *loading;
                            standing.back = *can_back;
                            standing.forward = *can_forward;
                        }
                        PageEvent::Said(FromHelper::Title { title, .. }) => {
                            locked(&keep).title = title.clone()
                        }
                        PageEvent::Said(FromHelper::Dialog { kind, message, .. }) => {
                            locked(&keep).dialog = Some((kind.clone(), message.clone()));
                        }
                        PageEvent::Said(FromHelper::DialogClosed { .. }) => {
                            locked(&keep).dialog = None
                        }
                        PageEvent::Said(FromHelper::Failed { words, url, .. }) => {
                            locked(&keep).line = Some(Line::Failed { host: host_of(url) });
                            locked(&keep).failed = Some(format!("{url} didn’t load: {words}"));
                            locked(logs).add(LogKind::Network, "error", &format!("{url}: {words}"));
                        }
                        PageEvent::Said(FromHelper::Download { name, offered, .. }) => {
                            {
                                let mut standing = locked(&keep);
                                standing.line = Some(Line::Download {
                                    name: name.clone(),
                                    offered: offered.is_some(),
                                });
                                standing.download = offered.clone();
                            }
                            let to = if offered.is_some() {
                                ", offered to the person's browser"
                            } else {
                                ""
                            };
                            locked(logs).add(
                                LogKind::Network,
                                "warning",
                                &format!("a download of {name} was refused{to}"),
                            );
                        }
                        PageEvent::Said(FromHelper::Refused { url, why, .. }) => {
                            let refusal = [Refusal::File, Refusal::Scheme, Refusal::Address]
                                .into_iter()
                                .find(|refusal| refusal.as_str() == why);
                            if let (Some(refusal), false) = (refusal, url == BLANK) {
                                locked(&keep).line = Some(Line::Refused(refusal));
                            }
                            locked(logs).add(
                                LogKind::Network,
                                "error",
                                &format!("{url}: refused, {why}"),
                            );
                        }
                        PageEvent::Said(FromHelper::Fetched {
                            method,
                            url,
                            failed,
                            needed,
                            run,
                            ..
                        }) => {
                            if let Some(why) = failed {
                                let said = format!("{method} {url} {why}");
                                locked(logs).add(LogKind::Network, "error", &said);
                            }
                            let mut standing = locked(&keep);
                            // Of the run the page shows, not another its page asks something of.
                            let own = *run && host_of(url) == host_of(&standing.url);
                            let tells = if failed.is_some() {
                                let stops = own && *needed;
                                if stops {
                                    standing.line = Some(Line::Preview);
                                }
                                stops
                            } else {
                                if own && standing.loading {
                                    standing.preview_files += 1;
                                }
                                // A burst of modules needs only a few updates in the window.
                                own && standing.loading && standing.preview_files % 10 == 0
                            };
                            if !tells {
                                return;
                            }
                        }
                        PageEvent::Said(FromHelper::Outside { url, .. }) => {
                            if let Some(service) = sign_in_of(url) {
                                locked(&keep).line = Some(Line::SignIn(service));
                            }
                        }
                        PageEvent::Said(FromHelper::Asked { what, .. }) => {
                            let mut standing = locked(&keep);
                            let host = host_of(&standing.url);
                            standing.line = Some(Line::Asked {
                                asked: what.clone(),
                                host,
                            });
                        }
                        PageEvent::Said(FromHelper::Crashed { .. }) => {
                            locked(&keep).line = Some(Line::Gone)
                        }
                        PageEvent::Said(FromHelper::Closed { .. }) | PageEvent::Gone => {
                            let mut pages = locked(&pages);
                            if matches!(event, PageEvent::Gone)
                                || pages
                                    .get(&owner_id)
                                    .is_some_and(|held| Some(held.page) == page_in(&event))
                            {
                                pages.remove(&owner_id);
                            }
                        }
                        _ => {}
                    }
                    locked(watchers).retain(|watcher| watcher.send(event.clone()).is_ok());
                },
            )
            .map_err(|why| format!("Althar couldn’t open the page: {why:?}"))?;
        // The page's console, kept from its start for `logs`.
        if let Some(devtools) = self.web.devtools(page) {
            let logs = logs.clone();
            let events = devtools.events();
            let (said, told) = (standing.clone(), watchers.clone());
            std::thread::spawn(move || {
                for event in events {
                    match event["method"].as_str() {
                        // A link to a file on this computer, which Chromium keeps a page from following: said under
                        // the bar, as an address refused is (pages.ts's `console-message`).
                        Some("Log.entryAdded") => {
                            let entry = &event["params"]["entry"];
                            let (level, text) = (
                                entry["level"].as_str().unwrap_or(""),
                                entry["text"].as_str().unwrap_or(""),
                            );
                            if crate::guards::blocked_file(level, text) {
                                locked(&said).line = Some(Line::Refused(Refusal::File));
                                locked(&told)
                                    .retain(|watcher| watcher.send(PageEvent::Changed).is_ok());
                            }
                            locked(&logs).add(LogKind::Console, level, text);
                        }
                        Some("Runtime.consoleAPICalled") => {
                            let level =
                                event["params"]["type"].as_str().unwrap_or("log").to_owned();
                            let text: Vec<String> = event["params"]["args"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .map(|arg| {
                                    arg["value"]
                                        .as_str()
                                        .map(str::to_owned)
                                        .or_else(|| arg["description"].as_str().map(str::to_owned))
                                        .unwrap_or_else(|| arg["value"].to_string())
                                })
                                .collect();
                            locked(&logs).add(LogKind::Console, &level, &text.join(" "));
                        }
                        Some("Runtime.exceptionThrown") => {
                            let details = &event["params"]["exceptionDetails"];
                            let text = details["exception"]["description"]
                                .as_str()
                                .or(details["text"].as_str())
                                .unwrap_or("");
                            locked(&logs).add(LogKind::Console, "error", text);
                        }
                        _ => {}
                    }
                }
            });
            let enable = devtools.clone();
            std::thread::spawn(move || {
                let _ = enable.call("Runtime.enable", json!({}), Duration::from_secs(10));
                let _ = enable.call("Page.enable", json!({}), Duration::from_secs(10));
                let _ = enable.call("Log.enable", json!({}), Duration::from_secs(10));
            });
        }
        locked(&self.pages).insert(
            owner.id.clone(),
            Held {
                page,
                standing: standing.clone(),
                watchers,
                newest,
                logs,
                shown: false,
                hidden_since: Instant::now(),
                calls: 0,
                acting: 0,
            },
        );
        locked(&self.asleep).remove(&owner.id);
        self.tell(&owner.id, Some(page));
        Ok((page, standing))
    }

    /// Waits for the load a call started to end (one past `before`, or the first), and says where the page is.
    pub(crate) fn loaded(
        &self,
        _page: PageId,
        standing: &Arc<Mutex<Standing>>,
        before: Option<u64>,
    ) -> Result<Answer, String> {
        let since = before.unwrap_or_else(|| locked(standing).loads);
        let started = Instant::now();
        // A navigation starts a moment after it is asked for: a page still showing its last load isn't done yet.
        std::thread::sleep(Duration::from_millis(50));
        while started.elapsed() < LOAD {
            {
                let standing = locked(standing);
                if standing.loads > since && !standing.loading {
                    if let Some(failed) = &standing.failed {
                        return Err(failed.clone());
                    }
                    let title = if standing.title.is_empty() {
                        String::new()
                    } else {
                        format!(", “{}”", standing.title)
                    };
                    return Self::said(format!("Opened {}{title}.", standing.url));
                }
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        let standing = locked(standing);
        Self::said(format!("{} is still loading.", standing.url))
    }
}

fn page_in(event: &PageEvent) -> Option<PageId> {
    match event {
        PageEvent::Said(FromHelper::Closed { page }) => Some(*page),
        _ => None,
    }
}
