//! What the end-to-end specs catch of the system (`test-hooks`, never in a release), as they replace Electron's
//! `Notification`, `powerMonitor`, `powerSaveBlocker` and `shell.openExternal`: the notifications shown and the count,
//! what holds this computer awake and what powers it, and the pages opened outside. Each goes to the system until a
//! spec says to catch it.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::attention::awake::{LetGo, Power, Said};
use crate::attention::notify::Sound;
use crate::attention::{Desktop, Notice, NoticeEvent};

/// Whether a spec catches what reaches the person outside the window.
static ATTENTION: AtomicBool = AtomicBool::new(false);
/// Whether it says that none of Althar's windows is in front.
static AWAY: AtomicBool = AtomicBool::new(false);
static ON_BATTERY: AtomicBool = AtomicBool::new(false);
/// Whether the computer has lost its connection, whatever its interfaces say.
static OFFLINE: AtomicBool = AtomicBool::new(false);
static HOLDS: AtomicUsize = AtomicUsize::new(0);
static SHOWN: Mutex<Vec<(u64, Notice)>> = Mutex::new(Vec::new());
static COUNT: Mutex<Option<u64>> = Mutex::new(None);
static HEARD: Mutex<Option<Hears>> = Mutex::new(None);
/// The pages opened outside since a spec last asked, once one says to catch them.
static OPENED: Mutex<Option<Vec<String>>> = Mutex::new(None);

type Hears = Arc<dyn Fn(NoticeEvent) + Send + Sync>;

fn held<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn catching() -> bool {
    ATTENTION.load(Ordering::SeqCst)
}

/// Catches notifications, the count and what holds this computer awake from now on, plugged in until [`power`] says.
pub fn catch_attention() {
    ATTENTION.store(true, Ordering::SeqCst);
}

/// The person is in another app, whatever window the display says is in front, or is back.
pub fn go_away(away: bool) {
    AWAY.store(away, Ordering::SeqCst);
}

pub fn away() -> bool {
    AWAY.load(Ordering::SeqCst)
}

/// The computer loses its connection, or has it back, as the system would say it.
pub fn go_offline(offline: bool) {
    OFFLINE.store(offline, Ordering::SeqCst);
}

pub fn offline() -> bool {
    OFFLINE.load(Ordering::SeqCst)
}

/// What a notification caught said, and whether it made no sound of its own.
pub struct Caught {
    pub title: String,
    pub body: String,
    pub silent: bool,
}

pub fn notifications() -> Vec<Caught> {
    held(&SHOWN)
        .iter()
        .map(|(_, notice)| Caught {
            title: notice.title.clone(),
            body: notice.body.clone(),
            silent: notice.sound == Sound::Silent,
        })
        .collect()
}

/// Clicks the last notification caught, or the last of a title; whether there was one.
pub fn click_notification(title: Option<&str>) -> bool {
    let last = (held(&SHOWN).iter())
        .rfind(|(_, one)| title.is_none_or(|title| one.title == title))
        .map(|(id, _)| *id);
    let heard = held(&HEARD).clone();
    match (last, heard) {
        (Some(id), Some(heard)) => {
            heard(NoticeEvent::Clicked(id));
            true
        }
        _ => false,
    }
}

/// The count last put on the Dock or the launcher, once caught.
pub fn count() -> Option<u64> {
    *held(&COUNT)
}

/// How many holds keep this computer awake.
pub fn holds() -> usize {
    HOLDS.load(Ordering::SeqCst)
}

/// What powers this computer: the caller then tells attention the source changed.
pub fn power(on_battery: bool) {
    ON_BATTERY.store(on_battery, Ordering::SeqCst);
}

/// Catches the pages opened outside from now on, rather than opening them.
pub fn catch_opened() {
    held(&OPENED).get_or_insert_default();
}

/// The pages opened outside since last asked.
pub fn opened() -> Vec<String> {
    held(&OPENED)
        .as_mut()
        .map(std::mem::take)
        .unwrap_or_default()
}

/// Keeps `url` where a spec catches them; whether it did.
pub(crate) fn keep_opened(url: &str) -> bool {
    match held(&OPENED).as_mut() {
        Some(opened) => {
            opened.push(url.to_owned());
            true
        }
        None => false,
    }
}

/// The desktop, caught while a spec asks.
pub(crate) struct CaughtDesktop(Box<dyn Desktop>);

impl CaughtDesktop {
    pub(crate) fn over(
        heard: Hears,
        desktop: impl FnOnce(Hears) -> Box<dyn Desktop>,
    ) -> Box<dyn Desktop> {
        *held(&HEARD) = Some(heard.clone());
        Box::new(CaughtDesktop(desktop(heard)))
    }
}

impl Desktop for CaughtDesktop {
    fn supported(&self) -> bool {
        // The specs' quiet run on a Mac shows a person nothing.
        let quiet = std::env::var("ALTHAR_QUIET").is_ok_and(|on| on == "1");
        catching() || (!quiet && self.0.supported())
    }
    fn show(&self, id: u64, notice: Notice) {
        if !catching() {
            return self.0.show(id, notice);
        }
        held(&SHOWN).push((id, notice));
    }
    fn close(&self, id: u64) {
        if !catching() {
            self.0.close(id);
        }
    }
    fn count(&self, count: u64) {
        if !catching() {
            return self.0.count(count);
        }
        *held(&COUNT) = Some(count);
    }
}

/// This computer's power, caught while a spec asks.
pub(crate) struct CaughtPower(pub(crate) Arc<dyn Power>);

impl Power for CaughtPower {
    fn hold(&self, said: Said) -> LetGo {
        if !catching() {
            return self.0.hold(said);
        }
        HOLDS.fetch_add(1, Ordering::SeqCst);
        Box::new(|| {
            HOLDS.fetch_sub(1, Ordering::SeqCst);
        })
    }
    fn on_battery(&self) -> bool {
        if catching() {
            ON_BATTERY.load(Ordering::SeqCst)
        } else {
            self.0.on_battery()
        }
    }
}
