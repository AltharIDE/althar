//! The app's own preferences, as Settings changes them and the window uses them (`shared/window/usePreferences.ts`), such
//! as the editor files open in. One store for the app's windows, read once and kept until a change. A change shows at
//! once, on every screen of each; changes are ordered across them, wherever they were made: only the latest one's answer is shown.
//! Any change the app can't keep is said by `failed` where it was made, and what it kept is read again.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use gpui_kit::{App, BorrowAppContext as _, Global};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::host::Hosted;
use crate::model::{Scope, State};

/// The app's own preferences, each as kept or where it starts: those the window reads (the shell's `AppPreferences`,
/// `main/preferences/appPreferences.ts`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Preferences {
    /// `system`, or a locale's tag.
    pub language: String,
    pub keep_awake: bool,
    pub awake_on_battery: bool,
    pub editor: Option<String>,
    pub notify_calls: bool,
    pub notify_ready: bool,
    pub notify_stopped: bool,
    pub badge: bool,
    /// The sound a notification plays: an alert sound by name, `default` for the system's own, none for silent.
    pub sound: Option<String>,
    pub last_sound: Option<String>,
    pub show_load: bool,
    pub usage_data: bool,
    pub crash_reports: bool,
    /// `light`, `dark` or `system`.
    pub appearance: String,
    /// `althar` or `system`.
    pub accent: String,
    pub open_at_login: bool,
    pub command_line: bool,
    /// `beside`, `outside` or `local`.
    pub browser_links: String,
    /// `page`, `quit`, `task` or `site`.
    pub browser_cookies: String,
}

impl Default for Preferences {
    /// Where each starts, until the app says.
    fn default() -> Preferences {
        Preferences {
            language: "system".into(),
            keep_awake: true,
            awake_on_battery: false,
            editor: None,
            notify_calls: true,
            notify_ready: true,
            notify_stopped: true,
            badge: true,
            sound: None,
            last_sound: None,
            show_load: true,
            usage_data: true,
            crash_reports: true,
            appearance: "light".into(),
            accent: "althar".into(),
            open_at_login: false,
            command_line: true,
            browser_links: "local".into(),
            browser_cookies: "task".into(),
        }
    }
}

impl Preferences {
    /// With `key` holding `value`; as it was where that isn't what the key holds.
    pub fn with(&self, key: &str, value: &Value) -> Preferences {
        let mut all = serde_json::to_value(self).unwrap_or_default();
        all[key] = value.clone();
        serde_json::from_value(all).unwrap_or_else(|_| self.clone())
    }

    /// Whether any kind of notification shows.
    pub fn notifying(&self) -> bool {
        self.notify_calls || self.notify_ready || self.notify_stopped
    }
}

/// The preferences as the app's windows have them, one for all their screens: a change made in one shows in every other's.
pub struct PreferenceStore {
    host: Hosted,
    now: RefCell<Preferences>,
    /// Changes made in the window, in the order they were made.
    made: Cell<u64>,
    heard: RefCell<Vec<Weak<Scope>>>,
}

/// The one the app's open windows share, for as long as any is.
#[derive(Default)]
struct Shared(Weak<PreferenceStore>);

impl Global for Shared {}

impl PreferenceStore {
    /// The one the windows open now share; made by the first, on its own `host`, each of which keeps the same ones.
    pub fn shared(host: &Hosted, cx: &mut App) -> Rc<PreferenceStore> {
        if let Some(open) = cx.default_global::<Shared>().0.upgrade() {
            return open;
        }
        let store = PreferenceStore::new(host.clone());
        cx.set_global(Shared(Rc::downgrade(&store)));
        store
    }

    pub fn new(host: Hosted) -> Rc<PreferenceStore> {
        Rc::new(PreferenceStore {
            now: RefCell::new(host.preferences()),
            host,
            made: Cell::new(0),
            heard: RefCell::default(),
        })
    }

    pub fn now(&self) -> Preferences {
        self.now.borrow().clone()
    }

    fn put(&self, next: Preferences) {
        *self.now.borrow_mut() = next;
        let scopes: Vec<Rc<Scope>> = {
            let mut heard = self.heard.borrow_mut();
            heard.retain(|scope| scope.strong_count() > 0);
            heard.iter().filter_map(Weak::upgrade).collect()
        };
        for scope in scopes {
            scope.changed();
        }
    }
}

/// The preferences as one screen reads and changes them.
#[derive(Clone)]
pub struct PreferencesModel {
    store: Rc<PreferenceStore>,
    /// Told of each change, wherever it was made, while the screen stands.
    scope: Rc<Scope>,
    failed: State<bool>,
}

impl PreferencesModel {
    pub fn new(store: &Rc<PreferenceStore>, scope: &Scope) -> PreferencesModel {
        let held = Rc::new(scope.clone());
        store.heard.borrow_mut().push(Rc::downgrade(&held));
        PreferencesModel {
            store: store.clone(),
            scope: held,
            failed: State::new(false, scope),
        }
    }

    pub fn now(&self) -> Preferences {
        self.store.now()
    }

    /// The last change made here couldn't be kept.
    pub fn failed(&self) -> bool {
        *self.failed.get()
    }

    /// Shows `key` as `value`, and keeps it.
    pub fn set(&self, key: &str, value: impl Into<Value>) {
        let value = value.into();
        let store = self.store.clone();
        let at = store.made.get() + 1;
        store.made.set(at);
        self.failed.update_if(std::mem::take);
        let shown = store.now.borrow().with(key, &value);
        store.put(shown);
        let keeping = store.host.set_preference(key, value);
        let failed = self.failed.clone();
        self.scope.detach(async move {
            match keeping.await {
                Some(kept) => {
                    if store.made.get() == at {
                        store.put(kept);
                    }
                }
                None => {
                    failed.set(true);
                    store.put(store.host.preferences());
                }
            }
        });
    }
}
