//! The app's own preferences, as Electron's main keeps them (apps/desktop/src/main/preferences/): each with what it
//! starts as and what it may hold, kept in the profile's desktop.json beside the icon and the edge, a key each; a value
//! missing, or not what its key holds, reads as where it starts. Settings reads and changes them through here, which is
//! where they take effect: keeping the computer awake while work runs, which notifications show, the count and a sound,
//! whether usage data and crash reports go, whether Althar opens at login, whether the command line reaches it.
//!
//! [`Preferences`] holds them as this launch has them: read from the profile at start, changed one at a time, each kept
//! before it is acted on. Usage data and crash reports each pause as their switch changes, before the change is kept,
//! and go on only as the kept one says ([`consent`]).

pub mod claim;
pub mod consent;
pub mod file;
pub mod flags;
pub mod language;
pub mod login;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use claim::ClaimOnce;
use consent::{Consent, do_not_track};
use file::{Json, Kept};

/// Light or dark, or as the system is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    Light,
    Dark,
    System,
}

/// Which accent focus rings, chosen fills and selection take: Althar's violet, or the system's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccentSource {
    Althar,
    System,
}

/// Where a link in a thread opens: beside the conversation, in the person's browser, or by address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LinksOpen {
    Local,
    Beside,
    Outside,
}

/// How long pages beside a conversation keep cookies (apps/desktop/src/main/browser/cookies.ts).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CookieKeep {
    Page,
    Quit,
    Task,
    Site,
}

/// The app's own preferences, each as kept or where it starts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppPreferences {
    /// `system`, or a locale's tag; `pseudo` is kept for a build with the tests' hooks.
    pub language: String,
    /// Keeps the computer from sleeping while any work runs or waits; the display may still sleep.
    pub keep_awake: bool,
    /// And on battery too; otherwise only while it is plugged in.
    pub awake_on_battery: bool,
    /// Which editor a task's files open in, by its id; none for the first one found.
    pub editor: Option<String>,
    pub notify_calls: bool,
    pub notify_ready: bool,
    pub notify_stopped: bool,
    /// How many things wait, on the Dock or the launcher.
    pub badge: bool,
    /// The sound each notification plays: one of the Mac's alert sounds by name, `default` for the system's own, none
    /// for silent.
    pub sound: Option<String>,
    /// The sound before the Sound card silenced them, which turning it on again puts back.
    pub last_sound: Option<String>,
    /// How hard the computer works, in the window's bar; read only while it shows.
    pub show_load: bool,
    pub usage_data: bool,
    pub crash_reports: bool,
    pub appearance: Appearance,
    pub accent: AccentSource,
    pub open_at_login: bool,
    /// The command line reaches this computer's workspace over the runtime's private socket.
    pub command_line: bool,
    /// The last choice to keep work running after the last window closes; an explicit Quit clears it.
    pub keep_working_on_close: bool,
    /// Off a Mac, closing the last window leaves Althar in the tray: said once.
    pub in_tray_said: bool,
    pub browser_links: LinksOpen,
    pub browser_cookies: CookieKeep,
    /// Where new tasks' folders go, by full path; none for where the platform keeps them.
    pub task_folders: Option<String>,
    /// Where they went before, newest first, at most five.
    pub task_folders_earlier: Vec<String>,
    /// Workspaces are still experimental: said once.
    pub homes_experimental_said: bool,
}

/// What a key may hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    OnOff(bool),
    Sound,
    Editor,
    Appearance,
    Language,
    Accent,
    Links,
    Cookies,
    Folder,
    Folders,
}

/// Every key, in the order Electron's table has them, with what it holds.
const KEYS: [(&str, Kind); 24] = [
    ("language", Kind::Language),
    ("keepAwake", Kind::OnOff(true)),
    ("awakeOnBattery", Kind::OnOff(false)),
    ("editor", Kind::Editor),
    ("notifyCalls", Kind::OnOff(true)),
    ("notifyReady", Kind::OnOff(true)),
    ("notifyStopped", Kind::OnOff(true)),
    ("badge", Kind::OnOff(true)),
    ("sound", Kind::Sound),
    ("lastSound", Kind::Sound),
    ("showLoad", Kind::OnOff(true)),
    ("usageData", Kind::OnOff(true)),
    ("crashReports", Kind::OnOff(true)),
    ("appearance", Kind::Appearance),
    ("accent", Kind::Accent),
    ("openAtLogin", Kind::OnOff(false)),
    ("commandLine", Kind::OnOff(true)),
    ("keepWorkingOnClose", Kind::OnOff(false)),
    ("inTraySaid", Kind::OnOff(false)),
    ("browserLinks", Kind::Links),
    ("browserCookies", Kind::Cookies),
    ("taskFolders", Kind::Folder),
    ("taskFoldersEarlier", Kind::Folders),
    ("homesExperimentalSaid", Kind::OnOff(false)),
];

/// The keys only their own controls change, never Settings' generic set: a folder is checked before it is kept.
pub const OWN_CONTROL: [&str; 2] = ["taskFolders", "taskFoldersEarlier"];

/// Every key's name, as desktop.json has it.
pub fn keys() -> impl Iterator<Item = &'static str> {
    KEYS.iter().map(|(key, _)| *key)
}

fn kind_of(key: &str) -> Option<Kind> {
    KEYS.iter()
        .find(|(name, _)| *name == key)
        .map(|(_, kind)| *kind)
}

pub fn is_key(key: &str) -> bool {
    kind_of(key).is_some()
}

/// A word made of letters and spaces, as one of the Mac's alert sounds is named.
fn is_sound_name(text: &str) -> bool {
    let mut chars = text.chars();
    text.chars().count() <= 40
        && chars
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphabetic() || c == ' ')
}

/// A folder by its full path, on macOS and Linux or Windows.
fn is_full_path(value: &Value) -> bool {
    let Some(path) = value.as_str() else {
        return false;
    };
    let bytes = path.as_bytes();
    path.encode_utf16().count() < 4096
        && (path.starts_with('/')
            || path.starts_with("\\\\")
            || (bytes.len() >= 3
                && bytes[0].is_ascii_alphabetic()
                && bytes[1] == b':'
                && (bytes[2] == b'\\' || bytes[2] == b'/')))
}

impl Kind {
    fn starts(self) -> Value {
        match self {
            Kind::OnOff(on) => Value::Bool(on),
            Kind::Sound | Kind::Editor | Kind::Folder => Value::Null,
            Kind::Appearance => Value::from("light"),
            Kind::Language => Value::from("system"),
            Kind::Accent => Value::from("althar"),
            Kind::Links => Value::from("local"),
            Kind::Cookies => Value::from("task"),
            Kind::Folders => Value::Array(Vec::new()),
        }
    }

    fn holds(self, value: &Value) -> bool {
        let one_of = |words: &[&str]| value.as_str().is_some_and(|word| words.contains(&word));
        match self {
            Kind::OnOff(_) => value.is_boolean(),
            Kind::Sound => value.is_null() || value.as_str().is_some_and(is_sound_name),
            Kind::Editor => {
                value.is_null()
                    || value.as_str().is_some_and(|id| {
                        (1..=40).contains(&id.len())
                            && id
                                .bytes()
                                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                    })
            }
            Kind::Appearance => one_of(&["light", "dark", "system"]),
            Kind::Language => value.as_str().is_some_and(|tag| {
                tag == "system" || tag == "pseudo" || althar_words::Locale::of(tag).is_some()
            }),
            Kind::Accent => one_of(&["althar", "system"]),
            Kind::Links => one_of(&["local", "beside", "outside"]),
            Kind::Cookies => one_of(&["page", "quit", "task", "site"]),
            Kind::Folder => value.is_null() || is_full_path(value),
            Kind::Folders => value
                .as_array()
                .is_some_and(|list| list.len() <= 5 && list.iter().all(is_full_path)),
        }
    }
}

/// Whether `value` is one `key` can hold.
pub fn holds(key: &str, value: &Value) -> bool {
    kind_of(key).is_some_and(|kind| kind.holds(value))
}

impl AppPreferences {
    /// Each key's own value where it is one that key can hold, else where it starts.
    pub fn from_kept(kept: &Kept) -> AppPreferences {
        let mut map = Map::new();
        for (key, kind) in KEYS {
            let value = kept.value(key);
            map.insert(
                key.to_owned(),
                if kind.holds(&value) {
                    value
                } else {
                    kind.starts()
                },
            );
        }
        // Every value is one its field reads: each was checked or is where it starts.
        serde_json::from_value(Value::Object(map)).unwrap_or_default()
    }

    /// A key's value, as the window and desktop.json have it.
    pub fn get(&self, key: &str) -> Option<Value> {
        let all = serde_json::to_value(self).ok()?;
        all.get(key).cloned()
    }

    /// The same with one key changed, where the key holds the value.
    fn with(&self, key: &str, value: Value) -> Option<AppPreferences> {
        if !holds(key, &value) {
            return None;
        }
        let mut all = serde_json::to_value(self).ok()?;
        all.as_object_mut()?.insert(key.to_owned(), value);
        serde_json::from_value(all).ok()
    }
}

impl Default for AppPreferences {
    fn default() -> AppPreferences {
        let map: Map<String, Value> = KEYS
            .iter()
            .map(|(key, kind)| ((*key).to_owned(), kind.starts()))
            .collect();
        serde_json::from_value(Value::Object(map)).expect("every preference starts as one it holds")
    }
}

/// Why a change to a preference was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Althar has no preference of that name.
    NoSuchKey(String),
    /// Only its own control changes it.
    OwnControl(String),
    /// The key can't hold the value.
    CantHold(String, String),
    /// desktop.json couldn't be written.
    NotKept(String),
}

impl std::fmt::Display for Refused {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // As Electron's main words them: for the log, which the window says in its own words.
        match self {
            Refused::NoSuchKey(key) => write!(formatter, "Althar has no preference {key}."),
            Refused::OwnControl(key) => {
                write!(formatter, "Althar changes {key} only from its own control.")
            }
            Refused::CantHold(key, value) => write!(formatter, "Althar's {key} can't be {value}."),
            Refused::NotKept(why) => formatter.write_str(why),
        }
    }
}

/// The app's own preferences, as desktop.json keeps them: what a file that can't be read gives. A file that is there
/// but can't be read keeps usage data, crash reports and the command line off, and is written again so: the person may
/// have turned them off, and nothing else in it can be read back.
pub fn read_app_preferences(profile: &Path) -> AppPreferences {
    let (kept, damaged) = file::read_file(profile);
    let read = AppPreferences::from_kept(&kept);
    if !damaged {
        return read;
    }
    for key in ["usageData", "crashReports", "commandLine"] {
        if file::write(profile, key, Json::Bool(false)).is_err() {
            break;
        }
    }
    AppPreferences {
        usage_data: false,
        crash_reports: false,
        command_line: false,
        ..read
    }
}

/// Keeps one of the app's preferences, refusing a value its key can't hold.
pub fn write_app_preference(profile: &Path, key: &str, value: &Value) -> Result<(), Refused> {
    if !holds(key, value) {
        return Err(Refused::CantHold(key.to_owned(), value.to_string()));
    }
    file::write_value(profile, key, value).map_err(|error| Refused::NotKept(error.to_string()))
}

/// Milliseconds since the epoch, as JavaScript's `Date.now()`.
pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_millis() as u64)
        .unwrap_or_default()
}

/// The preferences as this launch holds them.
pub struct Preferences {
    profile: Arc<dyn Fn() -> PathBuf + Send + Sync>,
    state: Mutex<Held>,
    /// Whether usage data may go now, and which choice it went by.
    usage: Arc<Consent>,
    /// Whether crash reports may go now, and which choice they went by.
    crashes: Arc<Consent>,
    homes_experimental: ClaimOnce,
    /// Whether the person asked every tool here to send nothing (`DO_NOT_TRACK`).
    do_not_track: bool,
}

struct Held {
    now: AppPreferences,
    /// When the person last changed usage data's switch: nothing that happened before then goes.
    usage_since: u64,
}

impl Preferences {
    /// Reads them from the profile, as the app starts: a few bytes, before the runtime or a window needs them.
    pub fn read(profile: impl Fn() -> PathBuf + Send + Sync + 'static) -> Arc<Preferences> {
        let now = read_app_preferences(&profile());
        Arc::new(Preferences {
            profile: Arc::new(profile),
            state: Mutex::new(Held {
                now,
                usage_since: 0,
            }),
            usage: Arc::new(Consent::default()),
            crashes: Arc::new(Consent::default()),
            homes_experimental: ClaimOnce::default(),
            do_not_track: do_not_track(&|name| std::env::var(name).ok()),
        })
    }

    fn held(&self) -> std::sync::MutexGuard<'_, Held> {
        self.state.lock().unwrap_or_else(|held| held.into_inner())
    }

    pub fn profile(&self) -> PathBuf {
        (self.profile)()
    }

    /// The preferences as they stand.
    pub fn now(&self) -> AppPreferences {
        self.held().now.clone()
    }

    /// Changes some here, as a choice kept elsewhere already is, or is being.
    pub fn hold(&self, change: impl FnOnce(&mut AppPreferences)) {
        change(&mut self.held().now);
    }

    /// Changes one as Settings asks: kept, then the preferences as they stand once it is, for the app to act on. A key
    /// Althar doesn't have, one only its own control changes, or a value the key can't hold is refused. Usage data and
    /// crash reports pause before anything is written, and go on as the kept choice says.
    pub fn set(&self, key: &str, value: Value) -> Result<AppPreferences, Refused> {
        if !is_key(key) {
            return Err(Refused::NoSuchKey(key.to_owned()));
        }
        if OWN_CONTROL.contains(&key) {
            return Err(Refused::OwnControl(key.to_owned()));
        }
        let changing_usage = key == "usageData" && value.is_boolean();
        let mut pausing = if changing_usage {
            Some(self.usage.changing())
        } else if key == "crashReports" && value.is_boolean() {
            Some(self.crashes.changing())
        } else {
            None
        };
        let kept = write_app_preference(&self.profile(), key, &value);
        let result = kept.map(|()| {
            let mut held = self.held();
            // Merged into the preferences as they stand once it is kept, so changes made together each stay.
            if let Some(next) = held.now.with(key, value) {
                held.now = next;
            }
            held.now.clone()
        });
        if changing_usage {
            self.held().usage_since = now_ms();
        }
        if let Some(pausing) = pausing.as_mut() {
            pausing.finish();
        }
        result
    }

    /// Keeps one the app changes itself, as quitting keeps the close choice: kept, and held.
    pub fn keep(&self, key: &str, value: Value) -> Result<(), Refused> {
        write_app_preference(&self.profile(), key, &value)?;
        let mut held = self.held();
        if let Some(next) = held.now.with(key, value) {
            held.now = next;
        }
        Ok(())
    }

    /// Workspaces are still experimental, said once for the profile, claimed here so windows asking together never both
    /// say it: true for the one ask that says it.
    pub fn claim_homes_experimental(&self) -> bool {
        self.homes_experimental.claim(
            || self.now().homes_experimental_said,
            || {
                if self
                    .keep("homesExperimentalSaid", Value::Bool(true))
                    .is_err()
                {
                    // Not kept: said again next launch, which is no harm.
                }
            },
        )
    }

    /// Whether usage data may go now: the switch on, not paused by a change, and no `DO_NOT_TRACK`.
    pub fn usage_allowed(&self) -> bool {
        self.usage
            .allowed(self.now().usage_data && !self.do_not_track)
    }

    /// Changes as usage data's switch changes, so what was asked before it never goes after.
    pub fn usage_generation(&self) -> u64 {
        self.usage.generation()
    }

    /// When the person last changed usage data's switch, in milliseconds since the epoch.
    pub fn usage_since(&self) -> u64 {
        self.held().usage_since
    }

    /// Whether crash reports may go now.
    pub fn crashes_allowed(&self) -> bool {
        self.crashes
            .allowed(self.now().crash_reports && !self.do_not_track)
    }

    pub fn crashes_generation(&self) -> u64 {
        self.crashes.generation()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn profile() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path().join("profile");
        (dir, profile)
    }

    #[test]
    fn start_as_electrons_main_starts_them() {
        let starts = AppPreferences::default();
        assert!(starts.keep_awake && !starts.awake_on_battery);
        assert!(
            starts.notify_calls && starts.notify_ready && starts.notify_stopped && starts.badge
        );
        assert_eq!(
            (
                starts.sound.clone(),
                starts.last_sound.clone(),
                starts.editor.clone()
            ),
            (None, None, None)
        );
        assert!(
            starts.show_load && starts.usage_data && starts.crash_reports && starts.command_line
        );
        assert_eq!(starts.appearance, Appearance::Light);
        assert_eq!(starts.accent, AccentSource::Althar);
        assert_eq!(starts.language, "system");
        assert!(!starts.open_at_login && !starts.keep_working_on_close && !starts.in_tray_said);
        assert_eq!(starts.browser_links, LinksOpen::Local);
        assert_eq!(starts.browser_cookies, CookieKeep::Task);
        assert_eq!(starts.task_folders, None);
        assert!(starts.task_folders_earlier.is_empty());
        // Every key, as the window reads them.
        let all = serde_json::to_value(&starts).unwrap();
        assert_eq!(all.as_object().unwrap().len(), 24);
        assert!(keys().all(|key| all.get(key).is_some()));
    }

    #[test]
    fn hold_what_each_key_holds_and_nothing_else() {
        assert!(holds("taskFolders", &json!("/home/a/Althar")));
        assert!(holds("taskFolders", &json!("D:\\Work")));
        assert!(holds("taskFolders", &json!("\\\\server\\share")));
        assert!(holds("taskFolders", &Value::Null));
        assert!(!holds("taskFolders", &json!("relative/place")));
        assert!(holds(
            "taskFoldersEarlier",
            &json!(["/a", "/b", "/c", "/d", "/e"])
        ));
        assert!(!holds(
            "taskFoldersEarlier",
            &json!(["/a", "/b", "/c", "/d", "/e", "/f"])
        ));
        assert!(holds("accent", &json!("system")) && !holds("accent", &json!("blue")));
        assert!(holds("appearance", &json!("dark")) && !holds("appearance", &json!("sepia")));
        assert!(holds("sound", &json!("Glass")) && holds("sound", &json!("default")));
        assert!(!holds("sound", &json!("../evil")) && !holds("sound", &json!("1st")));
        assert!(holds("editor", &json!("vs-code")) && !holds("editor", &json!("VS Code")));
        assert!(holds("language", &json!("en")) && holds("language", &json!("pseudo")));
        assert!(!holds("language", &json!("xx")));
        assert!(
            holds("browserCookies", &json!("site")) && !holds("browserCookies", &json!("forever"))
        );
        assert!(!holds("keepAwake", &json!("yes")));
        assert!(!holds("nothing", &json!(true)));
    }

    #[test]
    fn read_each_as_kept_and_where_it_starts_where_what_is_kept_isnt_one_it_holds() {
        let (_dir, profile) = profile();
        file::write_value(&profile, "keepAwake", &json!(false)).unwrap();
        file::write_value(&profile, "appearance", &json!("sepia")).unwrap();
        file::write_value(&profile, "sound", &json!("Ping")).unwrap();
        let read = read_app_preferences(&profile);
        assert!(!read.keep_awake);
        assert_eq!(read.appearance, Appearance::Light);
        assert_eq!(read.sound.as_deref(), Some("Ping"));
    }

    #[test]
    fn keep_a_change_beside_whatever_else_the_file_holds_and_refuse_what_a_key_cant_hold() {
        let (_dir, profile) = profile();
        file::write_value(&profile, "icon", &json!("ink")).unwrap();
        let where_ = profile.clone();
        let held = Preferences::read(move || where_.clone());
        let now = held.set("notifyReady", json!(false)).unwrap();
        assert!(!now.notify_ready);
        assert_eq!(file::read(&profile).value("icon"), json!("ink"));
        assert_eq!(file::read(&profile).value("notifyReady"), json!(false));
        assert_eq!(
            held.set("nothing", json!(1)),
            Err(Refused::NoSuchKey("nothing".into()))
        );
        assert_eq!(
            held.set("taskFolders", json!("/x")),
            Err(Refused::OwnControl("taskFolders".into()))
        );
        assert!(matches!(
            held.set("badge", json!("yes")),
            Err(Refused::CantHold(..))
        ));
        // Read again, as the next launch reads them.
        let where_ = profile.clone();
        assert!(!Preferences::read(move || where_.clone()).now().notify_ready);
    }

    #[test]
    fn keep_usage_data_crash_reports_and_the_command_line_off_where_the_file_cant_be_read() {
        let (_dir, profile) = profile();
        std::fs::create_dir_all(&profile).unwrap();
        std::fs::write(file::file_in(&profile), "{ damaged").unwrap();
        let read = read_app_preferences(&profile);
        assert!(!read.usage_data && !read.crash_reports && !read.command_line);
        let kept = file::read(&profile);
        assert_eq!(kept.value("usageData"), json!(false));
        assert_eq!(kept.value("crashReports"), json!(false));
        assert_eq!(kept.value("commandLine"), json!(false));
    }

    #[test]
    fn let_the_command_line_in_where_the_person_never_said_and_keep_it_out_where_they_turned_it_off()
     {
        let (_dir, profile) = profile();
        assert!(read_app_preferences(&profile).command_line);
        file::write_value(&profile, "commandLine", &json!(false)).unwrap();
        assert!(!read_app_preferences(&profile).command_line);
    }

    #[test]
    fn say_workspaces_are_experimental_once_for_the_profile() {
        let (_dir, profile) = profile();
        let where_ = profile.clone();
        let held = Preferences::read(move || where_.clone());
        assert!(held.claim_homes_experimental());
        assert!(!held.claim_homes_experimental());
        let where_ = profile.clone();
        assert!(!Preferences::read(move || where_.clone()).claim_homes_experimental());
    }

    #[test]
    fn pause_usage_data_as_its_switch_changes_and_go_on_as_the_kept_choice_says() {
        let (_dir, profile) = profile();
        let where_ = profile.clone();
        let held = Preferences::read(move || where_.clone());
        let before = held.usage_generation();
        if held.do_not_track {
            return;
        }
        assert!(held.usage_allowed());
        held.set("usageData", json!(false)).unwrap();
        assert!(!held.usage_allowed());
        assert!(held.usage_generation() > before);
        assert!(held.usage_since() > 0);
        held.set("usageData", json!(true)).unwrap();
        assert!(held.usage_allowed());
    }
}
