//! What the runtime says needs the person, outside the window (apps/desktop/src/main/attention/attention.ts): a
//! notification of each kind they want told, unless they are looking at a window on that workspace, where it shows
//! already; how many things wait, on the launcher or the Dock while its count is on; never progress. And whether any
//! work runs, to keep this computer awake by (awake.rs) and to hold an update back; where the system won't hold it,
//! Settings says so. Each workspace a window is open on says the same: its notifications open the thread in that
//! workspace's window, start with its name as the person keeps it, and its count joins this computer's. And, for
//! Settings, whether the system shows Althar's notifications as each one says (notify.rs), a test notification, and
//! the system's settings for them.
//!
//! Linux speaks to the desktop over the session bus (bus.rs), and in a Flatpak shows its notifications through the
//! desktop's portal (portal.rs). A Mac shows them in its notification centre (banners.rs) and Windows as toasts
//! (toasts.rs); they hold the computer awake with `caffeinate` and `SetThreadExecutionState`.

pub mod awake;
#[cfg(target_os = "macos")]
mod banners;
#[cfg(target_os = "linux")]
pub mod bus;
pub mod notify;
pub mod nudge;
#[cfg(target_os = "linux")]
mod portal;
mod power;
#[cfg(windows)]
mod toasts;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use althar_contract::{HeardAttention, HeardAttentionNudge};
use althar_words::words;

use crate::diagnostics::logs::MainLog;
use crate::preferences::{AppPreferences, Preferences};
use awake::{KeepingAwake, Power, Wants};
use notify::{
    Became, NotificationsHeard, NotificationsState, SHOWN_MOST, Shown, Sound, dock_count,
    notification_settings, platform, sound_of, tells,
};

/// What this computer's runtime is, among the workspaces whose attention is heard.
pub const LOCAL: &str = "local";

/// A notification as the system is asked to show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
    pub sound: Sound,
}

/// What became of a notification, by the id Althar gave it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoticeEvent {
    Shown(u64),
    Failed(u64, String),
    Clicked(u64),
    Closed(u64),
}

/// The desktop's notifications and the launcher's count, as each system has them.
pub trait Desktop: Send + Sync {
    /// Whether this system shows notifications at all.
    fn supported(&self) -> bool;
    fn show(&self, id: u64, notice: Notice);
    fn close(&self, id: u64);
    fn count(&self, count: u64);
}

/// What attention needs of the app around it: its windows, and those who hear whether work runs.
pub trait AttentionHooks: Send + Sync {
    /// The workspace the window in front is on (`local`, or a workspace's identity); none where no window of Althar's
    /// is in front.
    fn focused_workspace(&self) -> Option<String>;
    /// Brings the workspace's window forward on a thread, as a notification clicked asks.
    fn open_thread(&self, workspace: &str, thread_id: &str);
    /// Brings Althar's window forward as it is, as clicking what the app said of itself asks.
    fn bring_forward(&self);
    /// A workspace's name, as the person keeps it here.
    fn workspace_name(&self, workspace_id: &str) -> Option<String>;
    /// Whether work runs, for updates: nothing restarts into one while it does.
    fn working(&self, now: bool);
    /// How many things wait, for the edge's mark.
    fn waiting(&self, count: u64);
    /// The count as the person has it, every workspace's in it and none while it is off: for the Dock's badge, which only
    /// the main thread draws.
    fn badge(&self, count: u64);
    /// Whether the system shows Althar's notifications changed: Althar's windows are told, for Settings.
    fn notifications(&self, state: &NotificationsState);
    /// Whether the system refused to keep this computer awake changed: Althar's windows are told.
    fn awake_refused(&self, refused: bool);
}

struct State {
    next: u64,
    /// Notifications the person may still click, one per thread.
    shown: Shown<u64>,
    /// Where each notification shown opens: its workspace and thread.
    opens: HashMap<u64, (String, String)>,
    /// The test Settings last sent.
    test: Option<u64>,
    /// What the app last said of itself (`say_quietly`): a click on it brings the window forward.
    quiet: Option<u64>,
    heard: NotificationsHeard,
    /// How many things wait, as this computer's runtime and each workspace last said.
    waiting: u64,
    workspaces_waiting: HashMap<String, u64>,
}

struct Shared {
    preferences: Arc<Preferences>,
    hooks: Arc<dyn AttentionHooks>,
    log: MainLog,
    desktop: Box<dyn Desktop>,
    awake: KeepingAwake,
    state: Mutex<State>,
}

/// Attention, outside the window: cloned, the same.
#[derive(Clone)]
pub struct Attention {
    shared: Arc<Shared>,
}

impl Attention {
    /// Starts it on this system: its desktop, and this computer held awake as it can be (`flatpak`: through the portal).
    pub fn start(
        preferences: Arc<Preferences>,
        hooks: Arc<dyn AttentionHooks>,
        flatpak: bool,
        log: MainLog,
    ) -> Attention {
        #[cfg(feature = "test-hooks")]
        return Attention::with(
            preferences,
            hooks,
            log,
            |heard| {
                crate::caught::CaughtDesktop::over(heard, move |heard| {
                    system_desktop(flatpak, heard)
                })
            },
            Arc::new(crate::caught::CaughtPower(system_power(flatpak))),
        );
        #[cfg(not(feature = "test-hooks"))]
        Attention::with(
            preferences,
            hooks,
            log,
            move |heard| system_desktop(flatpak, heard),
            system_power(flatpak),
        )
    }

    /// Starts it on the desktop and power given: a test's.
    pub fn with(
        preferences: Arc<Preferences>,
        hooks: Arc<dyn AttentionHooks>,
        log: MainLog,
        desktop: impl FnOnce(Arc<dyn Fn(NoticeEvent) + Send + Sync>) -> Box<dyn Desktop>,
        power: Arc<dyn Power>,
    ) -> Attention {
        let shared = Arc::new_cyclic(|this: &Weak<Shared>| {
            let heard: Arc<dyn Fn(NoticeEvent) + Send + Sync> = {
                let this = this.clone();
                Arc::new(move |event| {
                    if let Some(shared) = this.upgrade() {
                        Attention { shared }.notice(event);
                    }
                })
            };
            let (told, says) = (hooks.clone(), log.clone());
            let awake = KeepingAwake::new(power, move |refused, why| {
                if refused {
                    log.warn(
                        "This computer can’t be kept awake",
                        &[("why", why.unwrap_or_default().into())],
                    );
                } else {
                    log.info("This computer is kept awake again", &[]);
                }
                told.awake_refused(refused);
            });
            Shared {
                preferences,
                hooks,
                log: says,
                desktop: desktop(heard),
                awake,
                state: Mutex::new(State {
                    next: 0,
                    shown: Shown::new(SHOWN_MOST),
                    opens: HashMap::new(),
                    test: None,
                    quiet: None,
                    heard: NotificationsHeard::new(platform()),
                    waiting: 0,
                    workspaces_waiting: HashMap::new(),
                }),
            }
        });
        let attention = Attention { shared };
        attention.wants(&attention.shared.preferences.now());
        attention
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.shared
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// What this computer's runtime says, as it says it.
    pub fn heard(&self, event: &HeardAttention) {
        match event {
            HeardAttention::Working(working) => {
                // Nothing restarts into an update while work runs.
                self.shared.hooks.working(working.working);
                self.shared.awake.working(working.working);
            }
            HeardAttention::Waiting(waiting) => {
                let count = waiting.count.max(0) as u64;
                self.state().waiting = count;
                self.shared.hooks.waiting(count);
                self.recount(&self.shared.preferences.now());
            }
            HeardAttention::Nudge(nudge) => self.notify(nudge, LOCAL),
            _ => {}
        }
    }

    /// What a workspace a window is open on says, as it says it: its work runs there, so it keeps nothing here awake.
    pub fn workspace_heard(&self, workspace_id: &str, event: &HeardAttention) {
        match event {
            HeardAttention::Waiting(waiting) => {
                self.state()
                    .workspaces_waiting
                    .insert(workspace_id.to_owned(), waiting.count.max(0) as u64);
                self.recount(&self.shared.preferences.now());
            }
            HeardAttention::Nudge(nudge) => self.notify(nudge, workspace_id),
            _ => {}
        }
    }

    /// A workspace no longer heard: what it said waits isn't known, so the count has it no more.
    pub fn workspace_gone(&self, workspace_id: &str) {
        if self
            .state()
            .workspaces_waiting
            .remove(workspace_id)
            .is_some()
        {
            self.recount(&self.shared.preferences.now());
        }
    }

    /// The runtime went: nothing runs without it, and a new one says again.
    pub fn stopped(&self) {
        self.shared.awake.working(false);
        self.shared.hooks.working(false);
    }

    /// How many things wait, as the runtime and each workspace heard last said.
    pub fn waiting(&self) -> u64 {
        let state = self.state();
        state.waiting + state.workspaces_waiting.values().sum::<u64>()
    }

    /// Whether this computer runs on its battery now.
    pub fn on_battery(&self) -> bool {
        self.shared.awake.on_battery()
    }

    /// The person's choices on keeping this computer awake, as kept.
    pub fn wants(&self, now: &AppPreferences) {
        self.shared.awake.wants(Wants {
            keep_awake: now.keep_awake,
            awake_on_battery: now.awake_on_battery,
        });
    }

    /// The count, as the person has it.
    pub fn recount(&self, now: &AppPreferences) {
        let count = dock_count(self.waiting(), now);
        self.shared.desktop.count(count);
        self.shared.hooks.badge(count);
    }

    /// The power source changed, or the minute's look at it came round.
    pub fn power_changed(&self) {
        self.shared.awake.power_changed();
    }

    /// Follows the power source: a Mac and Windows say when it changes; Linux may not, so it is looked at each minute.
    /// Stops once attention is gone.
    pub fn follow_power(&self) {
        let told = Arc::downgrade(&self.shared);
        power::follow(move || {
            if let Some(shared) = told.upgrade() {
                shared.awake.power_changed();
            }
        });
        let this = Arc::downgrade(&self.shared);
        let _ = std::thread::Builder::new()
            .name("althar-power".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_secs(60));
                    let Some(shared) = this.upgrade() else { return };
                    shared.awake.power_changed();
                }
            });
    }

    /// Whether the system refused the last hold of this computer awake.
    pub fn awake_refused(&self) -> bool {
        self.shared.awake.refused()
    }

    /// Whether the system shows Althar's notifications, as far as it has said.
    pub fn notifications_state(&self) -> NotificationsState {
        NotificationsState {
            platform: platform(),
            notifications: self.state().heard.now(),
            settings: notification_settings(platform()).is_some(),
        }
    }

    /// A notification of what a runtime says needs the person, of a kind they want told, unless they are looking at a
    /// window on that runtime's workspace. One of a workspace's starts with the workspace's name as the person keeps it,
    /// which the workspace doesn't say: a workspace can't pass one of its own off as this computer's.
    fn notify(&self, nudge: &HeardAttentionNudge, workspace: &str) {
        let preferences = self.shared.preferences.now();
        if !tells(nudge.kind.as_str(), &preferences)
            || self.shared.hooks.focused_workspace().as_deref() == Some(workspace)
            || !self.shared.desktop.supported()
        {
            return;
        }
        let title = if workspace == LOCAL {
            nudge.title.clone()
        } else {
            let name = self.shared.hooks.workspace_name(workspace);
            words()
                .main
                .attention
                .notifications
                .from_home(name.as_deref(), &nudge.title)
        };
        let notice = Notice {
            title,
            body: nudge::nudge_body_of(&nudge.body, nudge.copy.as_ref()),
            sound: sound_of(&preferences),
        };
        let (id, closing) = {
            let mut state = self.state();
            state.next += 1;
            let id = state.next;
            state
                .opens
                .insert(id, (workspace.to_owned(), nudge.thread_id.clone()));
            let closing = state.shown.add(&nudge.thread_id, id);
            (id, closing)
        };
        self.shared.desktop.show(id, notice);
        // The ones it replaces, and the oldest past the most kept.
        for old in closing {
            self.state().opens.remove(&old);
            self.shared.desktop.close(old);
        }
    }

    /// A notification now, with the sound Althar's have, whatever the switches say and though the window is in front:
    /// what becomes of it says whether they're on. The test before it goes, as this one takes its place.
    pub fn notifications_test(&self) {
        if !self.shared.desktop.supported() {
            return;
        }
        let said = &words().main.attention.notifications.test;
        let notice = Notice {
            title: said.title.to_owned(),
            body: said.body.to_owned(),
            sound: sound_of(&self.shared.preferences.now()),
        };
        let (id, before) = {
            let mut state = self.state();
            state.next += 1;
            let id = state.next;
            (id, state.test.replace(id))
        };
        if let Some(before) = before {
            self.shared.desktop.close(before);
        }
        self.shared.desktop.show(id, notice);
    }

    /// Says something quietly, with no sound, where the system shows notifications: what the app says of itself, such
    /// as Althar being in the tray once its last window closed. A click on it brings the window forward.
    pub fn say_quietly(&self, title: &str, body: &str) {
        if !self.shared.desktop.supported() {
            return;
        }
        let id = {
            let mut state = self.state();
            state.next += 1;
            let id = state.next;
            state.quiet = Some(id);
            id
        };
        self.shared.desktop.show(
            id,
            Notice {
                title: title.to_owned(),
                body: body.to_owned(),
                sound: Sound::Silent,
            },
        );
    }

    /// Opens the system's notification settings, where it has them; what was heard may not hold once the person has
    /// been there. False where there are none to open.
    pub fn notifications_settings(&self) -> bool {
        let Some(url) = notification_settings(platform()) else {
            return false;
        };
        if crate::system::open::open_external(url).is_err() {
            return false;
        }
        let changed = self.state().heard.forget();
        if changed.is_some() {
            self.shared.hooks.notifications(&self.notifications_state());
        }
        true
    }

    /// What became of a notification.
    fn notice(&self, event: NoticeEvent) {
        let became = match &event {
            NoticeEvent::Shown(_) => Some(Became::Shown),
            NoticeEvent::Failed(..) => Some(Became::Failed),
            _ => None,
        };
        if let Some(became) = became {
            let changed = self.state().heard.heard(became);
            if changed.is_some() {
                if let NoticeEvent::Failed(_, why) = &event {
                    let why = [("why", why.clone().into())];
                    (self.shared.log).warn("The system turned a notification away", &why);
                }
                self.shared.hooks.notifications(&self.notifications_state());
            }
        }
        match event {
            NoticeEvent::Clicked(id) => {
                if self.state().quiet.take_if(|said| *said == id).is_some() {
                    return self.shared.hooks.bring_forward();
                }
                let opens = {
                    let mut state = self.state();
                    let opens = state.opens.remove(&id);
                    if let Some((_, thread)) = &opens {
                        state.shown.let_go(thread, &id);
                    }
                    opens
                };
                if let Some((workspace, thread)) = opens {
                    self.shared.hooks.open_thread(&workspace, &thread);
                }
            }
            NoticeEvent::Closed(id) | NoticeEvent::Failed(id, _) => {
                let mut state = self.state();
                if let Some((_, thread)) = state.opens.remove(&id) {
                    state.shown.let_go(&thread, &id);
                }
            }
            NoticeEvent::Shown(_) => {}
        }
    }
}

/// This system's desktop: the session bus on Linux, the notification centre on a Mac, toasts on Windows.
fn system_desktop(
    flatpak: bool,
    heard: Arc<dyn Fn(NoticeEvent) + Send + Sync>,
) -> Box<dyn Desktop> {
    #[cfg(target_os = "linux")]
    {
        Box::new(bus::BusDesktop::start(flatpak, heard))
    }
    #[cfg(target_os = "macos")]
    {
        let _ = flatpak;
        Box::new(banners::Banners::start(heard))
    }
    #[cfg(windows)]
    {
        let _ = flatpak;
        Box::new(toasts::Toasts::start(heard))
    }
}

/// What the desktop says a hold of this computer awake is for.
fn awake_reason() -> String {
    words().main.attention.awake.reason.to_owned()
}

/// This system's power: the session's inhibitors on Linux, `caffeinate` on a Mac, `SetThreadExecutionState` on Windows.
fn system_power(flatpak: bool) -> Arc<dyn Power> {
    #[cfg(target_os = "linux")]
    {
        Arc::new(bus::BusPower {
            flatpak,
            reason: awake_reason,
            supplies: "/sys/class/power_supply",
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (flatpak, awake_reason);
        Arc::new(other_power::SystemPower)
    }
}

/// Keeping a Mac or a Windows computer awake, as Electron's `prevent-app-suspension` blocker does. Neither is built or
/// run on this machine yet.
#[cfg(not(target_os = "linux"))]
mod other_power {
    use super::awake::{LetGo, Power, Said};

    pub struct SystemPower;

    #[cfg(target_os = "macos")]
    impl Power for SystemPower {
        /// `caffeinate -i` holds the system from idle sleep, as the app-suspension assertion does, for as long as it
        /// runs, and stops by itself once this process ends (`-w`).
        fn hold(&self, said: Said) -> LetGo {
            let started = std::process::Command::new("/usr/bin/caffeinate")
                .args(["-i", "-w", &std::process::id().to_string()])
                .spawn();
            match started {
                Ok(mut child) => Box::new(move || {
                    let _ = child.kill();
                    let _ = child.wait();
                }),
                Err(error) => {
                    std::thread::spawn(move || said(false, Some(error.to_string())));
                    Box::new(|| {})
                }
            }
        }
        fn on_battery(&self) -> bool {
            // `pmset -g batt` says "Now drawing from 'Battery Power'" on battery.
            std::process::Command::new("/usr/bin/pmset")
                .args(["-g", "batt"])
                .output()
                .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).contains("'Battery Power'"))
        }
    }

    #[cfg(windows)]
    impl Power for SystemPower {
        /// A thread of its own asks Windows to stay awake for as long as it holds: the request is the thread's.
        fn hold(&self, _said: Said) -> LetGo {
            use windows_sys::Win32::System::Power::{
                ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
            };
            let (let_go, letting_go) = std::sync::mpsc::channel::<()>();
            let _ = std::thread::Builder::new()
                .name("althar-awake".into())
                .spawn(move || {
                    // SAFETY: plain flags; the thread's request lasts until it is cleared below.
                    unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
                    let _ = letting_go.recv();
                    // SAFETY: as above.
                    unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
                });
            Box::new(move || {
                let _ = let_go.send(());
            })
        }
        fn on_battery(&self) -> bool {
            use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
            // SAFETY: a zeroed status is valid for the call to fill.
            let mut status: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
            // SAFETY: as above.
            unsafe { GetSystemPowerStatus(&mut status) != 0 && status.ACLineStatus == 0 }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use althar_contract::{HeardAttentionNudgeCopy, HeardAttentionWaiting, HeardAttentionWorking};
    use serde_json::json;

    use super::awake::{LetGo, Said};
    use super::notify::Allowed;
    use super::*;

    #[derive(Default)]
    struct Hooks {
        focused: Mutex<Option<String>>,
        opened: Mutex<Vec<(String, String)>>,
        forward: Mutex<usize>,
        working: Mutex<Vec<bool>>,
        told: Mutex<Vec<NotificationsState>>,
        refused: Mutex<Vec<bool>>,
        badges: Mutex<Vec<u64>>,
    }

    impl AttentionHooks for Hooks {
        fn focused_workspace(&self) -> Option<String> {
            self.focused.lock().unwrap().clone()
        }
        fn open_thread(&self, workspace: &str, thread_id: &str) {
            self.opened
                .lock()
                .unwrap()
                .push((workspace.to_owned(), thread_id.to_owned()));
        }
        fn bring_forward(&self) {
            *self.forward.lock().unwrap() += 1;
        }
        fn workspace_name(&self, workspace_id: &str) -> Option<String> {
            (workspace_id == "home_1").then(|| "studio".to_owned())
        }
        fn working(&self, now: bool) {
            self.working.lock().unwrap().push(now);
        }
        fn waiting(&self, _count: u64) {}
        fn badge(&self, count: u64) {
            self.badges.lock().unwrap().push(count);
        }
        fn notifications(&self, state: &NotificationsState) {
            self.told.lock().unwrap().push(state.clone());
        }
        fn awake_refused(&self, refused: bool) {
            self.refused.lock().unwrap().push(refused);
        }
    }

    type Hear = Arc<dyn Fn(NoticeEvent) + Send + Sync>;

    /// The desktop as a test has it: what it was asked to show, close and count, and what it says became of each.
    #[derive(Default)]
    struct FakeDesktop {
        shown: Mutex<Vec<(u64, Notice)>>,
        closed: Mutex<Vec<u64>>,
        counts: Mutex<Vec<u64>>,
        heard: Mutex<Option<Hear>>,
    }

    impl Desktop for Arc<FakeDesktop> {
        fn supported(&self) -> bool {
            true
        }
        fn show(&self, id: u64, notice: Notice) {
            self.shown.lock().unwrap().push((id, notice));
        }
        fn close(&self, id: u64) {
            self.closed.lock().unwrap().push(id);
        }
        fn count(&self, count: u64) {
            self.counts.lock().unwrap().push(count);
        }
    }

    impl FakeDesktop {
        fn say(&self, event: NoticeEvent) {
            let heard = self.heard.lock().unwrap().clone().unwrap();
            heard(event);
        }
        fn titles(&self) -> Vec<String> {
            self.shown
                .lock()
                .unwrap()
                .iter()
                .map(|(_, notice)| notice.title.clone())
                .collect()
        }
        fn last(&self) -> u64 {
            self.shown.lock().unwrap().last().unwrap().0
        }
    }

    /// A system that refuses every hold, as one without a bus does.
    struct NoPower(AtomicBool);
    impl Power for NoPower {
        fn hold(&self, said: Said) -> LetGo {
            self.0.store(true, Ordering::SeqCst);
            std::thread::spawn(move || {
                said(false, Some("No session bus to connect to".to_owned()))
            });
            Box::new(|| {})
        }
        fn on_battery(&self) -> bool {
            false
        }
    }

    fn attention(
        preferences: AppPreferences,
    ) -> (Attention, Arc<FakeDesktop>, Arc<Hooks>, tempfile::TempDir) {
        let profile = tempfile::tempdir().unwrap();
        crate::preferences::file::write_value(
            profile.path(),
            "keepAwake",
            &json!(preferences.keep_awake),
        )
        .unwrap();
        crate::preferences::file::write_value(profile.path(), "sound", &json!(preferences.sound))
            .unwrap();
        let folder = profile.path().to_owned();
        let held = Preferences::read(move || folder.clone());
        let desktop = Arc::new(FakeDesktop::default());
        let hooks = Arc::new(Hooks::default());
        let fake = desktop.clone();
        let attention = Attention::with(
            held,
            hooks.clone(),
            MainLog::open(&profile.path().join("logs")),
            move |heard| {
                *fake.heard.lock().unwrap() = Some(heard);
                Box::new(fake)
            },
            Arc::new(NoPower(AtomicBool::new(false))),
        );
        (attention, desktop, hooks, profile)
    }

    fn nudge(title: &str, body: &str, copy: Option<HeardAttentionNudgeCopy>) -> HeardAttention {
        serde_json::from_value::<HeardAttention>(json!({
            "_tag": "Nudge", "kind": "call", "key": "call_1", "title": title, "body": body, "threadId": "thr_1",
            "copy": copy.map(|copy| json!({ "key": copy.key, "with": copy.with })),
        }))
        .unwrap()
    }

    #[test]
    fn names_the_workspace_a_workspace_s_notification_is_from_as_the_person_keeps_it_and_only_a_workspace_s()
     {
        let (attention, desktop, _, _profile) = attention(AppPreferences::default());
        attention.heard(&nudge("Althar needs you", "Answer it.", None));
        attention.workspace_heard("home_1", &nudge("Althar needs you", "Answer it.", None));
        attention.workspace_heard("home_2", &nudge("Althar needs you", "Answer it.", None));
        let said = &words().main.attention.notifications;
        assert_eq!(
            desktop.titles(),
            vec![
                "Althar needs you".to_owned(),
                said.from_home(Some("studio"), "Althar needs you"),
                said.from_home(None, "Althar needs you"),
            ]
        );
    }

    #[test]
    fn says_what_the_app_says_of_itself_quietly_and_comes_forward_when_it_is_clicked() {
        let (attention, desktop, hooks, _profile) = attention(AppPreferences::default());
        attention.say_quietly("Althar is still working", "It’s in the system tray.");
        assert_eq!(desktop.titles(), ["Althar is still working"]);
        assert_eq!(desktop.shown.lock().unwrap()[0].1.sound, Sound::Silent);
        desktop.say(NoticeEvent::Clicked(desktop.last()));
        assert!(hooks.opened.lock().unwrap().is_empty());
        assert_eq!(*hooks.forward.lock().unwrap(), 1);
    }

    #[test]
    fn tells_nothing_on_the_workspace_whose_window_is_in_front_and_opens_the_thread_clicked() {
        let (attention, desktop, hooks, _profile) = attention(AppPreferences::default());
        *hooks.focused.lock().unwrap() = Some(LOCAL.to_owned());
        attention.heard(&nudge("Althar needs you", "Answer it.", None));
        assert!(desktop.titles().is_empty());
        attention.workspace_heard("home_1", &nudge("Althar needs you", "Answer it.", None));
        desktop.say(NoticeEvent::Clicked(desktop.last()));
        assert_eq!(
            *hooks.opened.lock().unwrap(),
            vec![("home_1".to_owned(), "thr_1".to_owned())]
        );
        // A newer nudge on the thread replaces the one before, which closes.
        attention.workspace_heard("home_1", &nudge("Again", "Answer it.", None));
        attention.workspace_heard("home_1", &nudge("Again", "Answer it.", None));
        assert_eq!(desktop.closed.lock().unwrap().len(), 1);
    }

    #[test]
    fn counts_each_workspace_s_waiting_with_this_computer_s_until_the_workspace_isn_t_heard() {
        let (attention, desktop, hooks, _profile) = attention(AppPreferences::default());
        let waiting = |count| {
            HeardAttention::Waiting(HeardAttentionWaiting {
                count,
                ..serde_json::from_value(json!({"_tag": "Waiting", "count": 0})).unwrap()
            })
        };
        attention.heard(&waiting(2));
        attention.workspace_heard("home_1", &waiting(3));
        assert_eq!(attention.waiting(), 5);
        attention.workspace_gone("home_1");
        assert_eq!(desktop.counts.lock().unwrap().last(), Some(&2));
        // The Dock's badge is the same count, and goes as it is turned off.
        attention.recount(&AppPreferences {
            badge: false,
            ..AppPreferences::default()
        });
        assert_eq!(*hooks.badges.lock().unwrap(), [2, 5, 2, 0]);
    }

    #[test]
    fn says_what_became_of_each_notification_for_settings_and_sends_a_test_with_the_person_s_sound()
    {
        let preferences = AppPreferences {
            sound: Some("Glass".into()),
            ..AppPreferences::default()
        };
        let (attention, desktop, hooks, _profile) = attention(preferences);
        *hooks.focused.lock().unwrap() = Some(LOCAL.to_owned());
        assert_eq!(
            attention.notifications_state().notifications,
            Allowed::Unknown
        );
        attention.notifications_test();
        let said = &words().main.attention.notifications.test;
        assert_eq!(
            desktop.shown.lock().unwrap()[0].1,
            Notice {
                title: said.title.into(),
                body: said.body.into(),
                sound: Sound::Named("Glass".into())
            }
        );
        desktop.say(NoticeEvent::Failed(desktop.last(), "No server".into()));
        assert_eq!(
            attention.notifications_state().notifications,
            Allowed::Refused
        );
        assert_eq!(hooks.told.lock().unwrap().len(), 1);
        // A second test takes the first one's place.
        attention.notifications_test();
        assert_eq!(*desktop.closed.lock().unwrap(), vec![1]);
    }

    #[test]
    fn where_the_system_won_t_hold_this_computer_awake_tells_the_windows_and_answers_so() {
        let (attention, _, hooks, _profile) = attention(AppPreferences::default());
        attention.heard(&HeardAttention::Working(HeardAttentionWorking {
            working: true,
            ..serde_json::from_value(json!({"_tag": "Working", "working": false})).unwrap()
        }));
        assert_eq!(*hooks.working.lock().unwrap(), vec![true]);
        // It says so of itself just before it tells the windows, on a thread of its own: heard once both are done.
        for _ in 0..100 {
            if !hooks.refused.lock().unwrap().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(attention.awake_refused());
        assert_eq!(*hooks.refused.lock().unwrap(), vec![true]);
        attention.stopped();
        assert_eq!(*hooks.working.lock().unwrap(), vec![true, false]);
    }
}
