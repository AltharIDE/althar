//! The pages beside the conversations, as the runtime's tools reach them (`main/browser/pages.ts`, `bridge.ts`): one
//! page for each owner (a task, or a project), in the owner's own profile, opened where an agent asks for one and
//! kept while its task runs. A call the runtime sends is read, every field checked ([`crate::bridge`]), then carried
//! out ([`crate::driven`]). What the person does with their page from its bar is here.
//!
//! The viewport chosen is emulated, as Electron's was: the page lays out at the device's size, drawn smaller where the
//! window's place for it is.
//!
//! A window shows an owner's page by watching it ([`Beside::watch`]): its frames and lines go to every watcher, and
//! the newest frame to one that starts watching. The page is the agent's whether or not a window shows it, as in
//! Electron, where a page kept running in the background beside a conversation not on show.
//!
//! Blocking: each call is carried out on a thread of the shell's own.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::addresses::{FrameKind, Refusal, SignInService, refusal_of, sign_in_of, typed_address};
use crate::agent::Answer;
use crate::bridge::{PageCall, read_request};
use crate::cookies::{
    CookieKeep, Moment, Owner, clears_at, owner_of_folder, owner_of_str, partition_of,
};
use crate::devices::{Viewport, browser_agent, device_of, mobile_agent};
use crate::drive::PACE;
use crate::drive::logs::{CAPACITY, LogKind, Logs, logs_of};
use crate::drive::words::{PageDialog, Place, dialog_of};
use crate::driven::Desk;
use crate::protocol::{FromHelper, PageId, Purpose, ToHelper};
use crate::sites;
use crate::tunnels::{Tunnels, target_of};
use crate::web::{Opening, PageEvent, Web};

/// The size a page an agent opens is laid out at before a window shows it (`fit`: the window's, once it does).
pub const UNSHOWN: (u32, u32) = (1280, 800);
/// How long a page may take to load before the call that opened it answers anyway.
pub(crate) const LOAD: Duration = Duration::from_secs(15);

/// How a page stands, as its owner's calls see it.
#[derive(Default)]
pub(crate) struct Standing {
    pub(crate) url: String,
    pub(crate) title: String,
    pub(crate) loading: bool,
    /// Bumped each time a load ends, so a call can wait for the one it started.
    pub(crate) loads: u64,
    /// The dialog the page shows, which holds it.
    pub(crate) dialog: Option<PageDialog>,
    pub(crate) back: bool,
    pub(crate) forward: bool,
    /// The size it is laid out at, and how much smaller than that the window draws it.
    pub(crate) viewport: Viewport,
    pub(crate) scale: f64,
    /// The person is pointing at it, to comment on it.
    pub(crate) pointing: bool,
    /// Its comments' pins are drawn on it.
    pub(crate) pinned: bool,
    /// What it is emulated as now (`emulate`), so the same isn't asked twice.
    emulating: Option<String>,
    pub(crate) mobile: bool,
    pub(crate) line: Option<Line>,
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
pub(crate) const BLANK: &str = "about:blank";

pub(crate) struct Held {
    pub(crate) page: PageId,
    pub(crate) standing: Arc<Mutex<Standing>>,
    watchers: Arc<Mutex<Vec<Sender<PageEvent>>>>,
    newest: Arc<Mutex<Option<PageEvent>>>,
    pub(crate) logs: Arc<Mutex<Logs>>,
    /// Where the calls on it stand.
    pub(crate) desk: Arc<Desk>,
    /// Whether the window draws it, and since when it hasn't.
    shown: bool,
    hidden_since: Instant,
    /// How it was laid out as it was hidden, while it is laid out as hidden ones are.
    fitted: Option<Fitted>,
    /// Calls under way on it: a page an agent is at work on stays awake.
    calls: usize,
    /// An agent is acting on it, or was a moment ago, as the window says; and how many times that was said anew.
    working: bool,
    works: u64,
}

/// How a page was laid out where it was shown: the size its view gave it, and its viewport's scale there; and the size it
/// has hidden.
#[derive(Clone, Copy)]
struct Fitted {
    size: (u32, u32, f32),
    scale: (Viewport, f64),
    hidden: (u32, u32, f32),
}

/// Where a page that went to sleep was, to open there again.
#[derive(Clone, Debug)]
pub(crate) struct Asleep {
    pub(crate) url: String,
    pub(crate) title: String,
    /// The size it was laid out at, and where its log stood: a mark an agent holds goes on from there.
    pub(crate) viewport: Viewport,
    pub(crate) mark: u64,
    /// It didn't go to sleep: what drew it stopped, which its bar says until it is loaded again.
    pub(crate) stopped: bool,
}

impl Asleep {
    fn of(standing: &Standing, mark: u64) -> Asleep {
        Asleep {
            url: standing.url.clone(),
            title: standing.title.clone(),
            viewport: standing.viewport,
            mark,
            stopped: false,
        }
    }
}

/// How long the person has pages keep their cookies and storage, now.
pub type Keep = Arc<dyn Fn() -> CookieKeep + Send + Sync>;

/// Opens an address in the person's own browser.
pub type Outside = Arc<dyn Fn(&str) + Send + Sync>;

/// How many pages whose conversations aren't on show are kept awake; past them, those hidden longest sleep
/// (pages.ts's `KEPT_HIDDEN`).
pub const KEPT_HIDDEN: usize = 3;

/// How long CEF has to let go of a page's files once it is closed.
const LETS_GO: Duration = Duration::from_secs(2);

/// What a window is told as a page opens or goes for an owner.
pub type Told = Arc<dyn Fn(&str, Option<PageId>) + Send + Sync>;

/// The pages beside the conversations.
#[derive(Clone)]
pub struct Beside {
    web: Web,
    overlay: Arc<String>,
    mac: bool,
    pub(crate) pages: Arc<Mutex<HashMap<String, Held>>>,
    pub(crate) asleep: Arc<Mutex<HashMap<String, Asleep>>>,
    told: Arc<Mutex<Option<Told>>>,
    /// The ways to runs on workers, once the app gives them.
    tunnels: Arc<OnceLock<Tunnels>>,
    /// The person's browser, once the app gives it.
    outside: Arc<OnceLock<Outside>>,
    /// Althar has no window open.
    windowless: Arc<AtomicBool>,
    /// How long pages keep their cookies and storage, as the person set it.
    keep: Arc<OnceLock<Keep>>,
    /// The owners whose page is in a tab of its own.
    tabbed: Arc<Mutex<HashSet<String>>>,
    /// How many times each owner's page was opened: what a page kept is thrown away only where none was opened since.
    opens: Arc<Mutex<HashMap<String, u64>>>,
    /// How many times each owner's page was closed: one asked for before its engine was here isn't opened once closed.
    closes: Arc<Mutex<HashMap<String, u64>>>,
    /// Althar is quitting: agents drive no page any more.
    quitting: Arc<AtomicBool>,
}

pub(crate) fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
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
            outside: Arc::default(),
            windowless: Arc::default(),
            keep: Arc::default(),
            tabbed: Arc::default(),
            opens: Arc::default(),
            closes: Arc::default(),
            quitting: Arc::default(),
        }
    }

    /// How long the person has pages keep what they keep; given once, as Althar starts, when what a quit left behind that was
    /// to go with it goes. What a task kept that was settled while Althar wasn't running goes
    /// once the runtime is there to say so ([`Beside::owners_kept`]).
    pub fn set_keep(&self, keep: Keep) {
        if self.keep.set(keep).is_err() || !clears_at(self.keeps(), Moment::Started) {
            return;
        }
        let beside = self.clone();
        std::thread::spawn(move || {
            for (folder, owner) in beside.web.profiles() {
                let owner = owner_of_folder(&owner);
                if owner.is_some_and(|owner| beside.page_of(&owner.id).is_none()) {
                    let _ = std::fs::remove_dir_all(folder);
                }
            }
        });
    }

    /// Althar quits: what its pages keep only until then goes, once the helper has let go of the files. Blocking.
    pub fn quit(&self) {
        if !clears_at(self.keeps(), Moment::Quit) {
            return;
        }
        self.web.stop_now();
        for (folder, owner) in self.web.profiles() {
            if owner_of_folder(&owner).is_some() {
                let _ = std::fs::remove_dir_all(folder);
            }
        }
    }

    /// Whether how long pages keep things is known: nothing is thrown away on a guess.
    pub fn knows_keep(&self) -> bool {
        self.keep.get().is_some()
    }

    /// How long pages keep their cookies: until the task is done, where the person's choice isn't known yet.
    pub fn keeps(&self) -> CookieKeep {
        self.keep.get().map_or(CookieKeep::Task, |keep| keep())
    }

    /// Where a sign-in an agent asks for goes; given once.
    pub fn set_outside(&self, outside: Outside) {
        let _ = self.outside.set(outside);
    }

    pub(crate) fn goes_outside(&self, address: &str) {
        if let Some(outside) = self.outside.get() {
            outside(address);
        }
    }

    /// Whether Althar has a window open: agents drive a page only while it does.
    pub fn set_window(&self, open: bool) {
        self.windowless.store(!open, Ordering::SeqCst);
    }

    /// Althar is quitting: a call of an agent's hears that the page is going.
    pub fn set_quitting(&self) {
        self.quitting.store(true, Ordering::SeqCst);
    }

    pub(crate) fn is_quitting(&self) -> bool {
        self.quitting.load(Ordering::SeqCst)
    }

    pub(crate) fn has_window(&self) -> bool {
        !self.windowless.load(Ordering::SeqCst)
    }

    /// An owner's page shows in a tab of its own, or no longer does.
    pub fn set_tabbed(&self, owner: &str, tabbed: bool) {
        let mut all = locked(&self.tabbed);
        if tabbed {
            all.insert(owner.to_owned());
        } else {
            all.remove(owner);
        }
    }

    /// Where the window draws an owner's page; none where it doesn't.
    pub(crate) fn shows(&self, owner: &str) -> Option<Place> {
        let shown = locked(&self.pages)
            .get(owner)
            .is_some_and(|held| held.shown);
        shown.then(|| {
            if locked(&self.tabbed).contains(owner) {
                Place::Tab
            } else {
                Place::Beside
            }
        })
    }

    /// How pages reach runs on workers; given once, before one opens.
    pub fn set_tunnels(&self, tunnels: Tunnels) {
        let _ = self.tunnels.set(tunnels);
    }

    /// The address a page loads for one asked for: a run on a worker's is its tunnel's, made where there is none yet.
    /// `None` where it can't be made.
    pub(crate) fn through(&self, owner: &str, address: &str) -> Option<String> {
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

    pub(crate) fn tell(&self, owner: &str, page: Option<PageId>) {
        let told = locked(&self.told).clone();
        if let Some(told) = told {
            told(owner, page);
        }
    }

    /// The page open for an owner's id.
    pub fn page_of(&self, owner: &str) -> Option<PageId> {
        locked(&self.pages).get(owner).map(|held| held.page)
    }

    /// Whether an owner has a page, open or asleep: one asleep opens again where it was as it is shown.
    pub fn has(&self, owner: &str) -> bool {
        self.page_of(owner).is_some() || self.is_asleep(owner)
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
        // One it shows already, which holds it until it is answered.
        if let Some(dialog) = &standing.dialog {
            let _ = tell.send(PageEvent::Said(FromHelper::Dialog {
                page: held.page,
                kind: dialog.r#type.as_str().to_owned(),
                message: dialog.message.clone(),
                default: dialog.default_prompt.clone(),
            }));
        }
        drop(standing);
        locked(&held.watchers).push(tell);
        Some((held.page, heard))
    }

    /// The owners whose pages kept something, for the runtime to say which are over (pages.ts's `ownersOnDisk`).
    pub fn owners_kept(&self) -> Vec<String> {
        let folders = self.web.profiles().into_iter();
        folders
            .filter_map(|(_, folder)| Some(owner_of_folder(&folder)?.id))
            .collect()
    }

    /// Tasks settled, or projects removed: their pages close and what they kept goes, unless the person has each site
    /// keep its own, which leaves both (pages.ts's `moment`).
    pub fn settle(&self, owners: &[String]) {
        if !clears_at(self.keeps(), Moment::Settled) {
            return;
        }
        for owner in owners {
            let slept = locked(&self.asleep).remove(owner);
            let held = locked(&self.pages).remove(owner);
            if let Some(held) = &held {
                self.web.close(held.page);
            }
            // One asleep has a tab too, which would open on nothing.
            if held.is_some() || slept.is_some() {
                self.tell(owner, None);
            }
            if let Some(tunnels) = self.tunnels.get() {
                tunnels.release(owner);
            }
            // What its pages kept goes with it, once CEF has let go of the files.
            if let Some(folder) = self.folder_of(owner) {
                self.throws_away(owner, folder);
            }
        }
    }

    /// Throws away what an owner's pages kept, once CEF has let go of the files, unless one is opened again meanwhile.
    fn throws_away(&self, owner: &str, folder: String) {
        let (beside, owner) = (self.clone(), owner.to_owned());
        let opened = locked(&self.opens).get(&owner).copied();
        std::thread::spawn(move || {
            std::thread::sleep(LETS_GO);
            // Held as it goes, so a page opened then opens on what is left of it: nothing.
            let opens = locked(&beside.opens);
            if opens.get(&owner).copied() == opened {
                let _ = std::fs::remove_dir_all(folder);
            }
        });
    }

    /// Carries out a call the runtime sent for `owner`: the answer's value (`{ text, picture? }`) or why not.
    pub fn call(&self, owner: &Value, call: &Value) -> Result<Value, String> {
        self.call_unless(owner, call, &AtomicBool::new(false))
    }

    /// Carries out a call, until `gave_up` says nobody waits for its answer: what hasn't begun then isn't done.
    pub fn call_unless(
        &self,
        owner: &Value,
        call: &Value,
        gave_up: &AtomicBool,
    ) -> Result<Value, String> {
        let (owner, call) = read_request(owner, call)?;
        let answer = self.run(&owner, &call, gave_up)?;
        let mut value = json!({ "text": answer.text });
        if let Some(picture) = answer.picture {
            value["picture"] =
                json!({ "png": picture.png, "width": picture.width, "height": picture.height });
        }
        Ok(value)
    }

    fn run(&self, owner: &Owner, call: &PageCall, gave_up: &AtomicBool) -> Result<Answer, String> {
        let done = self.driven(owner, call, gave_up);
        self.sleep();
        done
    }

    /// Carries out a call on a page, which draws meanwhile though nothing shows it: a page hidden draws nothing.
    pub(crate) fn drawing<R>(&self, owner: &str, work: impl FnOnce() -> R) -> R {
        let hidden = locked(&self.pages).get_mut(owner).and_then(|held| {
            held.calls += 1;
            (!held.shown && held.calls == 1).then_some(held.page)
        });
        if let Some(page) = hidden {
            self.web.send(ToHelper::Shown { page, shown: true });
        }
        let done = work();
        let still_hidden = locked(&self.pages).get_mut(owner).and_then(|held| {
            held.calls = held.calls.saturating_sub(1);
            (!held.shown && held.calls == 0).then_some(held.page)
        });
        if let Some(page) = still_hidden {
            self.web.send(ToHelper::Shown { page, shown: false });
        }
        done
    }

    /// Whether an owner's conversation is on show: a page shown is kept awake, and one asleep wakes where it was; a
    /// page hidden may go to sleep, past the few kept.
    pub fn shown(&self, owner: &str, shown: bool) {
        let asleep = locked(&self.asleep).get(owner).cloned();
        if let (true, Some(asleep), Some(named)) = (shown, asleep, owner_of_str(owner))
            && self.page_of(owner).is_none()
            && let Ok((page, standing)) = self.wake(&named, &asleep)
        {
            self.emulates(page, standing);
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
            if !shown {
                self.unseen(owner, page);
            } else {
                self.seen(owner, page);
            }
        }
        self.sleep();
    }

    /// Lays a page no conversation shows out at its viewport's own size, whole, for an agent to read and picture
    /// (pages.ts's `unseen`), until it is shown again.
    fn unseen(&self, owner: &str, page: PageId) {
        let Some((_, standing)) = self.held(owner) else {
            return;
        };
        let (size, scale) = {
            let mut standing = locked(&standing);
            let scale = (
                standing.viewport,
                std::mem::replace(&mut standing.scale, 1.0),
            );
            let size = device_of(standing.viewport).map_or(UNSHOWN, |device| {
                (device.width as u32, device.height as u32)
            });
            (size, scale)
        };
        let hidden = (size.0, size.1, 1.0);
        let before = self.web.size_of(page);
        if let Some(held) = locked(&self.pages).get_mut(owner) {
            // Hidden twice, it is as it was the first time.
            let (size, scale) = match held.fitted {
                Some(first) => (Some(first.size), first.scale),
                None => (before, scale),
            };
            held.fitted = size.map(|size| Fitted {
                size,
                scale,
                hidden,
            });
        }
        self.web.resize(page, size.0, size.1, 1.0);
        self.emulates(page, standing);
    }

    /// Lays a page shown again out as it was before it was hidden: its view, there all along, says its size only as that
    /// changes. One its view has given a size since keeps that.
    fn seen(&self, owner: &str, page: PageId) {
        let fitted = (locked(&self.pages).get_mut(owner)).and_then(|held| held.fitted.take());
        let (Some(fitted), Some((_, standing))) = (fitted, self.held(owner)) else {
            return;
        };
        if self.web.size_of(page) != Some(fitted.hidden) {
            return;
        }
        {
            let mut standing = locked(&standing);
            let (viewport, scale) = fitted.scale;
            if standing.viewport == viewport {
                standing.scale = scale;
            }
        }
        let (width, height, dots) = fitted.size;
        self.web.resize(page, width, height, dots);
        self.emulates(page, standing);
    }

    /// Emulates its viewport on a thread of its own: it asks the page's DevTools.
    fn emulates(&self, page: PageId, standing: Arc<Mutex<Standing>>) {
        let beside = self.clone();
        std::thread::spawn(move || {
            let _ = beside.emulate(page, &standing);
        });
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
                let mark = locked(&held.logs).mark();
                let kept = Asleep::of(&locked(&held.standing), mark);
                locked(&self.asleep).insert(owner, kept);
                self.web.close(held.page);
            }
        }
    }

    /// Lays the page out at its viewport's size and draws it at its scale, as pages.ts's `emulate` does: a device's
    /// size, with a mobile browser's touch and user agent for a phone or a tablet, drawn `scale` smaller where the
    /// window's place for it is smaller than the device; or as the view is (`fit`), the emulation cleared.
    pub(crate) fn emulate(
        &self,
        page: PageId,
        standing: &Arc<Mutex<Standing>>,
    ) -> Result<(), String> {
        let (viewport, scale, was_mobile, emulating, pointing) = {
            let standing = locked(standing);
            (
                standing.viewport,
                standing.scale,
                standing.mobile,
                standing.emulating.clone(),
                standing.pointing,
            )
        };
        let device = device_of(viewport);
        let key = device.map(|_| format!("{}:{scale:.4}", viewport.as_str()));
        if key == emulating && (device.is_some() || !was_mobile) {
            return Ok(());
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
            return Ok(());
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
            // The person points with a mouse, on a phone's viewport too.
            json!({ "enabled": device.mobile && !pointing, "configuration": "mobile" }),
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
        Ok(())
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

    fn works(&self, owner: &str, working: bool, of: Option<u64>) {
        let told = locked(&self.pages).get_mut(owner).is_some_and(|held| {
            if of.is_some_and(|of| of != held.works) {
                return false;
            }
            held.works += 1;
            let told = std::mem::replace(&mut held.working, working) != working;
            // A page that asks to stay is left as an agent acts on it; the person's own leaving is the page's to stop.
            if told {
                let page = held.page;
                self.web.send(ToHelper::Working { page, working });
            }
            told
        });
        if told {
            self.changed(owner);
        }
    }

    /// The page says an agent is at work on it, until its last action has been over a moment.
    pub(crate) fn busy(&self, owner: &str) {
        self.works(owner, true, None);
    }

    /// An action is over: the page stops saying so in a moment, unless another begins.
    pub(crate) fn fade(&self, owner: &str) {
        let works = locked(&self.pages).get_mut(owner).and_then(|held| {
            held.works += 1;
            held.working.then_some(held.works)
        });
        let Some(works) = works else { return };
        let (beside, owner) = (self.clone(), owner.to_owned());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(PACE.fade));
            beside.works(&owner, false, Some(works));
        });
    }

    /// The person's input made the agent stop: the page stops saying it at once.
    pub(crate) fn stood(&self, owner: &str) {
        self.works(owner, false, None);
    }

    pub(crate) fn held(&self, owner: &str) -> Option<(PageId, Arc<Mutex<Standing>>)> {
        locked(&self.pages)
            .get(owner)
            .map(|held| (held.page, held.standing.clone()))
    }

    pub(crate) fn say(&self, owner: &str, line: Option<Line>) {
        if let Some((_, standing)) = self.held(owner) {
            locked(&standing).line = line;
            self.changed(owner);
        }
    }

    /// How an owner's page stands, as its bar shows it; `None` where none is open.
    pub fn state(&self, owner: &str) -> Option<PageState> {
        let pages = locked(&self.pages);
        let Some(held) = pages.get(owner) else {
            let asleep = locked(&self.asleep);
            let kept = asleep.get(owner)?;
            return Some(PageState {
                address: if kept.url == BLANK {
                    String::new()
                } else {
                    kept.url.clone()
                },
                title: kept.title.clone(),
                loading: false,
                back: false,
                forward: false,
                viewport: kept.viewport,
                // Asleep, it says nothing: it opens again as it is gone to.
                line: kept.stopped.then_some(Line::Gone),
                working: false,
                pointing: false,
                preview_files: None,
            });
        };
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
            working: held.working,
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
            (Some(typed), Some((None, Some(service)))) => {
                self.goes_outside(&typed);
                self.say(owner, Some(Line::SignIn(service)));
            }
            (Some(typed), Some((None, None))) => {
                locked(&held.1).line = None;
                // Where it is already, it loads again: what didn't answer may have started since.
                if opened_already {
                    self.go(owner, held.0, &typed);
                }
                self.changed(owner);
            }
        }
        Ok(true)
    }

    /// [`Beside::person_open`] for an address asked for as the owner's page had been closed `closes` times
    /// ([`Beside::closes`]), its engine fetched since: not opened where it was closed meanwhile, as no one would see it
    /// and it would keep the helper running.
    pub fn person_open_after(
        &self,
        owner: &str,
        address: &str,
        closes: u64,
    ) -> Result<bool, String> {
        if self.closes(owner) != closes {
            return Ok(false);
        }
        self.person_open(owner, address)
    }

    /// Sends an owner's page back, forward, to load again or to stop loading (pages.ts's `going`).
    pub fn person_move(&self, owner: &str, to: PageMove) {
        let Some((page, standing)) = self.held(owner) else {
            // What drew it stopped: loaded again, it opens where it was.
            let stopped = locked(&self.asleep)
                .get(owner)
                .is_some_and(|asleep| asleep.stopped);
            if stopped && to == PageMove::Reload {
                self.shown(owner, true);
                self.tell(owner, self.page_of(owner));
            }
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

    /// How many times an owner's page was closed, one that was still to open among them.
    pub fn closes(&self, owner: &str) -> u64 {
        locked(&self.closes).get(owner).copied().unwrap_or_default()
    }

    /// Closes an owner's page at the person's word: it isn't kept asleep, and its watchers hear it gone.
    pub fn close(&self, owner: &str) {
        *locked(&self.closes).entry(owner.to_owned()).or_default() += 1;
        locked(&self.asleep).remove(owner);
        let held = locked(&self.pages).remove(owner);
        if let Some(held) = held {
            if clears_at(self.keeps(), Moment::Closed) {
                // Kept only until it closes: what it kept goes first, which only a page of its can do.
                let (beside, owner) = (self.clone(), owner.to_owned());
                let opened = locked(&self.opens).get(&owner).copied();
                std::thread::spawn(move || {
                    let _ = beside.forgets(held.page, &held.desk);
                    beside.web.close(held.page);
                    // And what an earlier launch's pages kept, unless it was opened again meanwhile.
                    let folder = beside.folder_of(&owner);
                    std::thread::sleep(LETS_GO);
                    // Held as it goes, so a page opened then opens on what is left of it: nothing.
                    let opens = locked(&beside.opens);
                    if let Some(folder) = folder.filter(|_| opens.get(&owner).copied() == opened) {
                        let _ = std::fs::remove_dir_all(folder);
                    }
                });
            } else {
                self.web.close(held.page);
            }
            self.tell(owner, None);
        } else if clears_at(self.keeps(), Moment::Closed)
            && let Some(folder) = self.folder_of(owner)
        {
            // Asleep, or stopped with the helper: what it kept goes all the same, unless it is opened again meanwhile.
            self.throws_away(owner, folder);
        }
        if let Some(tunnels) = self.tunnels.get() {
            tunnels.release(owner);
        }
    }

    /// Clears what an owner's pages kept (cookies, storage, cache) at the person's word, and loads its page again
    /// (pages.ts's `clear`). Blocking: it asks the page's DevTools.
    pub fn clear(&self, owner: &str) -> Result<(), String> {
        let open = locked(&self.pages)
            .get(owner)
            .map(|held| (held.page, held.desk.clone()));
        let Some((page, desk)) = open else {
            // None of its own open: its folder goes whole.
            let _opens = locked(&self.opens);
            return match self.folder_of(owner).map(std::fs::remove_dir_all) {
                Some(Err(why)) if why.kind() != std::io::ErrorKind::NotFound => {
                    Err(why.to_string())
                }
                _ => Ok(()),
            };
        };
        self.forgets(page, &desk)?;
        self.web.send(ToHelper::Move {
            page,
            to: "reload".into(),
        });
        Ok(())
    }

    /// Clears what every page beside a conversation kept, at the person's word (pages.ts's `clearAll`): each open page's
    /// through its DevTools, loaded again after, and the folder whole of every one with no page open. Blocking.
    pub fn clear_all(&self) -> Result<(), String> {
        let open: Vec<String> = locked(&self.pages).keys().cloned().collect();
        let mut failed = Ok(());
        for owner in open {
            // One closed meanwhile has its folder below.
            if let Err(why) = self.clear(&owner)
                && self.page_of(&owner).is_some()
            {
                failed = Err(why);
            }
        }
        // Held as they go, so a page opened then opens on what is left of it: nothing.
        let _opens = locked(&self.opens);
        for (folder, name) in self.web.profiles() {
            if owner_of_folder(&name).is_some_and(|owner| self.page_of(&owner.id).is_none())
                && let Err(why) = std::fs::remove_dir_all(folder)
                && why.kind() != std::io::ErrorKind::NotFound
            {
                failed = Err(why.to_string());
            }
        }
        failed
    }

    /// The folder of an owner's profile.
    fn folder_of(&self, owner: &str) -> Option<String> {
        let owner = owner_of_str(owner)?;
        self.web
            .profile_dir(partition_of(&owner).trim_start_matches("persist:"))
    }

    /// Clears what a page's profile keeps: its cookies and cache, and what the sites it has shown stored. Blocking.
    fn forgets(&self, page: PageId, desk: &Desk) -> Result<(), String> {
        let devtools = self.web.devtools(page).ok_or("the page closed")?;
        let within = Duration::from_secs(10);
        devtools.call("Network.clearBrowserCookies", json!({}), within)?;
        devtools.call("Network.clearBrowserCache", json!({}), within)?;
        self.web.send(ToHelper::ForgetSignIns { page });
        desk.sites.clear(&devtools)
    }

    /// Opens an owner's page, in its own profile, keeping what it says.
    pub(crate) fn open(
        &self,
        owner: &Owner,
        url: &str,
    ) -> Result<(PageId, Arc<Mutex<Standing>>), String> {
        self.open_from(owner, url, None)
    }

    /// Opens a page that slept where it was, its log going on from where it stood; its viewport is emulated by who wakes it.
    pub(crate) fn wake(
        &self,
        owner: &Owner,
        asleep: &Asleep,
    ) -> Result<(PageId, Arc<Mutex<Standing>>), String> {
        self.open_from(owner, &asleep.url, Some(asleep))
    }

    fn open_from(
        &self,
        owner: &Owner,
        url: &str,
        woke: Option<&Asleep>,
    ) -> Result<(PageId, Arc<Mutex<Standing>>), String> {
        *locked(&self.opens).entry(owner.id.clone()).or_default() += 1;
        let standing = Arc::new(Mutex::new(Standing {
            url: url.to_owned(),
            loading: url != BLANK,
            scale: 1.0,
            viewport: woke.map_or(Viewport::Fit, |woke| woke.viewport),
            ..Standing::default()
        }));
        let watchers: Arc<Mutex<Vec<Sender<PageEvent>>>> = Arc::default();
        let newest: Arc<Mutex<Option<PageEvent>>> = Arc::default();
        let logs = Arc::new(Mutex::new(logs_of(
            CAPACITY,
            woke.map_or(0, |woke| woke.mark),
        )));
        let desk = Arc::new(Desk::of(self.folder_of(&owner.id)));
        if woke.is_some() {
            desk.sleeps();
        }
        let asked_to_stay = desk.clone();
        desk.sites.shows(url);
        let (keep, kept) = (
            standing.clone(),
            (watchers.clone(), newest.clone(), logs.clone()),
        );
        let (pages, asleep) = (self.pages.clone(), self.asleep.clone());
        let outside = self.outside.clone();
        let owner_id = owner.id.clone();
        let relaxes = self.clone();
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
                    // What the person's browser opens, where no view of the page is there to open it.
                    let mut unseen = None;
                    match &event {
                        PageEvent::Frame { .. } => *locked(newest) = Some(event.clone()),
                        PageEvent::Said(FromHelper::Address {
                            url,
                            loading,
                            can_back,
                            can_forward,
                            ..
                        }) => {
                            asked_to_stay.sites.shows(url);
                            let mut standing = locked(&keep);
                            if !url.is_empty() {
                                standing.url = url.clone();
                            }
                            if standing.loading && !loading {
                                standing.loads += 1;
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
                        PageEvent::Said(FromHelper::Dialog {
                            kind,
                            message,
                            default,
                            ..
                        }) => {
                            let said = json!({ "type": kind, "message": message, "defaultPrompt": default });
                            locked(&keep).dialog = dialog_of(&said);
                        }
                        PageEvent::Said(FromHelper::AskedToStay { .. }) => {
                            asked_to_stay.left_unsaved.store(true, Ordering::SeqCst);
                        }
                        PageEvent::Said(FromHelper::DialogClosed { page }) => {
                            let mut standing = locked(&keep);
                            let answered = standing.dialog.take().is_some();
                            // An agent's answer gives the page its focus back itself.
                            if answered {
                                relaxes.relax(*page, standing.mobile && !standing.pointing);
                            }
                        }
                        PageEvent::Said(FromHelper::Failed { words, url, .. }) => {
                            locked(&keep).line = Some(Line::Failed { host: host_of(url) });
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
                        }
                        PageEvent::Said(FromHelper::Refused { url, why, .. }) => {
                            let refusal = [Refusal::File, Refusal::Scheme, Refusal::Address]
                                .into_iter()
                                .find(|refusal| refusal.as_str() == why);
                            if let (Some(refusal), false) = (refusal, url == BLANK) {
                                locked(&keep).line = Some(Line::Refused(refusal));
                            }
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
                        PageEvent::Said(FromHelper::Outside { url, from, .. }) => {
                            if let Some(service) = sign_in_of(url) {
                                locked(&keep).line = Some(Line::SignIn(service));
                            }
                            unseen = Some(from.as_ref().unwrap_or(url).clone());
                        }
                        PageEvent::Said(FromHelper::Asked { what, host, .. }) => {
                            locked(&keep).line = Some(Line::Asked {
                                asked: what.clone(),
                                host: host.clone(),
                            });
                        }
                        PageEvent::Said(FromHelper::Crashed { .. }) => {
                            let mut standing = locked(&keep);
                            standing.line = Some(Line::Gone);
                            standing.loading = false;
                            standing.dialog = None;
                        }
                        PageEvent::Said(FromHelper::Closed { .. }) | PageEvent::Gone => {
                            let mut pages = locked(&pages);
                            if matches!(event, PageEvent::Gone)
                                || pages
                                    .get(&owner_id)
                                    .is_some_and(|held| Some(held.page) == page_in(&event))
                            {
                                pages.remove(&owner_id);
                                // The whole helper went, not the page: it opens again where it was, as one asleep does.
                                if matches!(event, PageEvent::Gone) {
                                    let mark = locked(logs).mark();
                                    let kept = Asleep {
                                        stopped: true,
                                        ..Asleep::of(&locked(&keep), mark)
                                    };
                                    locked(&asleep).insert(owner_id.clone(), kept);
                                }
                            }
                        }
                        _ => {}
                    }
                    let watched = {
                        let mut watchers = locked(watchers);
                        watchers.retain(|watcher| watcher.send(event.clone()).is_ok());
                        !watchers.is_empty()
                    };
                    if let (false, Some(address), Some(outside)) = (watched, unseen, outside.get())
                    {
                        outside(&address);
                    }
                },
            )
            .map_err(|why| why.words())?;
        // The page's console, kept from its start for `logs`.
        if let Some(devtools) = self.web.devtools(page) {
            let logs = logs.clone();
            let (events, hearing) = (devtools.events(), devtools.clone());
            let (said, told, desk) = (standing.clone(), watchers.clone(), desk.clone());
            std::thread::spawn(move || {
                for event in events {
                    sites::hears(&desk.sites, &hearing, &event);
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
                            let from = source_words(&entry["url"], &entry["lineNumber"]);
                            locked(&logs).add(LogKind::Console, level, &format!("{text}{from}"));
                        }
                        Some("Page.frameNavigated") => {
                            let frame = &event["params"]["frame"];
                            // A new document: the refs of a snapshot of the last name nothing in it.
                            if frame["parentId"].is_null() && event["sessionId"].is_null() {
                                desk.documents.fetch_add(1, Ordering::SeqCst);
                            }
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
                            let at = &event["params"]["stackTrace"]["callFrames"][0];
                            let from = source_words(&at["url"], &at["lineNumber"]);
                            let said = format!("{}{from}", text.join(" "));
                            locked(&logs).add(LogKind::Console, &level, &said);
                        }
                        Some("Runtime.exceptionThrown") => {
                            let details = &event["params"]["exceptionDetails"];
                            let text = details["exception"]["description"]
                                .as_str()
                                .or(details["text"].as_str())
                                .unwrap_or("");
                            let from = source_words(&details["url"], &details["lineNumber"]);
                            locked(&logs).add(LogKind::Console, "error", &format!("{text}{from}"));
                        }
                        _ => {}
                    }
                }
            });
            let enable = devtools;
            std::thread::spawn(move || {
                let _ = enable.call("Runtime.enable", json!({}), Duration::from_secs(10));
                let _ = enable.call("Page.enable", json!({}), Duration::from_secs(10));
                let _ = enable.call("Log.enable", json!({}), Duration::from_secs(10));
                sites::watches(&enable, None);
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
                fitted: None,
                calls: 0,
                desk,
                working: false,
                works: 0,
            },
        );
        locked(&self.asleep).remove(&owner.id);
        self.tell(&owner.id, Some(page));
        Ok((page, standing))
    }
}

impl Beside {
    /// Gives a page the focus an agent's action emulated back, and a touch screen its mouse, once the dialog that held it
    /// is answered.
    fn relax(&self, page: PageId, touch: bool) {
        let Some(devtools) = self.web.devtools(page) else {
            return;
        };
        std::thread::spawn(move || {
            let within = Duration::from_secs(10);
            let focus = json!({ "enabled": false });
            let _ = devtools.call("Emulation.setFocusEmulationEnabled", focus, within);
            if touch {
                let touches = json!({ "enabled": true, "configuration": "mobile" });
                let _ = devtools.call("Emulation.setEmitTouchEventsForMouse", touches, within);
            }
        });
    }
}

/// Where a console message came from, as a line of a file: ` (app.js:12)`; nothing for a message with no place
/// (pages.ts's `sourceWords`). DevTools counts lines from 0.
fn source_words(source: &Value, line: &Value) -> String {
    let source = source.as_str().unwrap_or("");
    let file = (source.split(['?', '#']).next())
        .and_then(|path| path.rsplit('/').find(|part| !part.is_empty()))
        .unwrap_or("");
    if file.is_empty() || source.starts_with("about:") {
        return String::new();
    }
    match line.as_u64() {
        Some(line) => format!(" ({file}:{})", line + 1),
        None => format!(" ({file})"),
    }
}

/// Waits for a load past `before` to end, as long as one may take: whether one did.
pub(crate) fn arrived(standing: &Mutex<Standing>, before: u64) -> bool {
    let started = Instant::now();
    // A navigation starts a moment after it is asked for: a page still showing its last load isn't done yet.
    while started.elapsed() < LOAD {
        std::thread::sleep(Duration::from_millis(30));
        let standing = locked(standing);
        if standing.loads > before && !standing.loading {
            return true;
        }
    }
    false
}

fn page_in(event: &PageEvent) -> Option<PageId> {
    match event {
        PageEvent::Said(FromHelper::Closed { page }) => Some(*page),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_the_line_of_the_file_a_console_message_came_from() {
        let said = |url: &str, line: Value| source_words(&json!(url), &line);
        assert_eq!(
            said("http://localhost/js/app.js?v=2", json!(11)),
            " (app.js:12)"
        );
        assert_eq!(said("http://localhost/", Value::Null), " (localhost)");
        assert_eq!(said("about:blank", json!(3)), "");
        assert_eq!(said("", json!(3)), "");
    }

    /// A page closed while its engine was still coming doesn't open once it is here; another owner's does.
    #[test]
    fn leaves_a_page_closed_that_was_closed_before_it_opened() {
        let cache = std::env::temp_dir().join(format!("althar-closes-{}", std::process::id()));
        let beside = Beside::new(Web::new("x".into(), cache.clone(), "t"), String::new());
        let [one, two] = ["a", "b"].map(|id| format!("task_{}", id.repeat(32)));
        let asked = beside.closes(&one);
        beside.close(&one);
        let opens = |owner: &str| beside.person_open_after(owner, "http://localhost:9/", asked);
        assert_eq!(opens(&one), Ok(false));
        // No helper is there to open it, so trying says why.
        assert!(opens(&two).is_err());
        let _ = std::fs::remove_dir_all(cache);
    }

    /// A settled task's pages keep nothing; one opened again before its files go keeps them.
    #[test]
    fn throws_away_what_a_settled_task_kept_unless_its_page_is_opened_again() {
        let cache = std::env::temp_dir().join(format!("althar-settles-{}", std::process::id()));
        let beside = Beside::new(Web::new("x".into(), cache.clone(), "t"), String::new());
        beside.set_keep(Arc::new(|| CookieKeep::Task));
        let [one, two] = ["a", "b"].map(|id| format!("task_{}", id.repeat(32)));
        let folders = [&one, &two].map(|owner| cache.join(owner.replace('_', "-")));
        for folder in &folders {
            std::fs::create_dir_all(folder).unwrap();
        }
        beside.settle(&[one, two.clone()]);
        // No helper is there to open it, but it was asked for.
        assert!(beside.person_open(&two, "http://localhost:9/").is_err());
        std::thread::sleep(LETS_GO + Duration::from_millis(500));
        assert!(!folders[0].exists() && folders[1].exists());
        let _ = std::fs::remove_dir_all(cache);
    }

    /// Settings' Clear all: what every page kept goes, those of a launch before this one among them, and nothing else.
    #[test]
    fn clears_what_every_page_kept_and_nothing_elses() {
        let cache = std::env::temp_dir().join(format!("althar-clear-all-{}", std::process::id()));
        let of = |name: &str| cache.join(name);
        let (task, project) = (
            format!("task-{}", "a".repeat(32)),
            format!("project-{}", "b".repeat(32)),
        );
        for name in [task.as_str(), project.as_str(), "canvases"] {
            std::fs::create_dir_all(of(name)).unwrap();
            std::fs::write(of(name).join("Cookies"), "kept").unwrap();
        }
        let beside = Beside::new(Web::new("x".into(), cache.clone(), "t"), String::new());
        assert_eq!(beside.clear_all(), Ok(()));
        assert!(!of(&task).exists() && !of(&project).exists());
        assert!(of("canvases").join("Cookies").exists());
        let _ = std::fs::remove_dir_all(cache);
    }
}
