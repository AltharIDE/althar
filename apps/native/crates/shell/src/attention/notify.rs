//! What the person asked to be told outside the window (apps/desktop/src/main/attention/notify.ts): each kind of nudge
//! the runtime says has a switch of its own, and the count one more. A kind the app doesn't know is told, as a call
//! would be. And whether the system shows them at all, as Settings says it.

use std::collections::VecDeque;

use serde::Serialize;

use crate::preferences::AppPreferences;

/// Whether a nudge of this kind (`call`, `ready`, `stopped`) shows as a notification.
pub fn tells(kind: &str, preferences: &AppPreferences) -> bool {
    match kind {
        "ready" => preferences.notify_ready,
        "stopped" => preferences.notify_stopped,
        _ => preferences.notify_calls,
    }
}

/// The system's own notification sound, where it has no alert sounds to choose from (Windows, Linux).
pub const SYSTEM_SOUND: &str = "default";

/// How a notification sounds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sound {
    Silent,
    /// The system's own.
    System,
    /// One of the Mac's alert sounds, by name.
    Named(String),
}

pub fn sound_of(preferences: &AppPreferences) -> Sound {
    match preferences.sound.as_deref() {
        None => Sound::Silent,
        Some(SYSTEM_SOUND) => Sound::System,
        Some(name) => Sound::Named(name.to_owned()),
    }
}

/// What the Dock or the launcher counts: how many things wait, or nothing while its count is off.
pub fn dock_count(waiting: u64, preferences: &AppPreferences) -> u64 {
    if preferences.badge { waiting } else { 0 }
}

/// Whether the system shows Althar's notifications, as far as it has said.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Allowed {
    Allowed,
    Refused,
    Unknown,
}

/// What Settings shows of Althar's notifications.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NotificationsState {
    /// The system, as Electron names it, for the words that name its settings.
    pub platform: &'static str,
    pub notifications: Allowed,
    /// Whether the system has notification settings Althar can open: macOS and Windows.
    pub settings: bool,
}

/// The platform as Node names it.
pub fn platform() -> &'static str {
    if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(windows) {
        "win32"
    } else {
        "linux"
    }
}

/// The system's notification settings, where it has a way to open them.
pub fn notification_settings(platform: &str) -> Option<&'static str> {
    match platform {
        "darwin" => Some("x-apple.systempreferences:com.apple.preference.notifications"),
        "win32" => Some("ms-settings:notifications"),
        _ => None,
    }
}

/// What became of a notification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Became {
    Shown,
    Failed,
}

/// Whether the system shows Althar's notifications, as each notification says. Neither macOS nor Windows lets an app
/// read it, but each notification says what became of it: one that fails was turned away. On a Mac, one shown means
/// they are on, since macOS fails every one it won't allow; on Windows, one may fail after it was shown, so being shown
/// says only that the last refusal no longer holds; on Linux, being shown says nothing. The last one said stands until
/// the person opens the system's settings from Althar, where they may change it.
#[derive(Debug)]
pub struct NotificationsHeard {
    platform: &'static str,
    now: Allowed,
}

impl NotificationsHeard {
    pub fn new(platform: &'static str) -> NotificationsHeard {
        NotificationsHeard {
            platform,
            now: Allowed::Unknown,
        }
    }

    pub fn now(&self) -> Allowed {
        self.now
    }

    /// Hears what became of a notification: what it now is, where that changed.
    pub fn heard(&mut self, became: Became) -> Option<Allowed> {
        let next = match (became, self.platform) {
            (Became::Failed, _) => Allowed::Refused,
            (Became::Shown, "darwin") => Allowed::Allowed,
            (Became::Shown, "win32") if self.now == Allowed::Refused => Allowed::Unknown,
            _ => return None,
        };
        self.become_(next)
    }

    /// The person went to change it in the system's settings: what was heard may no longer hold.
    pub fn forget(&mut self) -> Option<Allowed> {
        self.become_(Allowed::Unknown)
    }

    fn become_(&mut self, next: Allowed) -> Option<Allowed> {
        (next != self.now).then(|| {
            self.now = next;
            next
        })
    }
}

/// How many threads' notifications are kept to be clicked: older ones are closed.
pub const SHOWN_MOST: usize = 20;

/// Notifications the person may still click: one per thread, its newest, which replaces the one before; no more than
/// `most`. What goes is handed back, to be closed.
#[derive(Debug)]
pub struct Shown<N> {
    most: usize,
    by_thread: VecDeque<(String, N)>,
}

impl<N: PartialEq + Clone> Shown<N> {
    pub fn new(most: usize) -> Shown<N> {
        Shown {
            most,
            by_thread: VecDeque::new(),
        }
    }

    /// Keeps `notification` for its thread: the ones to close, the one it replaces and the oldest past `most`.
    pub fn add(&mut self, thread_id: &str, notification: N) -> Vec<N> {
        let mut closing = Vec::new();
        if let Some(at) = self
            .by_thread
            .iter()
            .position(|(thread, _)| thread == thread_id)
            && let Some((_, before)) = self.by_thread.remove(at)
        {
            closing.push(before);
        }
        self.by_thread
            .push_back((thread_id.to_owned(), notification));
        while self.by_thread.len() > self.most {
            if let Some((_, oldest)) = self.by_thread.pop_front() {
                closing.push(oldest);
            }
        }
        closing
    }

    /// Lets go of a notification clicked or closed, unless a newer one replaced it.
    pub fn let_go(&mut self, thread_id: &str, notification: &N) {
        if let Some(at) = self
            .by_thread
            .iter()
            .position(|(thread, kept)| thread == thread_id && kept == notification)
        {
            self.by_thread.remove(at);
        }
    }

    pub fn len(&self) -> usize {
        self.by_thread.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_thread.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_each_kind_of_nudge_by_its_own_switch_and_an_unknown_kind_as_a_call() {
        let off = AppPreferences {
            notify_calls: false,
            ..AppPreferences::default()
        };
        assert!(!tells("call", &off) && !tells("something-new", &off));
        assert!(tells("ready", &off) && tells("stopped", &off));
        let quiet = AppPreferences {
            notify_ready: false,
            notify_stopped: false,
            ..AppPreferences::default()
        };
        assert!(!tells("ready", &quiet) && !tells("stopped", &quiet) && tells("call", &quiet));
    }

    #[test]
    fn is_silent_with_no_sound_chosen_and_counts_only_while_the_count_is_on() {
        assert_eq!(sound_of(&AppPreferences::default()), Sound::Silent);
        let glass = AppPreferences {
            sound: Some("Glass".into()),
            ..AppPreferences::default()
        };
        assert_eq!(sound_of(&glass), Sound::Named("Glass".into()));
        let system = AppPreferences {
            sound: Some("default".into()),
            ..AppPreferences::default()
        };
        assert_eq!(sound_of(&system), Sound::System);
        assert_eq!(dock_count(3, &AppPreferences::default()), 3);
        assert_eq!(
            dock_count(
                3,
                &AppPreferences {
                    badge: false,
                    ..AppPreferences::default()
                }
            ),
            0
        );
    }

    #[test]
    fn keeps_one_notification_per_thread_its_newest_and_no_more_than_a_few_threads() {
        let mut shown = Shown::new(2);
        assert!(shown.add("a", 1).is_empty());
        assert_eq!(shown.add("a", 2), vec![1]);
        assert!(shown.add("b", 3).is_empty());
        assert_eq!(shown.add("c", 4), vec![2]);
        assert_eq!(shown.len(), 2);
        // What closed late, once replaced, lets go of nothing newer.
        shown.let_go("a", &1);
        assert_eq!(shown.len(), 2);
        shown.let_go("b", &3);
        assert_eq!(shown.len(), 1);
    }

    #[test]
    fn hears_whether_the_system_shows_them_as_each_platform_says() {
        let mut mac = NotificationsHeard::new("darwin");
        assert_eq!(mac.now(), Allowed::Unknown);
        assert_eq!(mac.heard(Became::Shown), Some(Allowed::Allowed));
        assert_eq!(mac.heard(Became::Shown), None);
        assert_eq!(mac.heard(Became::Failed), Some(Allowed::Refused));
        assert_eq!(mac.forget(), Some(Allowed::Unknown));
        let mut windows = NotificationsHeard::new("win32");
        assert_eq!(windows.heard(Became::Shown), None);
        assert_eq!(windows.heard(Became::Failed), Some(Allowed::Refused));
        assert_eq!(windows.heard(Became::Shown), Some(Allowed::Unknown));
        let mut linux = NotificationsHeard::new("linux");
        assert_eq!(linux.heard(Became::Shown), None);
        assert_eq!(linux.now(), Allowed::Unknown);
        assert_eq!(notification_settings("linux"), None);
        assert!(
            notification_settings("darwin").is_some() && notification_settings("win32").is_some()
        );
    }
}
