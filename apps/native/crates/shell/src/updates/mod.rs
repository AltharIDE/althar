//! Updates (ADR-024; apps/desktop/src/main/updates/). A packaged Althar asks GitHub Releases for a newer version a
//! little after its first screen and every four hours, and brings one it finds down in the background. Then a quiet line
//! in the window says it is ready. Althar never restarts on its own: it restarts into it when the person asks, and only
//! while no work runs, or it installs as they quit.
//!
//! This holds where the update stands and what the window is told; the updater itself, which reads the feed,
//! downloads and installs, is behind [`UpdaterPort`] (updater.rs, install.rs).

pub mod difference;
pub mod feed;
pub mod install;
pub mod updater;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;

/// How long a restart waits for word of work that began just before it was asked for: the runtime's gathering of
/// changes (250 ms) and a little more.
pub const SETTLE: Duration = Duration::from_millis(1_000);
/// The first check, after the first screen, and each after it.
pub const FIRST_CHECK: Duration = Duration::from_secs(10);
pub const EVERY: Duration = Duration::from_secs(4 * 60 * 60);

/// Where the update stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Update {
    /// Nothing newer was found, or no one has looked yet.
    None,
    Checking,
    /// Found, and coming down.
    Downloading {
        version: String,
    },
    /// In place: a restart, or quitting, installs it.
    Ready {
        version: String,
    },
    Failed {
        why: String,
    },
}

/// What a window shows of it: only an update that is ready, never the checking and downloading before.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct UpdateGlance {
    /// The version ready to install; none while there is none.
    pub ready: Option<String>,
    /// Work runs, so Althar won't restart into it now; it installs as Althar quits.
    pub working: bool,
    /// A restart the person asked for is under way.
    pub restarting: bool,
    /// Why the restart they asked for didn't happen.
    pub failed: Option<String>,
}

/// The updater, as this needs it.
pub trait UpdaterPort: Send + Sync {
    /// Asks the feed for a newer version; one found comes down, its course told to `updates` as electron-updater's
    /// events tell it. An error is why the check failed.
    fn check(&self, updates: &Updating) -> Result<(), String>;
    /// Has the update in place open as the new version once it is installed, which happens as the app quits: the caller
    /// quits it. An error is why it can't be installed.
    fn install(&self) -> Result<(), String>;
    /// The person carried on after all: quitting later installs the update, and opens nothing.
    fn stays(&self);
    /// Waits out the runtime's gathering of changes, so work that began just before the person pressed Restart has
    /// said so.
    fn settle(&self);
}

/// An updater whose every look says when it began, how long it took, in milliseconds, and why it failed.
struct Timed<T> {
    port: Arc<dyn UpdaterPort>,
    timing: T,
}

impl<T: Fn(&str, Option<f64>, Option<&str>) + Send + Sync> UpdaterPort for Timed<T> {
    fn check(&self, updates: &Updating) -> Result<(), String> {
        (self.timing)("updater-start", None, None);
        let began = Instant::now();
        let checked = self.port.check(updates);
        let took = began.elapsed().as_millis() as f64;
        let failed = checked.as_ref().err().map(String::as_str);
        (self.timing)("updater-done", Some(took), failed);
        checked
    }

    fn install(&self) -> Result<(), String> {
        self.port.install()
    }

    fn stays(&self) {
        self.port.stays();
    }

    fn settle(&self) {
        self.port.settle();
    }
}

struct State {
    update: Update,
    /// Unknown until the runtime first says: then nothing restarts, as if work ran.
    working: Option<bool>,
    restarting: bool,
    restart_failed: Option<String>,
    told: UpdateGlance,
    /// Those a check answers as soon as a version it found is coming down.
    coming: Vec<mpsc::Sender<()>>,
}

impl State {
    fn glance(&self) -> UpdateGlance {
        UpdateGlance {
            ready: match &self.update {
                Update::Ready { version } => Some(version.clone()),
                _ => None,
            },
            working: self.working != Some(false),
            restarting: self.restarting,
            failed: self.restart_failed.clone(),
        }
    }
}

/// The update's course, as the updater tells it, and the person's restart; cloned, the same.
#[derive(Clone)]
pub struct Updating {
    state: Arc<Mutex<State>>,
    port: Arc<dyn UpdaterPort>,
    changed: Arc<dyn Fn(&UpdateGlance) + Send + Sync>,
    /// Held by a look under way: two at once would bring the same update down over each other.
    looking: Arc<Mutex<()>>,
}

impl Updating {
    pub fn new(
        port: Arc<dyn UpdaterPort>,
        changed: impl Fn(&UpdateGlance) + Send + Sync + 'static,
    ) -> Updating {
        let state = State {
            update: Update::None,
            working: None,
            restarting: false,
            restart_failed: None,
            told: UpdateGlance::default(),
            coming: Vec::new(),
        };
        let told = state.glance();
        Updating {
            state: Arc::new(Mutex::new(State { told, ..state })),
            port,
            changed: Arc::new(changed),
            looking: Arc::default(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Changes the state, and tells the window where what it shows changed: never while the state is held.
    fn change(&self, change: impl FnOnce(&mut State)) {
        let now = {
            let mut state = self.state();
            change(&mut state);
            let now = state.glance();
            if now == state.told {
                return;
            }
            state.told = now.clone();
            now
        };
        (self.changed)(&now);
    }

    /// The updater started asking the feed.
    pub fn checking(&self) {
        self.change(|state| {
            if matches!(state.update, Update::None | Update::Failed { .. }) {
                state.update = Update::Checking;
            }
        });
    }

    /// The feed has a newer version, which is coming down.
    pub fn available(&self, version: &str) {
        self.change(|state| {
            if !matches!(state.update, Update::Ready { .. }) {
                state.update = Update::Downloading {
                    version: version.to_owned(),
                };
            }
            for waiting in state.coming.drain(..) {
                let _ = waiting.send(());
            }
        });
    }

    /// The feed has nothing newer.
    pub fn none(&self) {
        self.change(|state| {
            if state.update == Update::Checking {
                state.update = Update::None;
            }
        });
    }

    /// The update is in place: a restart, or quitting, installs it.
    pub fn staged(&self) {
        self.change(|state| {
            if let Update::Downloading { version } = &state.update {
                state.update = Update::Ready {
                    version: version.clone(),
                };
            }
        });
    }

    pub fn failed(&self, why: &str) {
        self.change(|state| {
            if state.restarting {
                state.restarting = false;
                state.restart_failed = Some(why.to_owned());
            }
            // An update in place stays ready: a later check failing doesn't take it away.
            if !matches!(state.update, Update::Ready { .. }) {
                state.update = Update::Failed {
                    why: why.to_owned(),
                };
            }
        });
    }

    /// The runtime says whether any work runs.
    pub fn working(&self, now: bool) {
        self.change(|state| state.working = Some(now));
    }

    /// Looks for a newer version, unless one is already coming or in place, and says what it found. A failure is the
    /// result, not an error. Blocking: on a thread of its own.
    pub fn check(&self) -> Update {
        // One asked for while another looks waits for it, and has what it found.
        let _looking = (self.looking.lock()).unwrap_or_else(|poisoned| poisoned.into_inner());
        let update = self.update();
        if matches!(update, Update::Downloading { .. } | Update::Ready { .. }) {
            return update;
        }
        if let Err(why) = self.port.check(self)
            && !matches!(self.update(), Update::Failed { .. })
        {
            self.failed(&why);
        }
        self.update()
    }

    /// [`Self::check`] as the person asks for it: answered as soon as a newer version is coming down, which goes on
    /// coming. Blocking until then.
    pub fn check_until_coming(&self) -> Update {
        let (said, hears) = mpsc::channel();
        self.state().coming.push(said.clone());
        let this = self.clone();
        let looking = thread::Builder::new()
            .name("althar-update-check".into())
            .spawn(move || {
                this.check();
                let _ = said.send(());
            });
        match looking {
            Ok(_) => {
                let _ = hears.recv();
                self.update()
            }
            Err(_) => self.check(),
        }
    }

    /// Quit asked what it would stop, on the way to a restart, and the person carried on: the update stays ready.
    pub fn stays(&self) {
        let mut was = false;
        self.change(|state| was = std::mem::take(&mut state.restarting));
        if was {
            self.port.stays();
        }
    }

    /// Restarts into the update the person asked for: only one in place, and never while work runs, or while the
    /// runtime hasn't said whether any does. Asked again after a pause, so a turn that began a moment before the press
    /// is seen. Whether the app should quit now, which installs the update and opens it. Blocking: on a thread of its own.
    pub fn restart(&self) -> bool {
        let mut began = false;
        self.change(|state| {
            if matches!(state.update, Update::Ready { .. })
                && state.working == Some(false)
                && !state.restarting
            {
                state.restarting = true;
                state.restart_failed = None;
                began = true;
            }
        });
        if !began {
            return false;
        }
        self.port.settle();
        let mut still = true;
        self.change(|state| {
            if !state.restarting {
                still = false;
            } else if !matches!(state.update, Update::Ready { .. }) || state.working != Some(false)
            {
                state.restarting = false;
                still = false;
            }
        });
        if !still {
            return false;
        }
        match self.port.install() {
            Ok(()) => true,
            Err(why) => {
                self.failed(&why);
                false
            }
        }
    }

    pub fn update(&self) -> Update {
        self.state().update.clone()
    }

    pub fn glance(&self) -> UpdateGlance {
        self.state().glance()
    }

    /// The version of the update that waits to install; none for none.
    pub fn ready(&self) -> Option<String> {
        self.glance().ready
    }

    /// Checks a little after the first screen, then every four hours, on a thread of its own; `opened` returns once
    /// the first screen has drawn.
    pub fn every(&self, opened: impl FnOnce() + Send + 'static, first: Duration, every: Duration) {
        let this = self.clone();
        let _ = thread::Builder::new()
            .name("althar-updates".into())
            .spawn(move || {
                opened();
                thread::sleep(first);
                loop {
                    this.check();
                    thread::sleep(every);
                }
            });
    }
}

/// Updates as the app holds them: none at all but in a packaged app that updates itself ([`install::Installs::here`]).
/// Cloned, the same.
#[derive(Clone, Default)]
pub struct Updates {
    updating: Option<Updating>,
    updater: Option<Arc<updater::Updater>>,
    /// The system ends the session, and with it whatever an update would be installed by.
    session_ends: Arc<AtomicBool>,
}

impl Updates {
    /// Looks for updates where the app updates itself, telling `changed` what a window shows as it changes; the first
    /// look waits for `opened`, which returns once the first screen has drawn. `timing` hears each look begin and end, with why it
    /// failed, and `came` how each update came down, for main.log.
    pub fn start(
        packaged: bool,
        version: &str,
        changed: impl Fn(&UpdateGlance) + Send + Sync + 'static,
        opened: impl FnOnce() + Send + 'static,
        timing: impl Fn(&str, Option<f64>, Option<&str>) + Send + Sync + 'static,
        came: impl Fn(&updater::Came) + Send + Sync + 'static,
    ) -> Updates {
        let env = |name: &str| std::env::var(name).ok();
        let Some((installs, cache)) =
            install::Installs::here(packaged, env("APPIMAGE")).and_then(|installs| {
                let cache = updater::cache_dir(installs.platform(), &env)?;
                Some((installs, cache))
            })
        else {
            return Updates::default();
        };
        let source = match feed::test_feed(env("ALTHAR_UPDATE_FEED").as_deref()) {
            Some(folder) => updater::Source::Feed(folder),
            None => updater::Source::GitHub {
                owner: updater::OWNER.to_owned(),
                repo: updater::REPO.to_owned(),
            },
        };
        let updater = updater::Updater::new(
            source,
            version,
            crate::diagnostics::logs::node_arch(),
            cache,
            installs,
        );
        let updater = Arc::new(updater.telling(came));
        let timed = Timed {
            port: updater.clone(),
            timing,
        };
        let updating = Updating::new(Arc::new(timed), changed);
        updating.every(opened, FIRST_CHECK, EVERY);
        Updates {
            updating: Some(updating),
            updater: Some(updater),
            session_ends: Arc::default(),
        }
    }

    /// What a window shows of the update; none where the app doesn't update itself.
    pub fn glance(&self) -> Option<UpdateGlance> {
        self.updating.as_ref().map(Updating::glance)
    }

    /// Restarts into the update at the person's word, only while no work runs: whether the app should quit now, which
    /// installs it and opens the new version. Blocking.
    pub fn restart(&self) -> bool {
        self.updating.as_ref().is_some_and(Updating::restart)
    }

    /// Althar goes on, a restart into an update asked for or not ([`Updating::stays`]).
    pub fn stays(&self) {
        if let Some(updating) = &self.updating {
            updating.stays();
        }
    }

    /// Checks now, for the app menu's and About's Check for updates: what its dialog says. Blocking.
    pub fn check_now(&self, version: &str) -> Option<CheckSaid> {
        let updating = self.updating.as_ref()?;
        let found = updating.check_until_coming();
        let asks = self.updater.as_ref().is_some_and(|updater| updater.asks());
        Some(check_said(&found, updating.glance().working, asks, version))
    }

    /// Whether work runs: nothing restarts into an update while it does.
    pub fn working(&self, now: bool) {
        if let Some(updating) = &self.updating {
            updating.working(now);
        }
    }

    /// The version of the update that waits to install; none for none.
    pub fn ready(&self) -> Option<String> {
        self.updating.as_ref().and_then(Updating::ready)
    }

    /// Althar quits, its runtime stopped: an update in place is installed, as electron-updater's `autoInstallOnAppQuit`
    /// does, and opened where the person asked to restart into it. Why not, where it couldn't be.
    pub fn quitting(&self) -> Result<(), String> {
        match &self.updater {
            Some(updater) if !self.session_ends.load(Ordering::SeqCst) => updater.install_on_quit(),
            _ => Ok(()),
        }
    }

    /// Windows is signing the person out or shutting down: Althar quits with no update installed, as the installer
    /// would be ended half way through. The next quit installs it, as Electron's did.
    pub fn session_ends(&self) {
        self.session_ends.store(true, Ordering::SeqCst);
    }
}

/// What the app menu's and About's Check for updates says in its dialog, by what was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckSaid {
    pub warning: bool,
    pub message: String,
    pub detail: String,
    /// Restart and Later where an update is ready and nothing runs; OK alone otherwise.
    pub buttons: Vec<String>,
    /// Restart, the first button, restarts into it.
    pub offers_restart: bool,
}

/// The dialog's words for what a check found (updater.ts's `checkNow`); `asks`, that it goes in only by an administrator's
/// password, so never as Althar quits.
pub fn check_said(found: &Update, working: bool, asks: bool, version: &str) -> CheckSaid {
    let said = &althar_words::words().main.app.updates;
    let ok = vec![said.ok.to_owned()];
    let plain = |message: String, detail: String| CheckSaid {
        warning: false,
        message,
        detail,
        buttons: ok.clone(),
        offers_restart: false,
    };
    match found {
        Update::None | Update::Checking => {
            plain(said.current.to_owned(), said.current_detail(version))
        }
        Update::Downloading { version } => plain(
            said.downloading(version),
            said.downloading_detail.to_owned(),
        ),
        Update::Failed { why } => CheckSaid {
            warning: true,
            ..plain(said.failed.to_owned(), why.clone())
        },
        Update::Ready { version } if working => {
            let detail = if asks {
                said.ready_asks_working
            } else {
                said.ready_working
            };
            plain(said.ready(version), detail.to_owned())
        }
        Update::Ready { version } => CheckSaid {
            warning: false,
            message: said.ready(version),
            detail: if asks {
                said.ready_asks
            } else {
                said.ready_detail
            }
            .to_owned(),
            buttons: vec![said.restart.to_owned(), said.later.to_owned()],
            offers_restart: true,
        },
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// The updater as `Updating` sees it: a check that does what the test says, an install that may fail.
    type Check = Box<dyn Fn(&Updating) -> Result<(), String> + Send>;

    #[derive(Default)]
    struct Port {
        checked: AtomicUsize,
        installed: AtomicUsize,
        check: Mutex<Option<Check>>,
        install_fails: Mutex<Option<String>>,
        on_settle: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    }

    impl UpdaterPort for Port {
        fn check(&self, updates: &Updating) -> Result<(), String> {
            self.checked.fetch_add(1, Ordering::SeqCst);
            match self.check.lock().unwrap().as_ref() {
                Some(check) => check(updates),
                None => Ok(()),
            }
        }
        fn install(&self) -> Result<(), String> {
            match self.install_fails.lock().unwrap().clone() {
                Some(why) => Err(why),
                None => {
                    self.installed.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            }
        }
        fn stays(&self) {
            self.installed.fetch_sub(1, Ordering::SeqCst);
        }
        fn settle(&self) {
            if let Some(settle) = self.on_settle.lock().unwrap().take() {
                settle();
            }
        }
    }

    fn updating() -> (Updating, Arc<Port>, Arc<Mutex<Vec<UpdateGlance>>>) {
        let port = Arc::new(Port::default());
        let told = Arc::new(Mutex::new(Vec::new()));
        let heard = told.clone();
        let updates = Updating::new(port.clone(), move |glance| {
            heard.lock().unwrap().push(glance.clone())
        });
        (updates, port, told)
    }

    fn glance(
        ready: Option<&str>,
        working: bool,
        restarting: bool,
        failed: Option<&str>,
    ) -> UpdateGlance {
        UpdateGlance {
            ready: ready.map(str::to_owned),
            working,
            restarting,
            failed: failed.map(str::to_owned),
        }
    }

    #[test]
    fn restarts_into_an_update_only_once_it_is_in_place_and_never_while_work_runs() {
        let (updates, port, told) = updating();
        updates.checking();
        updates.available("0.1.1");
        // Downloaded is not in place: until then, nothing shows and nothing restarts.
        assert!(!updates.restart());
        assert!(told.lock().unwrap().is_empty());
        updates.working(true);
        updates.staged();
        assert_eq!(updates.glance(), glance(Some("0.1.1"), true, false, None));
        assert!(!updates.restart());
        assert_eq!(port.installed.load(Ordering::SeqCst), 0);
        updates.working(false);
        assert!(updates.restart());
        assert_eq!(port.installed.load(Ordering::SeqCst), 1);
        // Asked twice, it restarts once.
        assert!(!updates.restart());
        assert_eq!(
            told.lock().unwrap().last(),
            Some(&glance(Some("0.1.1"), false, true, None))
        );
    }

    #[test]
    fn a_check_answers_as_the_version_it_found_starts_to_come_down() {
        let (updates, port, _) = updating();
        let (arrives, arrived) = mpsc::channel();
        let arrived = Mutex::new(arrived);
        *port.check.lock().unwrap() = Some(Box::new(move |updates| {
            updates.checking();
            updates.available("0.1.1");
            let _ = arrived.lock().unwrap().recv();
            updates.staged();
            Ok(())
        }));
        let version = "0.1.1".to_owned();
        assert_eq!(
            updates.check_until_coming(),
            Update::Downloading { version }
        );
        // It goes on coming; and with nothing newer, the check says so once it is over.
        arrives.send(()).unwrap();
        let (none, port, _) = updating();
        *port.check.lock().unwrap() = Some(Box::new(|updates| {
            updates.checking();
            updates.none();
            Ok(())
        }));
        assert_eq!(none.check_until_coming(), Update::None);
    }

    #[test]
    fn carried_on_at_quits_question_the_update_stays_ready_to_restart_into() {
        let (updates, port, _) = updating();
        updates.working(false);
        updates.available("0.1.1");
        updates.staged();
        // Nothing asked: nothing to take back.
        updates.stays();
        assert!(updates.restart());
        updates.stays();
        assert_eq!(port.installed.load(Ordering::SeqCst), 0);
        assert_eq!(updates.glance(), glance(Some("0.1.1"), false, false, None));
        assert!(updates.restart());
    }

    #[test]
    fn restarts_only_once_the_runtime_has_said_nothing_runs_and_not_when_work_began_just_before_the_press()
     {
        let (updates, port, _) = updating();
        updates.available("0.1.1");
        updates.staged();
        // The runtime hasn't said yet: as if work ran.
        assert!(updates.glance().working);
        assert!(!updates.restart());
        updates.working(false);
        // A turn starts while the restart waits for word of it.
        let during = updates.clone();
        *port.on_settle.lock().unwrap() = Some(Box::new(move || during.working(true)));
        assert!(!updates.restart());
        assert_eq!(port.installed.load(Ordering::SeqCst), 0);
        assert_eq!(updates.glance(), glance(Some("0.1.1"), true, false, None));
    }

    #[test]
    fn says_why_a_restart_didn_t_happen_and_keeps_the_update_ready_to_try_again() {
        let (updates, port, _) = updating();
        updates.working(false);
        updates.available("0.1.1");
        updates.staged();
        assert!(updates.restart());
        updates.failed("Code signature at URL … did not pass validation");
        assert_eq!(
            updates.glance(),
            glance(
                Some("0.1.1"),
                false,
                false,
                Some("Code signature at URL … did not pass validation")
            )
        );
        assert!(updates.restart());
        assert_eq!(updates.glance().failed, None);
        *port.install_fails.lock().unwrap() =
            Some("No update available, can’t quit and install".into());
        updates.failed("again");
        assert!(!updates.restart());
        assert_eq!(
            updates.glance().failed.as_deref(),
            Some("No update available, can’t quit and install")
        );
    }

    #[test]
    fn looks_for_an_update_only_while_none_is_coming_or_ready_and_says_what_was_found_failures_included()
     {
        let (updates, port, _) = updating();
        *port.check.lock().unwrap() =
            Some(Box::new(|_| Err("net::ERR_INTERNET_DISCONNECTED".into())));
        assert_eq!(
            updates.check(),
            Update::Failed {
                why: "net::ERR_INTERNET_DISCONNECTED".into()
            }
        );
        *port.check.lock().unwrap() = Some(Box::new(|updates| {
            updates.none();
            Ok(())
        }));
        updates.checking();
        assert_eq!(updates.check(), Update::None);
        updates.available("0.1.1");
        assert_eq!(
            updates.check(),
            Update::Downloading {
                version: "0.1.1".into()
            }
        );
        updates.staged();
        // A later check failing doesn't take away an update already in place.
        updates.failed("No published versions on GitHub");
        assert_eq!(
            updates.check(),
            Update::Ready {
                version: "0.1.1".into()
            }
        );
        assert_eq!(port.checked.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn says_in_the_check_s_dialog_what_was_found_with_restart_only_where_nothing_runs() {
        let ready = Update::Ready {
            version: "0.2.0".into(),
        };
        assert!(check_said(&ready, false, false, "0.1.0").offers_restart);
        assert!(!check_said(&ready, true, false, "0.1.0").offers_restart);
        assert!(
            check_said(
                &Update::Failed {
                    why: "offline".into()
                },
                false,
                false,
                "0.1.0"
            )
            .warning
        );
        // One that goes in by a password is never said to go in as Althar quits.
        for working in [false, true] {
            let asks = check_said(&ready, working, true, "0.1.0");
            assert!(asks.detail.contains("password") && !asks.detail.contains("quit"));
            assert_eq!(asks.offers_restart, !working);
        }
        assert_eq!(
            check_said(&Update::None, false, false, "0.1.0")
                .buttons
                .len(),
            1
        );
    }
}
