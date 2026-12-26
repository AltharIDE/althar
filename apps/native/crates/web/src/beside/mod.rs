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

mod bar;
mod hearing;
mod kept;
mod opening;
mod sight;
mod standing;

use std::{
    collections::{HashMap, HashSet},
    sync::atomic::{AtomicBool, Ordering},
    sync::mpsc::{self, Receiver},
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use crate::{
    agent::Answer,
    bridge::{PageCall, read_request},
    cookies::Owner,
    drive::PACE,
    drive::words::Place,
    protocol::{FromHelper, PageId, ToHelper},
    tunnels::{Tunnels, target_of},
    web::{PageEvent, Web},
};

pub use bar::PageMove;
pub use kept::Keep;
pub use sight::KEPT_HIDDEN;
use standing::Fitted;
pub(crate) use standing::{Asleep, Held, Standing};
pub use standing::{Line, PageState};

/// The size a page an agent opens is laid out at before a window shows it (`fit`: the window's, once it does).
pub const UNSHOWN: (u32, u32) = (1280, 800);
/// How long a page may take to load before the call that opened it answers anyway.
pub(crate) const LOAD: Duration = Duration::from_secs(15);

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

/// Opens an address in the person's own browser.
pub type Outside = Arc<dyn Fn(&str) + Send + Sync>;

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
    /// Held while a page is opened: two asked for at once, by a press and by who shows it say, are one.
    opening: Arc<Mutex<()>>,
    /// Althar is quitting: agents drive no page any more.
    quitting: Arc<AtomicBool>,
}

#[cfg(test)]
mod tests;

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
            opening: Arc::default(),
            tabbed: Arc::default(),
            opens: Arc::default(),
            closes: Arc::default(),
            quitting: Arc::default(),
        }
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
