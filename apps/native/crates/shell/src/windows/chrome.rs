//! What the desktop says of the window's dress, read for every window and followed where the desktop signals a change
//! (apps/desktop/src/main/windows/desktopChrome.ts, ADR-098). Every read is read-only, short and safe where there is no
//! desktop at all: the environment; the Settings portal through `gdbus`, which a Flatpak reaches too (GNOME's button
//! layout and GTK theme, the accent), followed through its `SettingChanged`, with `gsettings` for the layout where the
//! portal doesn't give it; each other desktop's button layout where it keeps it (Cinnamon's and MATE's in `gsettings`;
//! KWin's, Xfwm4's, Openbox's, labwc's, Wayfire's and COSMIC's in their files, read as text through the XDG cascade);
//! KDE's decoration and colours from its files; GNOME Shell's version from its D-Bus property; and on X11 the window
//! manager's own name and whether it moves windows, from `xprop`. No desktop program is ever run ([`Probe`] names the
//! only three that are): `plasmashell`, `kreadconfig6` and their kind are GUI programs that abort without a display, and
//! `kreadconfig6` opens a dialog where it can't write its own config. What can't be read is unknown, and the desktop's
//! default stands.
//!
//! The layout's reads are local and quick, and the first window of a first launch waits for them (within
//! [`FIRST_CHROME_WAIT`]). After that it opens on what they said last time, kept in the profile with what the slow reads
//! found (the version, the window manager's name, KDE's decoration), and what they say now follows: a portal that is slow
//! to start, or not there, never holds the window. On X11 it waits for `xprop`'s word on the window manager all the same,
//! as the window's frame hangs on it and can't change once open.
//!
//! The TypeScript's promises are threads here: each read runs on a thread of its own and tells [`FollowedChrome`] through
//! one lock and a condition variable, which [`FollowedChrome::first`] waits on.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{self, BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::desktop::{
    ButtonLayout, DesktopChrome, DesktopFacts, Env, Family, Ini, LayoutSource, MoreFacts, Rgb,
    Session, cosmic_layout, decide_for, default_layout, facts_from_env, kde_facts,
    kwin_double_click_maximizes, kwin_layout, layout_source, parse_gnome_layout,
    parse_gsettings_double_click, parse_ini, parse_labwc_layout, parse_openbox_layout,
    parse_portal_accent, parse_quoted, parse_shell_version, parse_theme_name,
    parse_xfwm_double_click, parse_xfwm_layout, parse_xprop_moves, parse_xprop_name,
    parse_xprop_older_wm, parse_xprop_window, wayfire_layout, with_facts, wm_from_name,
};
use super::scheme::{is_setting_change, restart_after};

/// The only programs these reads run: `gdbus`, `xprop` and `gsettings`, command-line tools that open no window and need
/// no display (`gsettings` reads dconf's database: Cinnamon's and MATE's layouts, and GNOME's only where the portal
/// doesn't give it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Probe {
    /// `gdbus`: the portal and GNOME Shell's D-Bus properties.
    Gdbus,
    /// `xprop`: the X11 window manager.
    Xprop,
    /// `gsettings`: dconf's database.
    Gsettings,
}

impl Probe {
    /// The program's name.
    pub fn name(self) -> &'static str {
        match self {
            Probe::Gdbus => "gdbus",
            Probe::Xprop => "xprop",
            Probe::Gsettings => "gsettings",
        }
    }
}

/// Every probe: the only programs these reads run.
pub const PROBES: [Probe; 3] = [Probe::Gdbus, Probe::Xprop, Probe::Gsettings];

/// How long a probe may take before it counts as unknown.
pub const PROBE_TIMEOUT: Duration = Duration::from_millis(2000);

/// How long the first window waits for the desktop's first word: the portal answers in a blink, or not at all.
pub const FIRST_CHROME_WAIT: Duration = Duration::from_millis(1500);

/// How long the first window waits on X11 for `xprop`'s word on the window manager, whatever it was told to wait for the
/// rest: the frame hangs on it and can't change once the window is open. Its two stages, each killed at
/// [`PROBE_TIMEOUT`], and a little more.
pub const FIRST_X11_WAIT: Duration =
    Duration::from_millis(2 * PROBE_TIMEOUT.as_millis() as u64 + 500);

/// The cache's file in the profile.
pub const CHROME_CACHE: &str = "window-chrome.json";

/// What the slow reads found, kept for the next start.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundFacts {
    /// The window manager's name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wm: Option<String>,
    /// GNOME Shell's major version.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gnome_version: Option<u32>,
    /// KWin's decoration plugin.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kde_decoration: Option<String>,
    /// KDE's colour scheme.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kde_color_scheme: Option<String>,
    /// Whether the X11 window manager moves a frameless window.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wm_moves: Option<bool>,
}

/// The layouts, accent and theme the quick reads said, which the next start's first window opens on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeptLook {
    /// Each layout by the place it is kept (`gnome`, `kwin`, …).
    pub layouts: BTreeMap<String, ButtonLayout>,
    /// The accent, or none.
    pub accent: Option<Rgb>,
    /// The GTK theme.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gtk_theme: Option<String>,
}

/// What the slow reads found, and what the window last opened on, kept for the next start, for the same desktop only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedFacts {
    /// Which desktop this is for ([`desktop_key`]).
    pub desktop: String,
    /// What the slow reads found.
    pub facts: FoundFacts,
    /// What the quick reads said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub look: Option<KeptLook>,
}

/// Where what was found is kept from one start to the next.
pub trait ChromeCache: Send + Sync {
    /// What was kept, as written; nothing where there is none or it can't be read. What it holds is checked by the reader.
    fn read(&self) -> Option<Value>;
    /// Keeps `cached`.
    fn write(&self, cached: &CachedFacts) -> io::Result<()>;
}

/// Ends a watch or a listening.
pub type Stop = Box<dyn FnOnce() + Send>;

/// What the desktop is read through: the system's ([`system_sources`]), or a test's.
pub trait ChromeSources: Send + Sync {
    /// The system: `linux`, `darwin` or `win32`.
    fn platform(&self) -> &str;
    /// A variable of the environment, where it is set.
    fn env(&self, name: &str) -> Option<String>;
    /// The person's home folder, for the config files where `XDG_CONFIG_HOME` isn't set.
    fn home(&self) -> String;
    /// A file's text; fails where it can't be read.
    fn read_text(&self, path: &str) -> io::Result<String>;
    /// What a probe prints; fails where it can't be run, fails, or takes longer than `timeout`.
    #[allow(clippy::result_unit_err)] // a probe that failed is unknown, whatever the reason
    fn run(&self, probe: Probe, args: &[&str], timeout: Duration) -> Result<String, ()>;
    /// Follows one of the Settings portal's settings: calls `on_change` with the text gdbus printed for each value it
    /// learns, or with an empty text where the portal has none (or there is no portal). The returned function stops it.
    fn watch_portal(
        &self,
        namespace: &str,
        key: &str,
        on_change: Box<dyn Fn(String) + Send>,
    ) -> Stop;
    /// The accent off Linux, as the system gives it; none where it has none.
    fn system_accent(&self) -> Option<Rgb> {
        None
    }
    /// Listens for the accent's changes off Linux; none where it can't be.
    fn on_system_accent(&self, _listener: Box<dyn Fn() + Send>) -> Option<Stop> {
        None
    }
    /// What the slow reads found last time, and keeping what they found now; none, nothing is kept.
    fn cache(&self) -> Option<&dyn ChromeCache> {
        None
    }
}

/// All that is known of the desktop now.
#[derive(Clone, Debug, PartialEq)]
pub struct DesktopLook {
    /// The facts.
    pub facts: DesktopFacts,
    /// Each desktop's own button layout, by where it is kept, where it was read: GNOME's through the portal, KWin's from
    /// kwinrc, …
    pub layouts: HashMap<LayoutSource, ButtonLayout>,
    /// The accent.
    pub accent: Option<Rgb>,
}

/// Ends a [`FollowedChrome::follow`].
pub type Unfollow = Box<dyn FnOnce() + Send>;

/// What the window is told: the decision for a window framed or not, and the buttons in the order and on the side the
/// desktop says: its own setting where it was read, else its default.
pub fn chrome_of(look: &DesktopLook, framed: bool) -> DesktopChrome {
    let decision = decide_for(&look.facts, framed);
    let layout = layout_source(&look.facts)
        .and_then(|source| look.layouts.get(&source).cloned())
        .unwrap_or_else(|| default_layout(look.facts.family));
    DesktopChrome {
        decision,
        family: look.facts.family,
        layout,
        accent: look.accent,
    }
}

fn named<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(name)) => name,
        _ => String::new(),
    }
}

/// Which desktop the cache is for: what the environment named it, so another session's findings are never taken for this
/// one's.
pub fn desktop_key(facts: &DesktopFacts, env: Env) -> String {
    [
        facts.platform.clone(),
        named(&facts.session),
        named(&facts.family),
        env("XDG_CURRENT_DESKTOP").unwrap_or_default(),
        env("DESKTOP_SESSION").unwrap_or_default(),
    ]
    .join("|")
}

/// `dir/name` as POSIX's `join` makes it: segments squeezed, `.` and `..` resolved.
fn posix_join(dir: &str, name: &str) -> String {
    let joined = format!("{dir}/{name}");
    let absolute = joined.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in joined.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|last| *last != "..") {
                    parts.pop();
                } else if !absolute {
                    parts.push("..");
                }
            }
            other => parts.push(other),
        }
    }
    let path = parts.join("/");
    if absolute { format!("/{path}") } else { path }
}

/// The XDG cascade for one of a desktop's files (KDE's, Xfce's, Openbox's…): the person's own (`XDG_CONFIG_HOME`, else
/// `~/.config`) first, then each of `XDG_CONFIG_DIRS` (else `/etc/xdg`). Linux paths, joined as POSIX's wherever this runs.
pub fn config_cascade(name: &str, env: Env, home: &str) -> Vec<String> {
    let own = match env("XDG_CONFIG_HOME") {
        Some(dir) if !dir.is_empty() => dir,
        _ => posix_join(home, ".config"),
    };
    let dirs = env("XDG_CONFIG_DIRS").unwrap_or_default();
    let mut system: Vec<String> = dirs
        .split(':')
        .filter(|dir| dir.starts_with('/'))
        .map(str::to_string)
        .collect();
    if system.is_empty() {
        system.push("/etc/xdg".to_string());
    }
    std::iter::once(own)
        .chain(system)
        .map(|dir| posix_join(&dir, name))
        .collect()
}

/// Each place a desktop keeps its button layout, by the name the cache keeps it under.
const LAYOUT_SOURCES: [(&str, LayoutSource); 9] = [
    ("gnome", LayoutSource::Gnome),
    ("kwin", LayoutSource::Kwin),
    ("cinnamon", LayoutSource::Cinnamon),
    ("marco", LayoutSource::Marco),
    ("xfwm4", LayoutSource::Xfwm4),
    ("openbox", LayoutSource::Openbox),
    ("labwc", LayoutSource::Labwc),
    ("wayfire", LayoutSource::Wayfire),
    ("cosmic", LayoutSource::Cosmic),
];

fn source_name(source: LayoutSource) -> &'static str {
    LAYOUT_SOURCES
        .iter()
        .find(|(_, one)| *one == source)
        .map_or("", |(name, _)| name)
}

fn source_named(name: &str) -> Option<LayoutSource> {
    LAYOUT_SOURCES
        .iter()
        .find(|(one, _)| *one == name)
        .map(|(_, source)| *source)
}

/// A name as the cache may hold one: letters, digits and the usual punctuation, at most 80.
fn is_text(value: &str) -> bool {
    (1..=80).contains(&value.chars().count())
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ' ' | '.' | '+' | '@' | '-'))
}

/// A string field that may be missing, but is a name where it is there.
fn text_field(object: &serde_json::Map<String, Value>, key: &str) -> Result<Option<String>, ()> {
    match object.get(key) {
        None => Ok(None),
        Some(Value::String(text)) if is_text(text) => Ok(Some(text.clone())),
        Some(_) => Err(()),
    }
}

fn channel(value: Option<&Value>) -> Option<u8> {
    let number = value?.as_f64()?;
    (number.fract() == 0.0 && (0.0..=255.0).contains(&number)).then_some(number as u8)
}

/// A kept look: each layout by a place layouts are kept, an accent, and a theme's name.
fn kept_look(value: &Value) -> Result<KeptLook, ()> {
    let object = value.as_object().ok_or(())?;
    let mut layouts = BTreeMap::new();
    for (source, layout) in object.get("layouts").and_then(Value::as_object).ok_or(())? {
        source_named(source).ok_or(())?;
        let layout: ButtonLayout = serde_json::from_value(layout.clone()).map_err(|_| ())?;
        layouts.insert(source.clone(), layout);
    }
    let accent = match object.get("accent").ok_or(())? {
        Value::Null => None,
        other => {
            let object = other.as_object().ok_or(())?;
            Some(Rgb {
                r: channel(object.get("r")).ok_or(())?,
                g: channel(object.get("g")).ok_or(())?,
                b: channel(object.get("b")).ok_or(())?,
            })
        }
    };
    Ok(KeptLook {
        layouts,
        accent,
        gtk_theme: text_field(object, "gtkTheme")?,
    })
}

/// What was kept, where it is for this desktop and every field of it is what it should be.
fn cached_for(value: &Value, desktop: &str) -> Option<CachedFacts> {
    let object = value.as_object()?;
    if object.get("desktop")?.as_str()? != desktop {
        return None;
    }
    let facts = object.get("facts")?.as_object()?;
    let gnome_version = match facts.get("gnomeVersion") {
        None => None,
        Some(number) => {
            let number = number.as_f64()?;
            if number.fract() != 0.0 {
                return None;
            }
            Some(u32::try_from(number as i64).ok()?)
        }
    };
    let wm_moves = match facts.get("wmMoves") {
        None => None,
        Some(Value::Bool(moves)) => Some(*moves),
        Some(_) => return None,
    };
    let look = match object.get("look") {
        None => None,
        Some(look) => Some(kept_look(look).ok()?),
    };
    Some(CachedFacts {
        desktop: desktop.to_string(),
        facts: FoundFacts {
            wm: text_field(facts, "wm").ok()?,
            gnome_version,
            kde_decoration: text_field(facts, "kdeDecoration").ok()?,
            kde_color_scheme: text_field(facts, "kdeColorScheme").ok()?,
            wm_moves,
        },
        look,
    })
}

fn more_of(found: &FoundFacts) -> MoreFacts {
    MoreFacts {
        wm: found.wm.clone(),
        gnome_version: found.gnome_version,
        kde_decoration: found.kde_decoration.clone(),
        kde_color_scheme: found.kde_color_scheme.clone(),
        wm_moves: found.wm_moves,
        ..MoreFacts::default()
    }
}

const SHELL: [&str; 6] = [
    "call",
    "--session",
    "--dest",
    "org.gnome.Shell",
    "--object-path",
    "/org/gnome/Shell",
];

const XFWM_FILE: &str = "xfce4/xfconf/xfce-perchannel-xml/xfwm4.xml";

type Listener = Arc<dyn Fn(&DesktopLook) + Send + Sync>;

struct State {
    look: DesktopLook,
    listeners: Vec<(u64, Listener)>,
    next_listener: u64,
    stops: Vec<Stop>,
    stopped: bool,
    /// What the first window waits for: the cache, and the portal's first word on each setting it is asked.
    waiting: HashSet<String>,
    /// What has been said of now, by the portal or a file, which what was kept never takes back.
    said: HashSet<String>,
    /// Whether the cache held what the window last opened on: the first window opens on it.
    opens_on_kept: bool,
    started: HashSet<LayoutSource>,
    clicks: HashMap<LayoutSource, bool>,
    found: FoundFacts,
}

impl State {
    /// The facts with the double-click of the window manager now known, and nothing of another's.
    fn with_click(&self, facts: &DesktopFacts) -> DesktopFacts {
        let mut next = facts.clone();
        next.double_click_maximizes =
            layout_source(facts).and_then(|source| self.clicks.get(&source).copied());
        next
    }

    fn set_layout(&mut self, source: LayoutSource, layout: ButtonLayout) {
        self.look.layouts.insert(source, layout);
    }

    fn learn(&mut self, more: &MoreFacts) {
        self.look.facts = with_facts(&self.look.facts, more);
    }
}

struct Shared {
    sources: Arc<dyn ChromeSources>,
    base: DesktopFacts,
    desktop: String,
    linux: bool,
    state: Mutex<State>,
    changed: Condvar,
    texts: Mutex<HashMap<String, Vec<String>>>,
}

fn relock<'a, T>(
    result: Result<MutexGuard<'a, T>, PoisonError<MutexGuard<'a, T>>>,
) -> MutexGuard<'a, T> {
    result.unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        relock(self.state.lock())
    }

    /// Changes the state, and tells each listener where the look changed (never once stopped).
    fn apply<R>(&self, change: impl FnOnce(&mut State) -> R) -> R {
        let (result, heard) = {
            let mut state = self.lock();
            let was = state.look.clone();
            let result = change(&mut state);
            let heard = if state.stopped {
                state.look = was;
                None
            } else if state.look != was {
                let listeners: Vec<Listener> =
                    state.listeners.iter().map(|(_, one)| one.clone()).collect();
                Some((state.look.clone(), listeners))
            } else {
                None
            };
            (result, heard)
        };
        self.changed.notify_all();
        if let Some((look, listeners)) = heard {
            for listener in listeners {
                listener(&look);
            }
        }
        result
    }

    fn settle(&self, what: &str) {
        self.lock().waiting.remove(what);
        self.changed.notify_all();
    }

    /// Waits until `ready`; false where it was stopped first.
    fn wait_for(&self, ready: impl Fn(&State) -> bool) -> bool {
        let mut state = self.lock();
        loop {
            if state.stopped {
                return false;
            }
            if ready(&state) {
                return true;
            }
            state = relock(self.changed.wait(state));
        }
    }

    fn probe(&self, probe: Probe, args: &[&str]) -> Option<String> {
        self.sources.run(probe, args, PROBE_TIMEOUT).ok()
    }

    /// A `button-layout` key in GNOME's form, from gsettings, which prints a string quoted (`'appmenu:close'`): anything
    /// else isn't its answer.
    fn gsettings_layout(&self, schema: &str) -> Option<ButtonLayout> {
        let out = self.probe(Probe::Gsettings, &["get", schema, "button-layout"])?;
        parse_quoted(&out)?;
        parse_gnome_layout(&out)
    }

    fn gsettings_double_click(&self, schema: &str) -> Option<bool> {
        let out = self.probe(
            Probe::Gsettings,
            &["get", schema, "action-double-click-titlebar"],
        )?;
        parse_gsettings_double_click(&out)
    }

    /// Each file of a desktop's through the XDG cascade, read once however many reads want it: the texts found, the
    /// person's first.
    fn cascade_texts(&self, name: &str) -> Vec<String> {
        if let Some(read) = relock(self.texts.lock()).get(name) {
            return read.clone();
        }
        let env = |key: &str| self.sources.env(key);
        let read: Vec<String> = config_cascade(name, &env, &self.sources.home())
            .iter()
            .filter_map(|path| self.sources.read_text(path).ok())
            .collect();
        relock(self.texts.lock()).insert(name.to_string(), read.clone());
        read
    }

    fn cascade_inis(&self, name: &str) -> Vec<Ini> {
        self.cascade_texts(name)
            .iter()
            .map(|text| parse_ini(text))
            .collect()
    }

    /// The first of the files, in order, whose text says what is asked.
    fn first_in<T>(&self, names: &[&str], parse: impl Fn(&str) -> Option<T>) -> Option<T> {
        names
            .iter()
            .flat_map(|name| self.cascade_texts(name))
            .find_map(|text| parse(&text))
    }

    fn first_text(&self, name: &str) -> Option<String> {
        self.cascade_texts(name).into_iter().next()
    }

    /// Where each desktop but GNOME keeps its window buttons' layout (GNOME's is the portal's).
    fn read_layout_of(&self, source: LayoutSource) -> Option<ButtonLayout> {
        match source {
            LayoutSource::Gnome => None,
            LayoutSource::Kwin => Some(kwin_layout(&self.cascade_inis("kwinrc"))),
            LayoutSource::Cinnamon => self.gsettings_layout("org.cinnamon.desktop.wm.preferences"),
            LayoutSource::Marco => self.gsettings_layout("org.mate.Marco.general"),
            LayoutSource::Xfwm4 => self.first_in(&[XFWM_FILE], parse_xfwm_layout),
            LayoutSource::Openbox => {
                let own = match self.base.family {
                    Family::Lxde => Some("openbox/lxde-rc.xml"),
                    Family::Lxqt => Some("openbox/lxqt-rc.xml"),
                    _ => None,
                };
                let names: Vec<&str> = own.into_iter().chain(["openbox/rc.xml"]).collect();
                self.first_in(&names, parse_openbox_layout)
            }
            LayoutSource::Labwc => self.first_in(&["labwc/rc.xml"], parse_labwc_layout),
            LayoutSource::Wayfire => wayfire_layout(&self.cascade_inis("wayfire.ini")),
            LayoutSource::Cosmic => {
                let minimize = self.first_text("cosmic/com.system76.CosmicTk/v1/show_minimize");
                let maximize = self.first_text("cosmic/com.system76.CosmicTk/v1/show_maximize");
                cosmic_layout(minimize.as_deref(), maximize.as_deref())
            }
        }
    }

    /// Whether a double-click on the title bar maximizes, where the window manager keeps it beside its layout. GNOME's key
    /// is the one Chromium itself follows, so it is never against it; the others are their window manager's own.
    fn read_click_of(&self, source: LayoutSource) -> Option<bool> {
        match source {
            LayoutSource::Kwin => Some(kwin_double_click_maximizes(&self.cascade_inis("kwinrc"))),
            LayoutSource::Xfwm4 => self.first_in(&[XFWM_FILE], parse_xfwm_double_click),
            LayoutSource::Marco => self.gsettings_double_click("org.mate.Marco.general"),
            LayoutSource::Cinnamon => {
                self.gsettings_double_click("org.cinnamon.desktop.wm.preferences")
            }
            _ => None,
        }
    }

    /// The layout of the desktop as now known, read once per place, the first window waiting for it; called again as the
    /// window manager comes to be known (from the cache, or from X11), since that may say it is kept elsewhere.
    fn read_layout(self: &Arc<Self>, facts: &DesktopFacts) {
        let Some(source) = layout_source(facts) else {
            return;
        };
        if source == LayoutSource::Gnome {
            return;
        }
        let has_click = matches!(
            source,
            LayoutSource::Kwin | LayoutSource::Xfwm4 | LayoutSource::Marco | LayoutSource::Cinnamon
        );
        let what = format!("layout:{}", source_name(source));
        let click = format!("click:{}", source_name(source));
        {
            let mut state = self.lock();
            if !state.started.insert(source) {
                return;
            }
            state.waiting.insert(what.clone());
            if has_click {
                state.waiting.insert(click.clone());
            }
        }
        let shared = self.clone();
        thread::spawn(move || {
            let layout = shared.read_layout_of(source);
            shared.apply(|state| {
                state.said.insert(what.clone());
                if let Some(layout) = layout {
                    state.set_layout(source, layout);
                }
            });
            shared.settle(&what);
        });
        if has_click {
            let shared = self.clone();
            thread::spawn(move || {
                let maximizes = shared.read_click_of(source);
                shared.apply(|state| {
                    if let Some(maximizes) = maximizes {
                        state.clicks.insert(source, maximizes);
                    }
                    state.look.facts = state.with_click(&state.look.facts);
                });
                shared.settle(&click);
            });
        }
    }

    /// One of the portal's settings followed, the first window waiting for its first word. `used` hears what the text said
    /// (`None` where the portal has none).
    fn portal(
        self: &Arc<Self>,
        name: &'static str,
        namespace: &str,
        key: &str,
        used: impl Fn(&mut State, Option<&str>) + Send + 'static,
    ) {
        let shared = self.clone();
        let first = AtomicBool::new(true);
        let stop = self.sources.watch_portal(
            namespace,
            key,
            Box::new(move |text| {
                shared.apply(|state| {
                    state.said.insert(name.to_string());
                    used(state, (!text.is_empty()).then_some(text.as_str()));
                });
                if first.swap(false, Ordering::SeqCst) {
                    shared.settle(name);
                }
            }),
        );
        self.add_stop(stop);
    }

    fn add_stop(&self, stop: Stop) {
        let mut state = self.lock();
        if state.stopped {
            drop(state);
            stop();
        } else {
            state.stops.push(stop);
        }
    }

    /// GNOME's button layout, followed through the portal. Where the portal doesn't give it (none running, or one that
    /// doesn't expose the key), it is read once from gsettings, and the first window waits for that too; a change then
    /// shows next launch. Only where the windows take GNOME's key: the other desktops keep theirs elsewhere.
    fn follow_gnome_layout(self: &Arc<Self>) {
        let gnome_key = layout_source(&self.base) == Some(LayoutSource::Gnome);
        let first = AtomicBool::new(true);
        let shared = self.clone();
        let stop = self.sources.watch_portal(
            "org.gnome.desktop.wm.preferences",
            "button-layout",
            Box::new(move |text| {
                let layout = if text.is_empty() {
                    None
                } else {
                    parse_gnome_layout(&text)
                };
                shared.apply(|state| {
                    state.said.insert("layout:gnome".to_string());
                    if let Some(layout) = &layout {
                        state.set_layout(LayoutSource::Gnome, layout.clone());
                    }
                });
                if !first.swap(false, Ordering::SeqCst) {
                    return;
                }
                if layout.is_some() || !gnome_key {
                    return shared.settle("layout");
                }
                let shared = shared.clone();
                thread::spawn(move || {
                    let read = shared.gsettings_layout("org.gnome.desktop.wm.preferences");
                    shared.apply(|state| {
                        // The portal may have spoken since; its word, followed live, wins.
                        if let Some(read) = read
                            && !state.look.layouts.contains_key(&LayoutSource::Gnome)
                        {
                            state.set_layout(LayoutSource::Gnome, read);
                        }
                    });
                    shared.settle("layout");
                });
            }),
        );
        self.add_stop(stop);
    }

    fn read_system_accent(&self) {
        let accent = self.sources.system_accent();
        self.apply(|state| state.look.accent = accent);
    }

    /// The cache, read: what it held for this desktop is taken, where nothing has been said of it yet this time.
    fn take_cache(self: &Arc<Self>) {
        let kept = self
            .sources
            .cache()
            .and_then(ChromeCache::read)
            .and_then(|value| cached_for(&value, &self.desktop));
        self.apply(|state| {
            let Some(kept) = kept else { return };
            let facts = with_facts(&state.look.facts, &more_of(&kept.facts));
            state.look.facts = state.with_click(&facts);
            let Some(look) = kept.look else { return };
            // What was kept, where nothing has been said of it yet this time.
            for (name, layout) in look.layouts {
                let Some(source) = source_named(&name) else {
                    continue;
                };
                if !state.said.contains(&format!("layout:{name}"))
                    && !state.look.layouts.contains_key(&source)
                {
                    state.set_layout(source, layout);
                }
            }
            if !state.said.contains("accent") {
                state.look.accent = look.accent;
            }
            if let Some(theme) = look.gtk_theme
                && !state.said.contains("theme")
            {
                state.learn(&MoreFacts {
                    gtk_theme: Some(theme),
                    ..MoreFacts::default()
                });
            }
            state.opens_on_kept = true;
        });
        if self.linux {
            let facts = self.lock().look.facts.clone();
            self.read_layout(&facts);
        }
        self.settle("cache");
    }

    /// On X11, the window manager's name and whether it moves a frameless window. The first window waits for it, as its
    /// frame hangs on it and can't change once it is open; xprop answers a live display at once. None where xprop couldn't
    /// ask.
    fn probe_x11(&self) -> Option<(Option<String>, Option<bool>)> {
        let checked = self.probe(
            Probe::Xprop,
            &["-root", "-notype", "_NET_SUPPORTING_WM_CHECK"],
        )?;
        let Some(id) = parse_xprop_window(&checked) else {
            // No window manager that says so by EWMH: one from before it, by its marks on the root window, or none.
            let root = self.probe(Probe::Xprop, &["-root", "-notype"])?;
            return Some((None, parse_xprop_older_wm(&root)));
        };
        let (named, supported) = thread::scope(|scope| {
            let named =
                scope.spawn(|| self.probe(Probe::Xprop, &["-id", &id, "-notype", "_NET_WM_NAME"]));
            let supported = self.probe(Probe::Xprop, &["-root", "-notype", "_NET_SUPPORTED"]);
            (named.join().unwrap_or(None), supported)
        });
        let wm = parse_xprop_name(&named.unwrap_or_default()).and_then(|name| wm_from_name(&name));
        Some((wm, parse_xprop_moves(&supported.unwrap_or_default())))
    }

    fn start_x11(self: &Arc<Self>) -> JoinHandle<()> {
        let shared = self.clone();
        thread::spawn(move || {
            let x11 = shared.probe_x11();
            // After the cache, whose word on this window manager it replaces: what was found last time may be another's.
            let cached = shared.wait_for(|state| !state.waiting.contains("cache"));
            if let (Some((wm, moves)), true) = (x11, cached) {
                shared.apply(|state| {
                    if wm.is_some() {
                        state.found.wm.clone_from(&wm);
                    }
                    if moves.is_some() {
                        state.found.wm_moves = moves;
                    }
                    let mut rest = state.look.facts.clone();
                    rest.wm = None;
                    rest.wm_moves = None;
                    rest.family = shared.base.family;
                    let facts = with_facts(
                        &rest,
                        &MoreFacts {
                            wm,
                            wm_moves: moves,
                            ..MoreFacts::default()
                        },
                    );
                    state.look.facts = state.with_click(&facts);
                });
                let facts = shared.lock().look.facts.clone();
                shared.read_layout(&facts);
            }
            shared.settle("x11");
        })
    }
}

/// What follows the desktop's chrome: what is known of it now, and what it says next.
pub struct FollowedChrome {
    shared: Arc<Shared>,
}

/// Starts following what the desktop says of the window's dress, through `sources`. It starts its reads on threads of
/// their own at once; [`FollowedChrome::first`] waits for their first word.
pub fn follow_desktop_chrome(sources: Arc<dyn ChromeSources>) -> FollowedChrome {
    let platform = sources.platform().to_string();
    let linux = platform == "linux";
    let env = |name: &str| sources.env(name);
    let base = facts_from_env(&platform, &env);
    let desktop = desktop_key(&base, &env);
    let mut waiting: HashSet<String> = HashSet::from(["cache".to_string()]);
    if linux {
        waiting.extend(["layout", "theme", "accent"].map(str::to_string));
        if base.session == Session::X11 {
            waiting.insert("x11".to_string());
        }
    }
    let shared = Arc::new(Shared {
        sources: sources.clone(),
        base: base.clone(),
        desktop,
        linux,
        state: Mutex::new(State {
            look: DesktopLook {
                facts: base.clone(),
                layouts: HashMap::new(),
                accent: None,
            },
            listeners: Vec::new(),
            next_listener: 0,
            stops: Vec::new(),
            stopped: false,
            waiting,
            said: HashSet::new(),
            opens_on_kept: false,
            started: HashSet::new(),
            clicks: HashMap::new(),
            found: FoundFacts::default(),
        }),
        changed: Condvar::new(),
        texts: Mutex::new(HashMap::new()),
    });

    if linux {
        shared.read_layout(&base);
        shared.follow_gnome_layout();
        shared.portal(
            "theme",
            "org.gnome.desktop.interface",
            "gtk-theme",
            |state, text| {
                if let Some(theme) = text.and_then(parse_theme_name) {
                    state.learn(&MoreFacts {
                        gtk_theme: Some(theme),
                        ..MoreFacts::default()
                    });
                }
            },
        );
        shared.portal(
            "accent",
            "org.freedesktop.appearance",
            "accent-color",
            |state, text| {
                state.look.accent = text.and_then(parse_portal_accent).flatten();
            },
        );
    } else {
        shared.read_system_accent();
        let again = shared.clone();
        if let Some(stop) = sources.on_system_accent(Box::new(move || again.read_system_accent())) {
            shared.add_stop(stop);
        }
    }

    // The cache, then the slow reads.
    {
        let cache = shared.clone();
        thread::spawn(move || cache.take_cache());
    }
    let mut reads: Vec<JoinHandle<()>> = Vec::new();
    if linux && base.session == Session::X11 {
        reads.push(shared.start_x11());
    }
    if linux && base.family == Family::Gnome {
        let shared = shared.clone();
        reads.push(thread::spawn(move || {
            let mut args: Vec<&str> = SHELL.to_vec();
            args.extend([
                "--method",
                "org.freedesktop.DBus.Properties.Get",
                "org.gnome.Shell",
                "ShellVersion",
            ]);
            if let Some(version) = shared
                .probe(Probe::Gdbus, &args)
                .as_deref()
                .and_then(parse_shell_version)
            {
                shared.lock().found.gnome_version = Some(version);
            }
        }));
    }
    let qt = matches!(base.family, Family::Kde | Family::Lxqt | Family::Deepin)
        || base.wm.as_deref() == Some("kwin");
    if linux && qt {
        let shared = shared.clone();
        reads.push(thread::spawn(move || {
            let found = kde_facts(
                &shared.cascade_inis("kwinrc"),
                &shared.cascade_inis("kdeglobals"),
            );
            let mut state = shared.lock();
            if found.kde_decoration.is_some() {
                state.found.kde_decoration = found.kde_decoration;
            }
            if found.kde_color_scheme.is_some() {
                state.found.kde_color_scheme = found.kde_color_scheme;
            }
        }));
    }
    // Once the cache is read, so a slower read never loses to what it held; then kept for the next start, once everything
    // has had its first word.
    {
        let shared = shared.clone();
        thread::spawn(move || {
            for read in reads {
                let _ = read.join();
            }
            if !shared.wait_for(|state| !state.waiting.contains("cache")) {
                return;
            }
            let found = shared.lock().found.clone();
            shared.apply(|state| state.learn(&more_of(&found)));
            if !shared.linux || !shared.wait_for(|state| state.waiting.is_empty()) {
                return;
            }
            let (kept, found) = {
                let state = shared.lock();
                let layouts = state
                    .look
                    .layouts
                    .iter()
                    .map(|(source, layout)| (source_name(*source).to_string(), layout.clone()))
                    .collect();
                let kept = KeptLook {
                    layouts,
                    accent: state.look.accent,
                    gtk_theme: state.look.facts.gtk_theme.clone(),
                };
                (kept, state.found.clone())
            };
            if let Some(cache) = shared.sources.cache() {
                let _ = cache.write(&CachedFacts {
                    desktop: shared.desktop.clone(),
                    facts: found,
                    look: Some(kept),
                });
            }
        });
    }
    FollowedChrome { shared }
}

impl FollowedChrome {
    /// What is known of the desktop now.
    pub fn current(&self) -> DesktopLook {
        self.shared.lock().look.clone()
    }

    /// Calls `listener` with each change, until the returned function is called.
    pub fn follow(&self, listener: impl Fn(&DesktopLook) + Send + Sync + 'static) -> Unfollow {
        let id = {
            let mut state = self.shared.lock();
            state.next_listener += 1;
            let id = state.next_listener;
            state.listeners.push((id, Arc::new(listener)));
            id
        };
        let shared = self.shared.clone();
        Box::new(move || shared.lock().listeners.retain(|(one, _)| *one != id))
    }

    /// Returns once the cache and the portal have had their first word, or after `within`; on X11, never before `xprop`'s
    /// word on the window manager (within [`FIRST_X11_WAIT`]), which the window's frame hangs on.
    pub fn first(&self, within: Duration) -> DesktopLook {
        let started = Instant::now();
        let cap = within.max(FIRST_X11_WAIT);
        let mut state = self.shared.lock();
        loop {
            // What the window last opened on, once the cache is read: what is said now follows. On X11, never before
            // xprop's word.
            let kept = state.opens_on_kept
                && !state.waiting.contains("cache")
                && !state.waiting.contains("x11");
            let elapsed = started.elapsed();
            // Past `within`, only xprop's word is waited for.
            let late = elapsed >= within;
            if state.waiting.is_empty()
                || kept
                || state.stopped
                || (late && !state.waiting.contains("x11"))
                || elapsed >= cap
            {
                return state.look.clone();
            }
            let until = if late { cap } else { within };
            state = self
                .shared
                .changed
                .wait_timeout(state, until.saturating_sub(elapsed))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Stops following: ends each watch, and forgets every listener.
    pub fn stop(&self) {
        let stops = {
            let mut state = self.shared.lock();
            state.stopped = true;
            state.listeners.clear();
            std::mem::take(&mut state.stops)
        };
        self.shared.changed.notify_all();
        for stop in stops {
            stop();
        }
    }
}

// ---- the system's own sources ---------------------------------------------------------------------------------------

/// What the system's sources are made of.
pub struct SystemOptions {
    /// The system: `linux`, `darwin` or `win32` ([`current_platform`]).
    pub platform: String,
    /// The environment.
    pub env: HashMap<String, String>,
    /// The person's home folder.
    pub home: String,
    /// The profile, where the cache is kept; none, nothing is kept.
    pub profile: Option<PathBuf>,
}

/// The system this runs on, by Node's names for it.
pub fn current_platform() -> &'static str {
    if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(windows) {
        "win32"
    } else {
        "linux"
    }
}

impl SystemOptions {
    /// This process's own system, environment and home, keeping the cache in `profile`.
    pub fn of_process(profile: Option<PathBuf>) -> Self {
        let env: HashMap<String, String> = std::env::vars().collect();
        let home = env
            .get("HOME")
            .or_else(|| env.get("USERPROFILE"))
            .cloned()
            .unwrap_or_default();
        Self {
            platform: current_platform().to_string(),
            env,
            home,
            profile,
        }
    }
}

/// Runs `program`, killed once `timeout` has passed; what it printed where it succeeded.
fn run_command(program: &str, args: &[&str], timeout: Duration) -> Result<String, ()> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| ())?;
    let mut stdout = child.stdout.take().ok_or(())?;
    let reader = thread::spawn(move || {
        let mut out = Vec::new();
        let _ = stdout.read_to_end(&mut out);
        String::from_utf8_lossy(&out).into_owned()
    });
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let out = reader.join().map_err(|_| ())?;
                return if status.success() { Ok(out) } else { Err(()) };
            }
            Ok(None) if started.elapsed() < timeout => thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return Err(());
            }
        }
    }
}

const PORTAL: [&str; 5] = [
    "--session",
    "--dest",
    "org.freedesktop.portal.Desktop",
    "--object-path",
    "/org/freedesktop/portal/desktop",
];

/// What one portal watch knows of its snapshot: a change the monitor reports is newer than the snapshot read after it.
#[derive(Default)]
struct Snapshots {
    heard: bool,
    latest: u64,
    confirmed: bool,
}

struct Watch {
    namespace: String,
    key: String,
    stopped: AtomicBool,
    monitor: Mutex<Option<Child>>,
    snapshots: Mutex<Snapshots>,
    on_change: Mutex<Box<dyn Fn(String) + Send>>,
}

/// Has a program end as the thread that starts it does, which the system sees to: killed outright, Althar stops nothing it
/// started, and a monitor left alone waits on the bus for good.
#[cfg(target_os = "linux")]
fn ends_with_this_thread(command: &mut Command) {
    use std::os::unix::process::CommandExt as _;
    let own = std::process::id();
    // SAFETY: only calls that may be made between fork and exec, and it takes no lock and no memory.
    unsafe {
        command.pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            // Althar went before that was asked: nobody would end it.
            if libc::getppid() as u32 != own {
                libc::_exit(1);
            }
            Ok(())
        });
    }
}

#[cfg(not(target_os = "linux"))]
fn ends_with_this_thread(_: &mut Command) {}

impl Watch {
    fn say(&self, text: String) {
        (relock(self.on_change.lock()))(text);
    }

    /// The snapshot is read once the monitor says it is listening (it prints a line then). A second without word reads it
    /// anyway, for a gdbus that prints nothing, and the monitor's first word reads it again: that one is taken after the
    /// subscription, so it is final, and the answer of an earlier read no longer counts.
    fn snapshot(self: &Arc<Self>, after_subscribing: bool) {
        if self.stopped.load(Ordering::SeqCst) {
            return;
        }
        let mine = {
            let mut snapshots = relock(self.snapshots.lock());
            if snapshots.confirmed {
                return;
            }
            snapshots.confirmed = after_subscribing;
            snapshots.latest += 1;
            snapshots.latest
        };
        let watch = self.clone();
        thread::spawn(move || {
            let mut args: Vec<&str> = vec!["call"];
            args.extend(PORTAL);
            args.extend([
                "--method",
                "org.freedesktop.portal.Settings.ReadOne",
                &watch.namespace,
                &watch.key,
            ]);
            let out = run_command("gdbus", &args, Duration::from_secs(5)).unwrap_or_default();
            let current = {
                let snapshots = relock(watch.snapshots.lock());
                !watch.stopped.load(Ordering::SeqCst)
                    && !snapshots.heard
                    && snapshots.latest == mine
            };
            if current {
                watch.say(out);
            }
        });
    }

    fn lost(&self) {
        let mut snapshots = relock(self.snapshots.lock());
        snapshots.confirmed = false;
        snapshots.heard = false;
    }

    /// `gdbus monitor`, started again after a pause that grows if it ends while anyone follows.
    fn listen(self: &Arc<Self>) {
        let mut failures = 0u32;
        while !self.stopped.load(Ordering::SeqCst) {
            let mut command = Command::new("gdbus");
            command
                .arg("monitor")
                .args(PORTAL)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null());
            ends_with_this_thread(&mut command);
            // No gdbus: the default stands.
            let Ok(mut child) = command.spawn() else {
                return;
            };
            let Some(stdout) = child.stdout.take() else {
                return;
            };
            *relock(self.monitor.lock()) = Some(child);
            if self.stopped.load(Ordering::SeqCst) {
                if let Some(mut child) = relock(self.monitor.lock()).take() {
                    let _ = child.kill();
                    let _ = child.wait();
                }
                return;
            }
            let started = Instant::now();
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                self.snapshot(true);
                if is_setting_change(&line, &self.namespace, &self.key) {
                    // The signal's value is what follows the key.
                    let at =
                        line.find(&format!("'{}'", self.key)).unwrap_or(0) + self.key.len() + 2;
                    relock(self.snapshots.lock()).heard = true;
                    self.say(line.get(at..).unwrap_or_default().to_string());
                }
            }
            if let Some(mut child) = relock(self.monitor.lock()).take() {
                let _ = child.wait();
            }
            if self.stopped.load(Ordering::SeqCst) {
                return;
            }
            // Only a monitor that stayed up a while was a working one: a banner and an exit is a failure, and the pause
            // grows.
            if started.elapsed() > Duration::from_secs(30) {
                failures = 0;
            }
            self.snapshot(false);
            self.lost();
            let until = Instant::now() + restart_after(failures);
            failures += 1;
            while Instant::now() < until && !self.stopped.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

/// Follows one of the Settings portal's settings, which a Flatpak sandbox can reach: `on_change` hears the text gdbus
/// printed for each value it learns, or an empty one where the portal has none, or there is no portal. Needs gdbus (in
/// the Flatpak runtime too); without it nothing but that empty word is said and the caller's default stands.
fn watch_portal_setting(namespace: &str, key: &str, on_change: Box<dyn Fn(String) + Send>) -> Stop {
    let watch = Arc::new(Watch {
        namespace: namespace.to_string(),
        key: key.to_string(),
        stopped: AtomicBool::new(false),
        monitor: Mutex::new(None),
        snapshots: Mutex::new(Snapshots::default()),
        on_change: Mutex::new(on_change),
    });
    let listening = watch.clone();
    thread::spawn(move || listening.listen());
    let timer = watch.clone();
    thread::spawn(move || {
        for _ in 0..20 {
            if timer.stopped.load(Ordering::SeqCst) {
                return;
            }
            thread::sleep(Duration::from_millis(50));
        }
        timer.snapshot(false);
    });
    Box::new(move || {
        watch.stopped.store(true, Ordering::SeqCst);
        if let Some(child) = relock(watch.monitor.lock()).as_mut() {
            let _ = child.kill();
        }
    })
}

/// The cache in the profile's file.
struct FileCache {
    profile: PathBuf,
}

impl ChromeCache for FileCache {
    fn read(&self) -> Option<Value> {
        serde_json::from_str(&fs::read_to_string(self.profile.join(CHROME_CACHE)).ok()?).ok()
    }

    fn write(&self, cached: &CachedFacts) -> io::Result<()> {
        fs::create_dir_all(&self.profile)?;
        let temporary = self
            .profile
            .join(format!("{CHROME_CACHE}.{}.tmp", std::process::id()));
        fs::write(
            &temporary,
            serde_json::to_vec(cached).map_err(io::Error::other)?,
        )?;
        fs::rename(&temporary, self.profile.join(CHROME_CACHE))
    }
}

struct SystemSources {
    platform: String,
    env: HashMap<String, String>,
    home: String,
    cache: Option<FileCache>,
}

impl ChromeSources for SystemSources {
    fn platform(&self) -> &str {
        &self.platform
    }

    fn env(&self, name: &str) -> Option<String> {
        self.env.get(name).cloned()
    }

    fn home(&self) -> String {
        self.home.clone()
    }

    fn read_text(&self, path: &str) -> io::Result<String> {
        fs::read_to_string(path)
    }

    fn run(&self, probe: Probe, args: &[&str], timeout: Duration) -> Result<String, ()> {
        // Only the probes, never a desktop program (see above); with no shell, and killed when it takes too long.
        run_command(probe.name(), args, timeout)
    }

    fn watch_portal(
        &self,
        namespace: &str,
        key: &str,
        on_change: Box<dyn Fn(String) + Send>,
    ) -> Stop {
        watch_portal_setting(namespace, key, on_change)
    }

    fn system_accent(&self) -> Option<Rgb> {
        super::accent::system_accent()
    }

    fn on_system_accent(&self, listener: Box<dyn Fn() + Send>) -> Option<Stop> {
        super::accent::on_system_accent(listener)
    }

    fn cache(&self) -> Option<&dyn ChromeCache> {
        self.cache.as_ref().map(|cache| cache as &dyn ChromeCache)
    }
}

/// The system's own sources.
pub fn system_sources(options: SystemOptions) -> Arc<dyn ChromeSources> {
    Arc::new(SystemSources {
        platform: options.platform,
        env: options.env,
        home: options.home,
        cache: options.profile.map(|profile| FileCache { profile }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::windows::desktop::{
        ButtonsLook, ButtonsTone, ChromeDecision, ChromeKind, WindowButton, decide_chrome,
    };
    use WindowButton::{Close, Maximize, Minimize};
    use serde_json::json;

    // Every source here is a fixture: environments, file texts and what gdbus, xprop or gsettings would print. Nothing
    // touches this computer's own desktop, config or session bus.

    #[cfg(target_os = "linux")]
    #[test]
    fn a_monitor_ends_as_the_thread_that_listens_to_it_does() {
        use std::os::unix::process::ExitStatusExt as _;
        let (say, said) = std::sync::mpsc::channel();
        let (end, ended) = std::sync::mpsc::channel::<()>();
        let listening = thread::spawn(move || {
            let mut command = Command::new("sleep");
            command.arg("600").stdin(Stdio::null());
            ends_with_this_thread(&mut command);
            say.send(command.spawn().unwrap()).unwrap();
            let _ = ended.recv();
        });
        let mut child = said.recv().unwrap();
        assert!(child.try_wait().unwrap().is_none());
        drop(end);
        listening.join().unwrap();
        assert_eq!(child.wait().unwrap().signal(), Some(libc::SIGTERM));
    }

    type AccentListener = Box<dyn Fn() + Send>;
    type Held = Arc<Mutex<Vec<(String, String, Box<dyn Fn(String) + Send>)>>>;

    #[derive(Default)]
    struct Fake {
        env: HashMap<String, String>,
        files: HashMap<String, String>,
        prints: HashMap<String, String>,
        portal: HashMap<String, String>,
        platform: Option<&'static str>,
        cached: Option<Value>,
        /// How long each probe takes to answer, in ms.
        slow: u64,
        /// How long the cache takes to read, in ms.
        cache_slow: u64,
        silent_portal: bool,
        held: Option<Held>,
        accent: Option<Arc<Mutex<Rgb>>>,
        accent_listener: Arc<Mutex<Option<AccentListener>>>,
        ran: Mutex<Vec<(Probe, Vec<String>, Duration)>>,
        written: Mutex<Vec<CachedFacts>>,
        watched: Mutex<Vec<String>>,
    }

    impl Fake {
        fn on(pairs: &[(&str, &str)]) -> Fake {
            Fake {
                env: map(pairs),
                ..Fake::default()
            }
        }

        fn build(self) -> Arc<Fake> {
            Arc::new(self)
        }

        fn commands(&self) -> Vec<&'static str> {
            self.ran
                .lock()
                .unwrap()
                .iter()
                .map(|(probe, ..)| probe.name())
                .collect()
        }

        fn arguments(&self) -> Vec<String> {
            self.ran
                .lock()
                .unwrap()
                .iter()
                .map(|(_, args, _)| args.join(" "))
                .collect()
        }
    }

    fn map(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    impl ChromeCache for Fake {
        fn read(&self) -> Option<Value> {
            thread::sleep(Duration::from_millis(self.cache_slow));
            self.cached.clone()
        }

        fn write(&self, cached: &CachedFacts) -> io::Result<()> {
            self.written.lock().unwrap().push(cached.clone());
            Ok(())
        }
    }

    impl ChromeSources for Fake {
        fn platform(&self) -> &str {
            self.platform.unwrap_or("linux")
        }

        fn env(&self, name: &str) -> Option<String> {
            self.env.get(name).cloned()
        }

        fn home(&self) -> String {
            "/home/someone".to_string()
        }

        fn read_text(&self, path: &str) -> io::Result<String> {
            self.files
                .get(path)
                .cloned()
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "ENOENT"))
        }

        fn run(&self, probe: Probe, args: &[&str], timeout: Duration) -> Result<String, ()> {
            self.ran.lock().unwrap().push((
                probe,
                args.iter().map(|arg| arg.to_string()).collect(),
                timeout,
            ));
            thread::sleep(Duration::from_millis(self.slow));
            self.prints
                .get(&format!("{} {}", probe.name(), args.join(" ")))
                .cloned()
                .ok_or(())
        }

        fn watch_portal(
            &self,
            namespace: &str,
            key: &str,
            on_change: Box<dyn Fn(String) + Send>,
        ) -> Stop {
            self.watched
                .lock()
                .unwrap()
                .push(format!("{namespace} {key}"));
            if let Some(held) = &self.held {
                held.lock()
                    .unwrap()
                    .push((namespace.to_string(), key.to_string(), on_change));
            } else if !self.silent_portal {
                // At once, as the real one does within a blink.
                on_change(
                    self.portal
                        .get(&format!("{namespace} {key}"))
                        .cloned()
                        .unwrap_or_default(),
                );
            }
            Box::new(|| ())
        }

        fn system_accent(&self) -> Option<Rgb> {
            self.accent.as_ref().map(|accent| *accent.lock().unwrap())
        }

        fn on_system_accent(&self, listener: Box<dyn Fn() + Send>) -> Option<Stop> {
            *self.accent_listener.lock().unwrap() = Some(listener);
            Some(Box::new(|| ()))
        }

        fn cache(&self) -> Option<&dyn ChromeCache> {
            Some(self)
        }
    }

    /// Waits, a few milliseconds at a time and never long, until what a thread was to do has been done.
    fn eventually(what: &str, ready: impl Fn() -> bool) {
        for _ in 0..400 {
            if ready() {
                return;
            }
            thread::sleep(Duration::from_millis(2));
        }
        panic!("never came about: {what}");
    }

    /// Lets every read that was started finish.
    fn settled() {
        thread::sleep(Duration::from_millis(20));
    }

    const ONE_SECOND: Duration = Duration::from_millis(1000);
    const GNOME_WAYLAND: [(&str, &str); 2] = [
        ("XDG_CURRENT_DESKTOP", "GNOME"),
        ("XDG_SESSION_TYPE", "wayland"),
    ];
    const SHELL_VERSION: &str = "gdbus call --session --dest org.gnome.Shell --object-path /org/gnome/Shell --method org.freedesktop.DBus.Properties.Get org.gnome.Shell ShellVersion";
    const XFCE_X11: [(&str, &str); 3] = [
        ("XDG_CURRENT_DESKTOP", "XFCE"),
        ("XDG_SESSION_TYPE", "x11"),
        ("DISPLAY", ":0"),
    ];

    fn layout(start: &[WindowButton], end: &[WindowButton]) -> ButtonLayout {
        ButtonLayout {
            start: start.to_vec(),
            end: end.to_vec(),
        }
    }

    fn rgb(r: u8, g: u8, b: u8) -> Rgb {
        Rgb { r, g, b }
    }

    fn kind(look: &DesktopLook) -> ChromeKind {
        decide_chrome(&look.facts).kind
    }

    fn decision(
        kind: ChromeKind,
        look: Option<ButtonsLook>,
        tone: Option<ButtonsTone>,
    ) -> ChromeDecision {
        ChromeDecision { kind, look, tone }
    }

    fn follow(fake: &Arc<Fake>) -> FollowedChrome {
        follow_desktop_chrome(fake.clone())
    }

    #[test]
    fn on_gnome_the_portals_layout_theme_and_accent_and_the_shells_version_over_d_bus() {
        let fake = Fake {
            prints: map(&[(SHELL_VERSION, "(<'47.1'>,)")]),
            portal: map(&[
                (
                    "org.gnome.desktop.wm.preferences button-layout",
                    "(<<'close,minimize:maximize'>>,)",
                ),
                ("org.gnome.desktop.interface gtk-theme", "(<<'Yaru'>>,)"),
                (
                    "org.freedesktop.appearance accent-color",
                    "(<<(0.2, 0.5, 0.9)>>,)",
                ),
            ]),
            ..Fake::on(&GNOME_WAYLAND)
        }
        .build();
        let followed = follow(&fake);
        let first = followed.first(ONE_SECOND);
        assert_eq!(
            chrome_of(&first, false),
            DesktopChrome {
                decision: decision(
                    ChromeKind::Drawn,
                    Some(ButtonsLook::Gnome),
                    Some(ButtonsTone::Yaru)
                ),
                family: Family::Gnome,
                layout: layout(&[Close, Minimize], &[Maximize]),
                accent: Some(rgb(51, 128, 230)),
            }
        );
        eventually("the version", || {
            followed.current().facts.gnome_version == Some(47)
        });
        assert_eq!(fake.commands(), ["gdbus"]);
        assert!(
            fake.ran
                .lock()
                .unwrap()
                .iter()
                .all(|(_, _, timeout)| *timeout > Duration::ZERO
                    && *timeout <= Duration::from_millis(2000))
        );
        // Kept for the next start: what the slow reads found, and what the window opened on.
        eventually("the cache", || !fake.written.lock().unwrap().is_empty());
        assert_eq!(
            *fake.written.lock().unwrap(),
            [CachedFacts {
                desktop: "linux|wayland|gnome|GNOME|".to_string(),
                facts: FoundFacts {
                    gnome_version: Some(47),
                    ..FoundFacts::default()
                },
                look: Some(KeptLook {
                    layouts: BTreeMap::from([(
                        "gnome".to_string(),
                        layout(&[Close, Minimize], &[Maximize])
                    )]),
                    accent: Some(rgb(51, 128, 230)),
                    gtk_theme: Some("Yaru".to_string()),
                }),
            }]
        );
        followed.stop();
    }

    #[test]
    fn on_gnome_with_no_portal_gnomes_own_default_close_alone_at_the_end_and_no_accent() {
        let fake = Fake::on(&GNOME_WAYLAND).build();
        let followed = follow(&fake);
        let chrome = chrome_of(&followed.first(ONE_SECOND), false);
        assert_eq!(chrome.layout, layout(&[], &[Close]));
        assert_eq!(chrome.accent, None);
    }

    #[test]
    fn on_kde_one_bar_kdes_buttons_in_kwinrcs_order_kwins_files_read_as_text_through_the_cascade_never_by_a_program()
     {
        let fake = Fake {
            files: map(&[
                (
                    "/home/someone/.config/kwinrc",
                    "[org.kde.kdecoration2]\nButtonsOnLeft=X\n",
                ),
                (
                    "/usr/share/kde-settings/kde-profile/default/xdg/kwinrc",
                    "[org.kde.kdecoration2]\nButtonsOnRight=IA\nlibrary=org.kde.breeze\n",
                ),
                (
                    "/home/someone/.config/kdeglobals",
                    "[General]\nColorScheme=BreezeDark\n",
                ),
            ]),
            ..Fake::on(&[
                ("XDG_CURRENT_DESKTOP", "KDE"),
                ("XDG_SESSION_TYPE", "wayland"),
                ("KDE_SESSION_VERSION", "6"),
                (
                    "XDG_CONFIG_DIRS",
                    "/etc/xdg:/usr/share/kde-settings/kde-profile/default/xdg",
                ),
            ])
        }
        .build();
        let followed = follow(&fake);
        let look = followed.first(ONE_SECOND);
        assert_eq!(
            decide_chrome(&look.facts),
            decision(ChromeKind::Drawn, Some(ButtonsLook::Kde), None)
        );
        // The first window already has kwinrc's order: it waited for the files.
        let chrome = chrome_of(&look, false);
        assert_eq!(
            chrome.decision,
            decision(ChromeKind::Drawn, Some(ButtonsLook::Kde), None)
        );
        assert_eq!(chrome.family, Family::Kde);
        assert_eq!(chrome.layout, layout(&[Close], &[Minimize, Maximize]));
        eventually("kde's facts", || {
            followed.current().facts.kde_color_scheme.is_some()
        });
        let facts = followed.current().facts;
        assert_eq!(facts.plasma_version, Some(6));
        assert_eq!(facts.kde_decoration.as_deref(), Some("org.kde.breeze"));
        assert_eq!(facts.kde_color_scheme.as_deref(), Some("BreezeDark"));
        assert!(fake.commands().is_empty());
    }

    #[test]
    fn on_x11_the_window_managers_own_name_from_xprop_wins_over_the_desktops() {
        let fake = Fake {
            prints: map(&[
                (
                    "xprop -root -notype _NET_SUPPORTING_WM_CHECK",
                    "_NET_SUPPORTING_WM_CHECK: window id # 0x1e00003",
                ),
                (
                    "xprop -id 0x1e00003 -notype _NET_WM_NAME",
                    "_NET_WM_NAME = \"i3\"",
                ),
            ]),
            ..Fake::on(&XFCE_X11)
        }
        .build();
        let followed = follow(&fake);
        // The first window waits for xprop's word: it opens bare already.
        assert_eq!(kind(&followed.first(ONE_SECOND)), ChromeKind::Bare);
        assert_eq!(fake.commands(), ["xprop", "xprop", "xprop"]);
    }

    fn old_wm() -> HashMap<String, String> {
        map(&[
            (
                "xprop -root -notype _NET_SUPPORTING_WM_CHECK",
                "_NET_SUPPORTING_WM_CHECK: window id # 0x1e00003",
            ),
            (
                "xprop -id 0x1e00003 -notype _NET_WM_NAME",
                "_NET_WM_NAME = \"oldwm\"",
            ),
            (
                "xprop -root -notype _NET_SUPPORTED",
                "_NET_SUPPORTED = _NET_SUPPORTED, _NET_WM_NAME",
            ),
        ])
    }

    #[test]
    fn on_x11_first_launch_the_first_window_waits_for_whether_the_window_manager_moves_it_its_frame_hanging_on_it()
     {
        let fake = Fake {
            prints: old_wm(),
            slow: 30,
            ..Fake::on(&XFCE_X11)
        }
        .build();
        let followed = follow(&fake);
        assert_eq!(kind(&followed.first(ONE_SECOND)), ChromeKind::Frame);
    }

    #[test]
    fn on_x11_the_first_window_waits_for_xprop_past_the_time_it_was_given_for_the_rest_as_main_gives_it()
     {
        let fake = Fake {
            prints: old_wm(),
            slow: 60,
            ..Fake::on(&XFCE_X11)
        }
        .build();
        let followed = follow(&fake);
        let started = Instant::now();
        // Each of xprop's two stages takes longer than the whole wait: the window still opens framed, never frameless.
        assert_eq!(
            kind(&followed.first(Duration::from_millis(30))),
            ChromeKind::Frame
        );
        assert!(started.elapsed() >= Duration::from_millis(110));
        // And with what the cache kept of a window manager that moved it: xprop's word now, not the cache's.
        let kept = json!({ "desktop": "linux|x11|xfce|XFCE|", "facts": { "wm": "xfwm4", "wmMoves": true } });
        let fake = Fake {
            prints: old_wm(),
            cached: Some(kept),
            slow: 60,
            ..Fake::on(&XFCE_X11)
        }
        .build();
        let stale = follow(&fake);
        assert_eq!(
            kind(&stale.first(Duration::from_millis(30))),
            ChromeKind::Frame
        );
    }

    #[test]
    fn off_x11_the_first_window_waits_no_longer_than_it_was_given() {
        let fake = Fake {
            // Far longer than a busy computer may hold a thread up, so waiting for it can't be mistaken for that.
            slow: 4000,
            ..Fake::on(&[
                ("XDG_CURRENT_DESKTOP", "MATE"),
                ("XDG_SESSION_TYPE", "wayland"),
            ])
        }
        .build();
        let started = Instant::now();
        let followed = follow(&fake);
        followed.first(Duration::from_millis(20));
        assert!(started.elapsed() < Duration::from_millis(2000));
    }

    #[test]
    fn on_x11_xprops_word_now_over_what_the_cache_kept_of_another_window_manager_either_way() {
        let kept_moving = json!({ "desktop": "linux|x11|xfce|XFCE|", "facts": { "wm": "xfwm4", "wmMoves": true } });
        let fake = Fake {
            prints: old_wm(),
            cached: Some(kept_moving),
            slow: 10,
            ..Fake::on(&XFCE_X11)
        }
        .build();
        assert_eq!(kind(&follow(&fake).first(ONE_SECOND)), ChromeKind::Frame);
        let kept_still = json!({ "desktop": "linux|x11|xfce|XFCE|", "facts": { "wm": "oldwm", "wmMoves": false } });
        let fake = Fake {
            cached: Some(kept_still.clone()),
            prints: map(&[
                (
                    "xprop -root -notype _NET_SUPPORTING_WM_CHECK",
                    "_NET_SUPPORTING_WM_CHECK: window id # 0x1e00003",
                ),
                (
                    "xprop -id 0x1e00003 -notype _NET_WM_NAME",
                    "_NET_WM_NAME = \"Xfwm4\"",
                ),
                (
                    "xprop -root -notype _NET_SUPPORTED",
                    "_NET_SUPPORTED = _NET_SUPPORTED, _NET_WM_MOVERESIZE",
                ),
            ]),
            ..Fake::on(&XFCE_X11)
        }
        .build();
        assert_eq!(kind(&follow(&fake).first(ONE_SECOND)), ChromeKind::Drawn);
        // No window manager now, where the cache kept one that couldn't move it: one bar.
        let fake = Fake {
            cached: Some(kept_still),
            prints: map(&[
                (
                    "xprop -root -notype _NET_SUPPORTING_WM_CHECK",
                    "_NET_SUPPORTING_WM_CHECK:  not found.",
                ),
                (
                    "xprop -root -notype",
                    "_XKB_RULES_NAMES = \"evdev\", \"pc105\", \"us\", \"\", \"\"",
                ),
            ]),
            ..Fake::on(&XFCE_X11)
        }
        .build();
        assert_eq!(kind(&follow(&fake).first(ONE_SECOND)), ChromeKind::Drawn);
    }

    #[test]
    fn on_x11_with_a_window_manager_from_before_ewmh_its_marks_on_the_root_window_keep_the_systems_frame()
     {
        let fake = Fake {
            prints: map(&[
                ("xprop -root -notype _NET_SUPPORTING_WM_CHECK", "_NET_SUPPORTING_WM_CHECK:  not found."),
                (
                    "xprop -root -notype",
                    "_MOTIF_WM_INFO = 0x2, 0x1a00005\n_XKB_RULES_NAMES = \"evdev\", \"pc105\", \"us\", \"\", \"\"",
                ),
            ]),
            ..Fake::on(&[("XDG_SESSION_TYPE", "x11"), ("DISPLAY", ":0")])
        }
        .build();
        assert_eq!(kind(&follow(&fake).first(ONE_SECOND)), ChromeKind::Frame);
        assert_eq!(
            fake.arguments(),
            ["-root -notype _NET_SUPPORTING_WM_CHECK", "-root -notype"]
        );
    }

    #[test]
    fn keeps_the_window_managers_frame_where_its_double_click_on_the_title_bar_was_set_to_do_something_else_than_maximize()
     {
        let first = |desktop: &str, files: &[(&str, String)], prints: &[(String, &str)]| {
            let fake = Fake {
                files: files
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.clone()))
                    .collect(),
                prints: prints
                    .iter()
                    .map(|(k, v)| (k.clone(), v.to_string()))
                    .collect(),
                ..Fake::on(&[
                    ("XDG_CURRENT_DESKTOP", desktop),
                    ("XDG_SESSION_TYPE", "x11"),
                ])
            }
            .build();
            decide_chrome(&follow(&fake).first(ONE_SECOND).facts)
        };
        let drawn = |decision: ChromeDecision| decision.kind == ChromeKind::Drawn;
        let frame =
            |decision: ChromeDecision| decision == self::decision(ChromeKind::Frame, None, None);
        let kwinrc = |command: &str| {
            [(
                "/home/someone/.config/kwinrc",
                format!("[Windows]\nTitlebarDoubleClickCommand={command}\n"),
            )]
        };
        assert!(frame(first("KDE", &kwinrc("Shade"), &[])));
        assert!(frame(first("KDE", &kwinrc("Nothing"), &[])));
        assert_eq!(
            first("KDE", &kwinrc("Maximize"), &[]),
            decision(ChromeKind::Drawn, Some(ButtonsLook::Kde), None)
        );
        let xfwm = |action: &str| {
            [(
                "/home/someone/.config/xfce4/xfconf/xfce-perchannel-xml/xfwm4.xml",
                format!(
                    r#"<channel name="xfwm4"><property name="double_click_action" type="string" value="{action}"/></channel>"#
                ),
            )]
        };
        assert!(frame(first("XFCE", &xfwm("shade"), &[])));
        assert!(drawn(first("XFCE", &xfwm("maximize"), &[])));
        let click = |schema: &str, value: &str| {
            [(
                format!("gsettings get {schema} action-double-click-titlebar"),
                value.to_string(),
            )]
        };
        let print = |pairs: &[(String, String)]| -> Vec<(String, &'static str)> {
            pairs
                .iter()
                .map(|(k, v)| (k.clone(), &*Box::leak(format!("'{v}'\n").into_boxed_str())))
                .collect()
        };
        assert!(frame(first(
            "MATE",
            &[],
            &print(&click("org.mate.Marco.general", "toggle_shade"))
        )));
        assert!(drawn(first(
            "MATE",
            &[],
            &print(&click("org.mate.Marco.general", "toggle_maximize"))
        )));
        assert!(frame(first(
            "X-Cinnamon",
            &[],
            &print(&click("org.cinnamon.desktop.wm.preferences", "minimize"))
        )));
        assert!(drawn(first(
            "X-Cinnamon",
            &[],
            &print(&click(
                "org.cinnamon.desktop.wm.preferences",
                "toggle-maximize"
            ))
        )));
        // Unread, the default: maximize, one bar.
        assert!(drawn(first("MATE", &[], &[])));
    }

    #[test]
    fn on_x11_keeps_for_the_next_start_that_the_window_manager_cant_move_a_frameless_window() {
        let fake = Fake {
            prints: old_wm(),
            ..Fake::on(&XFCE_X11)
        }
        .build();
        let followed = follow(&fake);
        followed.first(ONE_SECOND);
        eventually("the cache", || !fake.written.lock().unwrap().is_empty());
        assert_eq!(
            decide_chrome(&followed.current().facts).kind,
            ChromeKind::Frame
        );
        let written = fake.written.lock().unwrap().clone();
        assert_eq!(
            written,
            [CachedFacts {
                desktop: "linux|x11|xfce|XFCE|".to_string(),
                facts: FoundFacts {
                    wm: Some("oldwm".to_string()),
                    wm_moves: Some(false),
                    ..FoundFacts::default()
                },
                look: Some(KeptLook {
                    layouts: BTreeMap::new(),
                    accent: None,
                    gtk_theme: None
                }),
            }]
        );
        let next = Fake {
            cached: Some(serde_json::to_value(&written[0]).unwrap()),
            ..Fake::on(&[("XDG_CURRENT_DESKTOP", "XFCE"), ("XDG_SESSION_TYPE", "x11")])
        }
        .build();
        assert_eq!(kind(&follow(&next).first(ONE_SECOND)), ChromeKind::Frame);
    }

    #[test]
    fn on_x11_with_no_window_manager_that_says_so_nothing_known_of_it_and_one_bar() {
        let fake = Fake {
            prints: map(&[(
                "xprop -root -notype _NET_SUPPORTING_WM_CHECK",
                "_NET_SUPPORTING_WM_CHECK:  not found.",
            )]),
            ..Fake::on(&[("XDG_SESSION_TYPE", "x11"), ("DISPLAY", ":99")])
        }
        .build();
        let followed = follow(&fake);
        followed.first(ONE_SECOND);
        settled();
        let chrome = chrome_of(&followed.current(), false);
        assert_eq!(chrome.decision.kind, ChromeKind::Drawn);
        assert_eq!(chrome.layout, layout(&[], &[Minimize, Maximize, Close]));
    }

    #[test]
    fn takes_last_times_findings_for_the_same_desktop_at_once_and_none_from_another() {
        let env = [("XDG_CURRENT_DESKTOP", "XFCE"), ("XDG_SESSION_TYPE", "x11")];
        let with = |cached: Value| {
            let fake = Fake {
                cached: Some(cached),
                ..Fake::on(&env)
            }
            .build();
            kind(&follow(&fake).first(ONE_SECOND))
        };
        assert_eq!(
            with(json!({ "desktop": "linux|x11|xfce|XFCE|", "facts": { "wm": "i3" } })),
            ChromeKind::Bare
        );
        assert_eq!(
            with(json!({ "desktop": "linux|x11|kde|KDE|", "facts": { "wm": "i3" } })),
            ChromeKind::Drawn
        );
        assert_eq!(
            with(json!({ "desktop": "linux|x11|xfce|XFCE|", "facts": { "wm": 42 } })),
            ChromeKind::Drawn
        );
        assert_eq!(
            with(json!({ "desktop": "linux|x11|xfce|XFCE|", "facts": { "wmMoves": "no" } })),
            ChromeKind::Drawn
        );
    }

    #[test]
    fn opens_on_what_it_opened_on_last_time_where_the_portal_is_slow_to_say_and_follows_what_it_says_then()
     {
        let kept = json!({
            "desktop": "linux|wayland|gnome|GNOME|",
            "facts": { "gnomeVersion": 47 },
            "look": { "layouts": { "gnome": { "start": ["close"], "end": [] } }, "accent": { "r": 1, "g": 2, "b": 3 }, "gtkTheme": "Yaru" },
        });
        // A portal that answers only after the test has looked.
        let held: Held = Arc::default();
        let fake = Fake {
            cached: Some(kept),
            held: Some(held.clone()),
            ..Fake::on(&GNOME_WAYLAND)
        }
        .build();
        let followed = follow(&fake);
        // Given all the time there is: it opens with the portal still silent.
        let first = followed.first(Duration::from_secs(60));
        let chrome = chrome_of(&first, false);
        assert_eq!(chrome.decision.tone, Some(ButtonsTone::Yaru));
        assert_eq!(chrome.layout, layout(&[Close], &[]));
        assert_eq!(chrome.accent, Some(rgb(1, 2, 3)));
        // The portal says now: its accent follows, and what it didn't say stays as kept.
        let heard: Arc<Mutex<Vec<Option<Rgb>>>> = Arc::default();
        let sink = heard.clone();
        let _unfollow =
            followed.follow(move |look| sink.lock().unwrap().push(chrome_of(look, false).accent));
        for (namespace, _, on_change) in held.lock().unwrap().iter() {
            on_change(if namespace == "org.freedesktop.appearance" {
                "(<<(0.2, 0.5, 0.9)>>,)".to_string()
            } else {
                String::new()
            });
        }
        assert_eq!(followed.current().accent, Some(rgb(51, 128, 230)));
        assert_eq!(heard.lock().unwrap().last(), Some(&Some(rgb(51, 128, 230))));
        followed.stop();
    }

    #[test]
    fn never_takes_back_with_what_it_kept_what_the_portal_has_said_already_and_keeps_no_look_that_isnt_one()
     {
        let kept = json!({
            "desktop": "linux|wayland|gnome|GNOME|",
            "facts": {},
            "look": { "layouts": { "gnome": { "start": ["close"], "end": [] } }, "accent": { "r": 1, "g": 2, "b": 3 }, "gtkTheme": "Yaru" },
        });
        // The portal answers before the cache is read.
        let fake = Fake {
            cached: Some(kept),
            cache_slow: 20,
            portal: map(&[
                (
                    "org.gnome.desktop.wm.preferences button-layout",
                    "(<<':minimize,close'>>,)",
                ),
                ("org.gnome.desktop.interface gtk-theme", "(<<'Adwaita'>>,)"),
                (
                    "org.freedesktop.appearance accent-color",
                    "(<<(0.2, 0.5, 0.9)>>,)",
                ),
            ]),
            ..Fake::on(&GNOME_WAYLAND)
        }
        .build();
        let followed = follow(&fake);
        followed.first(ONE_SECOND);
        let chrome = chrome_of(&followed.current(), false);
        assert_eq!(chrome.decision.tone, Some(ButtonsTone::Adwaita));
        assert_eq!(chrome.layout, layout(&[], &[Minimize, Close]));
        assert_eq!(chrome.accent, Some(rgb(51, 128, 230)));
        followed.stop();
        for look in [
            json!({ "layouts": { "nowhere": { "start": [], "end": [] } }, "accent": null }),
            json!({ "layouts": { "gnome": { "start": ["shade"], "end": [] } }, "accent": null }),
            json!({ "layouts": {}, "accent": { "r": 300, "g": 0, "b": 0 } }),
            json!({ "layouts": null, "accent": null }),
            json!({ "layouts": {}, "accent": null, "gtkTheme": "a/b" }),
            json!("look"),
        ] {
            let fake = Fake {
                cached: Some(
                    json!({ "desktop": "linux|wayland|gnome|GNOME|", "facts": {}, "look": look }),
                ),
                ..Fake::on(&GNOME_WAYLAND)
            }
            .build();
            let broken = follow(&fake);
            assert_eq!(
                chrome_of(&broken.first(ONE_SECOND), false).accent,
                None,
                "{look}"
            );
            broken.stop();
        }
    }

    #[test]
    fn on_x11_opens_on_what_it_kept_only_once_xprop_has_said_what_the_window_manager_is() {
        let kept = json!({
            "desktop": "linux|x11|xfce|XFCE|",
            "facts": { "wm": "xfwm4", "wmMoves": true },
            "look": { "layouts": {}, "accent": null },
        });
        let fake = Fake {
            prints: old_wm(),
            cached: Some(kept),
            slow: 60,
            ..Fake::on(&XFCE_X11)
        }
        .build();
        let stale = follow(&fake);
        // Its frame hangs on it: framed, as xprop says now, not frameless as the cache kept.
        assert_eq!(
            kind(&stale.first(Duration::from_millis(30))),
            ChromeKind::Frame
        );
        stale.stop();
    }

    #[test]
    fn on_windows_and_a_mac_the_accent_from_the_system_and_its_changes() {
        let accent = Arc::new(Mutex::new(rgb(0x00, 0x78, 0xd4)));
        let fake = Fake {
            platform: Some("win32"),
            accent: Some(accent.clone()),
            ..Fake::default()
        }
        .build();
        let followed = follow(&fake);
        assert_eq!(
            chrome_of(&followed.first(ONE_SECOND), false),
            DesktopChrome {
                decision: decision(ChromeKind::Drawn, Some(ButtonsLook::Windows), None),
                family: Family::Windows,
                layout: layout(&[], &[Minimize, Maximize, Close]),
                accent: Some(rgb(0, 120, 212)),
            }
        );
        let heard: Arc<Mutex<Vec<Option<Rgb>>>> = Arc::default();
        let sink = heard.clone();
        let _unfollow = followed.follow(move |look| sink.lock().unwrap().push(look.accent));
        *accent.lock().unwrap() = rgb(0xe8, 0x11, 0x23);
        (fake
            .accent_listener
            .lock()
            .unwrap()
            .as_ref()
            .expect("listened for"))();
        assert_eq!(*heard.lock().unwrap(), [Some(rgb(232, 17, 35))]);
    }

    const GSETTINGS_LAYOUT: &str = "gsettings get org.gnome.desktop.wm.preferences button-layout";

    #[test]
    fn on_gnome_without_the_layout_in_the_portal_reads_it_from_gsettings_and_the_first_window_waits_for_it()
     {
        let fake = Fake {
            prints: map(&[(GSETTINGS_LAYOUT, "'close,minimize:'\n")]),
            ..Fake::on(&GNOME_WAYLAND)
        }
        .build();
        let first = follow(&fake).first(ONE_SECOND);
        assert_eq!(
            chrome_of(&first, false).layout,
            layout(&[Close, Minimize], &[])
        );
        assert_eq!(
            fake.commands()
                .iter()
                .filter(|command| **command == "gsettings")
                .count(),
            1
        );
    }

    #[test]
    fn reads_no_gsettings_where_the_portal_gives_the_layout() {
        let fake = Fake {
            prints: map(&[(GSETTINGS_LAYOUT, "'close:'")]),
            portal: map(&[(
                "org.gnome.desktop.wm.preferences button-layout",
                "(<<'appmenu:minimize,close'>>,)",
            )]),
            ..Fake::on(&GNOME_WAYLAND)
        }
        .build();
        let first = follow(&fake).first(ONE_SECOND);
        assert_eq!(
            chrome_of(&first, false).layout,
            layout(&[], &[Minimize, Close])
        );
        assert!(!fake.commands().contains(&"gsettings"));
    }

    fn gnome_layout_where_gsettings(out: Option<&str>) -> ButtonLayout {
        let prints = out
            .map(|out| map(&[(GSETTINGS_LAYOUT, out)]))
            .unwrap_or_default();
        let fake = Fake {
            prints,
            ..Fake::on(&GNOME_WAYLAND)
        }
        .build();
        chrome_of(&follow(&fake).first(ONE_SECOND), false).layout
    }

    #[test]
    fn keeps_gnomes_own_layout_close_alone_at_the_end_where_gsettings_fails() {
        assert_eq!(gnome_layout_where_gsettings(None), layout(&[], &[Close]));
    }

    #[test]
    fn keeps_gnomes_own_layout_close_alone_at_the_end_where_gsettings_prints_something_malformed() {
        assert_eq!(
            gnome_layout_where_gsettings(Some("'close;minimize:maximize'")),
            layout(&[], &[Close])
        );
    }

    #[test]
    fn keeps_gnomes_own_layout_close_alone_at_the_end_where_gsettings_prints_nothing() {
        assert_eq!(
            gnome_layout_where_gsettings(Some("")),
            layout(&[], &[Close])
        );
    }

    #[test]
    fn asks_gsettings_nothing_on_kde_whose_layout_is_kwinrcs_or_xfce_whose_is_xfconfs_and_not_gnomes_key_on_another_desktop()
     {
        for desktop in ["KDE", "XFCE"] {
            let fake = Fake::on(&[
                ("XDG_CURRENT_DESKTOP", desktop),
                ("XDG_SESSION_TYPE", "wayland"),
            ])
            .build();
            follow(&fake).first(ONE_SECOND);
            settled();
            assert!(!fake.commands().contains(&"gsettings"), "{desktop}");
        }
        for desktop in ["X-Cinnamon", "MATE"] {
            let fake = Fake::on(&[
                ("XDG_CURRENT_DESKTOP", desktop),
                ("XDG_SESSION_TYPE", "wayland"),
            ])
            .build();
            follow(&fake).first(ONE_SECOND);
            settled();
            assert!(
                !fake
                    .arguments()
                    .contains(&"get org.gnome.desktop.wm.preferences button-layout".to_string()),
                "{desktop}"
            );
        }
    }

    #[test]
    fn takes_no_word_of_gnomes_key_on_a_desktop_that_keeps_its_own_the_portals_gnome_layout_leaves_xfces_default()
     {
        let fake = Fake {
            portal: map(&[(
                "org.gnome.desktop.wm.preferences button-layout",
                "(<<'appmenu:close'>>,)",
            )]),
            ..Fake::on(&[("XDG_CURRENT_DESKTOP", "XFCE"), ("XDG_SESSION_TYPE", "x11")])
        }
        .build();
        assert_eq!(
            chrome_of(&follow(&fake).first(ONE_SECOND), false).layout,
            layout(&[], &[Minimize, Maximize, Close])
        );
    }

    fn own(
        desktop: &str,
        session: &str,
        files: &[(&str, &str)],
        prints: &[(&str, &str)],
    ) -> ButtonLayout {
        let fake = Fake {
            files: map(files),
            prints: map(prints),
            ..Fake::on(&[
                ("XDG_CURRENT_DESKTOP", desktop),
                ("XDG_SESSION_TYPE", session),
            ])
        }
        .build();
        chrome_of(&follow(&fake).first(ONE_SECOND), false).layout
    }

    #[test]
    fn reads_cinnamons_and_mates_layouts_from_their_own_gsettings_keys() {
        assert_eq!(
            own(
                "X-Cinnamon",
                "x11",
                &[],
                &[(
                    "gsettings get org.cinnamon.desktop.wm.preferences button-layout",
                    "'close:minimize'\n"
                )]
            ),
            layout(&[Close], &[Minimize])
        );
        assert_eq!(
            own(
                "MATE",
                "x11",
                &[],
                &[(
                    "gsettings get org.mate.Marco.general button-layout",
                    "'menu:minimize,maximize,close'\n"
                )]
            ),
            layout(&[], &[Minimize, Maximize, Close])
        );
        // Unread, each one's default.
        assert_eq!(
            own("X-Cinnamon", "x11", &[], &[]),
            layout(&[], &[Minimize, Maximize, Close])
        );
    }

    #[test]
    fn reads_xfwm4s_openboxs_labwcs_wayfires_and_cosmics_from_their_files_the_persons_before_the_systems()
     {
        let xfwm = |value: &str| {
            format!(
                r#"<channel name="xfwm4"><property name="button_layout" type="string" value="{value}"/></channel>"#
            )
        };
        let system = xfwm("CMH|O");
        assert_eq!(
            own(
                "XFCE",
                "x11",
                &[
                    (
                        "/home/someone/.config/xfce4/xfconf/xfce-perchannel-xml/xfwm4.xml",
                        r#"<channel name="xfwm4"/>"#
                    ),
                    (
                        "/etc/xdg/xfce4/xfconf/xfce-perchannel-xml/xfwm4.xml",
                        &system
                    ),
                ],
                &[]
            ),
            layout(&[Close, Maximize, Minimize], &[])
        );
        assert_eq!(
            own(
                "LXDE",
                "x11",
                &[
                    (
                        "/home/someone/.config/openbox/lxde-rc.xml",
                        "<theme><titleLayout>CLIM</titleLayout></theme>"
                    ),
                    (
                        "/home/someone/.config/openbox/rc.xml",
                        "<theme><titleLayout>NLIMC</titleLayout></theme>"
                    ),
                ],
                &[]
            ),
            layout(&[Close], &[Minimize, Maximize])
        );
        assert_eq!(
            own(
                "labwc",
                "wayland",
                &[(
                    "/home/someone/.config/labwc/rc.xml",
                    "<titlebar><layout>close:iconify</layout></titlebar>"
                )],
                &[]
            ),
            layout(&[Close], &[Minimize])
        );
        assert_eq!(
            own(
                "wayfire",
                "wayland",
                &[(
                    "/home/someone/.config/wayfire.ini",
                    "[decoration]\nbutton_order = close\n"
                )],
                &[]
            ),
            layout(&[], &[Close])
        );
        assert_eq!(
            own(
                "COSMIC",
                "wayland",
                &[(
                    "/home/someone/.config/cosmic/com.system76.CosmicTk/v1/show_minimize",
                    "false"
                )],
                &[]
            ),
            layout(&[], &[Maximize, Close])
        );
    }

    #[test]
    fn reads_the_layout_where_the_window_manager_x11_names_keeps_it_over_the_desktops_own() {
        let files = [
            (
                "/home/someone/.config/openbox/lxqt-rc.xml",
                "<theme><titleLayout>CLIM</titleLayout></theme>",
            ),
            (
                "/home/someone/.config/kwinrc",
                "[org.kde.kdecoration2]\nButtonsOnLeft=\nButtonsOnRight=AX\n",
            ),
        ];
        let fake = Fake {
            files: map(&files),
            prints: map(&[
                (
                    "xprop -root -notype _NET_SUPPORTING_WM_CHECK",
                    "_NET_SUPPORTING_WM_CHECK: window id # 0x1e00003",
                ),
                (
                    "xprop -id 0x1e00003 -notype _NET_WM_NAME",
                    "_NET_WM_NAME = \"KWin\"",
                ),
            ]),
            ..Fake::on(&[("XDG_CURRENT_DESKTOP", "LXQt"), ("XDG_SESSION_TYPE", "x11")])
        }
        .build();
        let followed = follow(&fake);
        followed.first(ONE_SECOND);
        eventually("kwin's layout", || {
            chrome_of(&followed.current(), false).layout == layout(&[], &[Maximize, Close])
        });
        let chrome = chrome_of(&followed.current(), false);
        assert_eq!(chrome.decision.look, Some(ButtonsLook::Kde));
        // Without that word, LXQt's Openbox.
        let plain = Fake {
            files: map(&files[..1]),
            ..Fake::on(&[("XDG_CURRENT_DESKTOP", "LXQt"), ("XDG_SESSION_TYPE", "x11")])
        }
        .build();
        assert_eq!(
            chrome_of(&follow(&plain).first(ONE_SECOND), false).layout,
            layout(&[Close], &[Minimize, Maximize])
        );
    }

    #[test]
    fn settles_the_first_windows_wait_after_its_time_even_where_nothing_answers() {
        let fake = Fake {
            silent_portal: true,
            ..Fake::on(&GNOME_WAYLAND)
        }
        .build();
        let started = Instant::now();
        follow(&fake).first(Duration::from_millis(50));
        assert!(started.elapsed() < ONE_SECOND);
    }

    #[test]
    fn reads_kdes_files_from_xdg_config_home_and_xdg_config_dirs_else_config_and_etc_xdg() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |key: &str| {
                pairs
                    .iter()
                    .find(|(name, _)| *name == key)
                    .map(|(_, v)| v.to_string())
            }
        };
        assert_eq!(
            config_cascade("kwinrc", &env(&[]), "/home/a"),
            ["/home/a/.config/kwinrc", "/etc/xdg/kwinrc"]
        );
        assert_eq!(
            config_cascade(
                "kwinrc",
                &env(&[
                    ("XDG_CONFIG_HOME", "/c"),
                    ("XDG_CONFIG_DIRS", "/x:relative:/y")
                ]),
                "/home/a"
            ),
            ["/c/kwinrc", "/x/kwinrc", "/y/kwinrc"]
        );
    }

    // ---- the system's own reads ----

    /// Each desktop the detection knows, as its session would set the environment.
    fn sessions() -> Vec<(&'static str, Vec<(&'static str, &'static str)>)> {
        vec![
            ("GNOME on Wayland", GNOME_WAYLAND.to_vec()),
            (
                "GNOME on X11",
                vec![
                    ("XDG_CURRENT_DESKTOP", "GNOME"),
                    ("XDG_SESSION_TYPE", "x11"),
                    ("DISPLAY", ":0"),
                ],
            ),
            (
                "Plasma 6 on Wayland",
                vec![
                    ("XDG_CURRENT_DESKTOP", "KDE"),
                    ("XDG_SESSION_TYPE", "wayland"),
                    ("KDE_SESSION_VERSION", "6"),
                    ("KDE_FULL_SESSION", "true"),
                ],
            ),
            (
                "Plasma 5 on X11",
                vec![
                    ("XDG_CURRENT_DESKTOP", "KDE"),
                    ("XDG_SESSION_TYPE", "x11"),
                    ("KDE_SESSION_VERSION", "5"),
                    ("DISPLAY", ":0"),
                ],
            ),
            (
                "Cinnamon",
                vec![
                    ("XDG_CURRENT_DESKTOP", "X-Cinnamon"),
                    ("XDG_SESSION_TYPE", "x11"),
                ],
            ),
            (
                "MATE",
                vec![("XDG_CURRENT_DESKTOP", "MATE"), ("XDG_SESSION_TYPE", "x11")],
            ),
            (
                "Xfce",
                vec![("XDG_CURRENT_DESKTOP", "XFCE"), ("XDG_SESSION_TYPE", "x11")],
            ),
            (
                "Budgie",
                vec![
                    ("XDG_CURRENT_DESKTOP", "Budgie:GNOME"),
                    ("XDG_SESSION_TYPE", "x11"),
                ],
            ),
            (
                "Pantheon",
                vec![
                    ("XDG_CURRENT_DESKTOP", "Pantheon"),
                    ("XDG_SESSION_TYPE", "wayland"),
                ],
            ),
            (
                "COSMIC",
                vec![
                    ("XDG_CURRENT_DESKTOP", "COSMIC"),
                    ("XDG_SESSION_TYPE", "wayland"),
                ],
            ),
            (
                "LXQt",
                vec![("XDG_CURRENT_DESKTOP", "LXQt"), ("XDG_SESSION_TYPE", "x11")],
            ),
            (
                "sway",
                vec![
                    ("XDG_CURRENT_DESKTOP", "sway"),
                    ("XDG_SESSION_TYPE", "wayland"),
                    ("SWAYSOCK", "/run/sway"),
                ],
            ),
            (
                "Hyprland",
                vec![
                    ("XDG_CURRENT_DESKTOP", "Hyprland"),
                    ("HYPRLAND_INSTANCE_SIGNATURE", "x"),
                ],
            ),
            ("unknown", vec![]),
        ]
    }

    #[test]
    fn on_each_desktop_runs_no_desktop_program_only_gdbus_xprop_and_gsettings() {
        for (name, env) in sessions() {
            let mut env = map(&env);
            env.insert("XDG_CONFIG_DIRS".to_string(), "/nowhere".to_string());
            let fake = Fake {
                env,
                ..Fake::default()
            }
            .build();
            let followed = follow(&fake);
            followed.first(Duration::from_millis(200));
            settled();
            followed.stop();
            // The reads are the portal's, and the three programs' alone: a Probe can name no other.
            assert!(!fake.watched.lock().unwrap().is_empty(), "{name}");
            for probe in fake.ran.lock().unwrap().iter().map(|(probe, ..)| *probe) {
                assert!(PROBES.contains(&probe), "{name}");
            }
        }
    }

    #[test]
    fn refuses_to_run_anything_but_a_probe() {
        // A probe is one of three, and the system's run takes nothing else: no name can be given it.
        assert_eq!(PROBES.map(Probe::name), ["gdbus", "xprop", "gsettings"]);
        assert_eq!(
            run_command(
                "nonexistent-althar-program",
                &[],
                Duration::from_millis(100)
            ),
            Err(())
        );
    }

    // With `sleep` and `echo` as Unix has them: the probes are a Linux desktop's (gdbus, xprop, gsettings), and
    // Windows' own `sleep`, where a shell's is on the PATH at all, takes longer to start than this allows.
    #[cfg(unix)]
    #[test]
    fn kills_a_probe_that_takes_longer_than_its_time_and_counts_a_failure_as_unknown() {
        let started = Instant::now();
        assert_eq!(
            run_command("sleep", &["5"], Duration::from_millis(50)),
            Err(())
        );
        assert!(started.elapsed() < ONE_SECOND);
        assert_eq!(
            run_command("echo", &["hello"], Duration::from_millis(1000)),
            Ok("hello\n".to_string())
        );
        assert_eq!(
            run_command("false", &[], Duration::from_millis(1000)),
            Err(())
        );
    }

    #[test]
    fn keeps_the_cache_in_the_profile_and_reads_it_back() {
        let profile = tempfile::tempdir().expect("a profile");
        let sources = system_sources(SystemOptions {
            platform: "linux".to_string(),
            env: HashMap::new(),
            home: profile.path().to_string_lossy().into_owned(),
            profile: Some(profile.path().to_path_buf()),
        });
        let cache = sources.cache().expect("a cache");
        let cached = CachedFacts {
            desktop: "d".to_string(),
            facts: FoundFacts {
                wm: Some("xfwm4".to_string()),
                ..FoundFacts::default()
            },
            look: None,
        };
        cache.write(&cached).expect("written");
        let kept: Value =
            serde_json::from_str(&fs::read_to_string(profile.path().join(CHROME_CACHE)).unwrap())
                .unwrap();
        assert_eq!(kept, json!({ "desktop": "d", "facts": { "wm": "xfwm4" } }));
        assert_eq!(cache.read(), Some(kept));
        fs::write(profile.path().join(CHROME_CACHE), "{ not json").unwrap();
        assert_eq!(cache.read(), None);
    }
}
