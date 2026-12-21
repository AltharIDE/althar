//! Which desktop Althar's window sits on, and how its window is dressed for it (apps/desktop/src/main/windows/desktop.ts,
//! ADR-098). The facts come from the environment, the Settings portal, gsettings, the desktop's own config files and, on
//! X11, the window manager's name and what it supports; this module reads none of them itself, it only says what they
//! mean: the desktop and its window manager, and from them whether Althar draws the window's buttons on its own bar, in
//! that desktop's manner, order and side (one bar, everywhere it can be), whether there are none at all (a tiling
//! compositor), or, only where a frameless window couldn't be moved, the window manager's own frame.
//!
//! Nothing here touches the system: every function takes text or a lookup and gives a value, so the person's desktop
//! decides how their window looks and a test decides it for a fixture. [`DesktopChrome`] and the facts it comes from are
//! (de)serialisable in the JSON the TypeScript wrote, for the cache file.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

/// A regex compiled once, on first use.
macro_rules! re {
    ($pattern:expr) => {{
        static RE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new($pattern).expect("a fixed pattern"));
        &*RE
    }};
}

/// Whether the session is Wayland or X11, where it says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Session {
    /// A Wayland session.
    Wayland,
    /// An X11 session.
    X11,
    /// Nothing says.
    Unknown,
}

/// The desktop, by its family: its forks and remixes count as what they behave like.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Family {
    /// GNOME and its remixes (Ubuntu, Pop, Zorin).
    Gnome,
    /// KDE Plasma.
    Kde,
    /// Cinnamon.
    Cinnamon,
    /// MATE.
    Mate,
    /// Xfce.
    Xfce,
    /// Budgie.
    Budgie,
    /// Pantheon.
    Pantheon,
    /// COSMIC.
    Cosmic,
    /// LXQt.
    Lxqt,
    /// LXDE.
    Lxde,
    /// Unity.
    Unity,
    /// Deepin.
    Deepin,
    /// A tiling window manager or compositor.
    Tiling,
    /// None the app knows.
    Unknown,
    /// Windows.
    Windows,
    /// A Mac.
    Mac,
}

/// Every family, in the order the TypeScript lists them.
pub const FAMILIES: [Family; 16] = [
    Family::Gnome,
    Family::Kde,
    Family::Cinnamon,
    Family::Mate,
    Family::Xfce,
    Family::Budgie,
    Family::Pantheon,
    Family::Cosmic,
    Family::Lxqt,
    Family::Lxde,
    Family::Unity,
    Family::Deepin,
    Family::Tiling,
    Family::Unknown,
    Family::Windows,
    Family::Mac,
];

/// One of a window's own buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WindowButton {
    /// Close.
    Close,
    /// Minimize.
    Minimize,
    /// Maximize.
    Maximize,
}

/// Which of the window's buttons show at its start (left) and at its end (right), each side in order from left to right.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ButtonLayout {
    /// The buttons at the start, left to right.
    pub start: Vec<WindowButton>,
    /// The buttons at the end, left to right.
    pub end: Vec<WindowButton>,
}

/// A colour as the system gives it, each channel 0–255.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rgb {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
}

/// What is known of the desktop. Only `platform`, `session` and `family` are always there; each other fact is missing
/// where it couldn't be read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopFacts {
    /// The system (`linux`, `darwin`, `win32`).
    pub platform: String,
    /// Wayland or X11.
    pub session: Session,
    /// The desktop's family.
    pub family: Family,
    /// The window manager or compositor, lowercased (`kwin`, `mutter`, `xfwm4`, `sway`), where something names it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wm: Option<String>,
    /// GNOME Shell's major version, from its D-Bus property.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gnome_version: Option<u32>,
    /// Plasma's major version, from KDE_SESSION_VERSION.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plasma_version: Option<u32>,
    /// The GTK theme (`org.gnome.desktop.interface gtk-theme`): Adwaita, Yaru, a custom one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gtk_theme: Option<String>,
    /// KWin's decoration plugin (`kwinrc [org.kde.kdecoration2] library`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kde_decoration: Option<String>,
    /// KDE's colour scheme (`kdeglobals [General] ColorScheme`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kde_color_scheme: Option<String>,
    /// On X11, whether the window manager moves and resizes a window on its asking (`_NET_WM_MOVERESIZE` in
    /// `_NET_SUPPORTED`), as a frameless window's drag and edges ask it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wm_moves: Option<bool>,
    /// Whether a double-click on the title bar maximizes, as the window manager's own setting says where it is read.
    /// A frameless window's bar can only maximize there, so where the person chose another (shade, minimize, nothing)
    /// the window manager's frame keeps it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub double_click_maximizes: Option<bool>,
}

impl DesktopFacts {
    /// The facts that are always there, with every other one unread.
    pub fn new(platform: &str, session: Session, family: Family) -> Self {
        Self {
            platform: platform.to_string(),
            session,
            family,
            wm: None,
            gnome_version: None,
            plasma_version: None,
            gtk_theme: None,
            kde_decoration: None,
            kde_color_scheme: None,
            wm_moves: None,
            double_click_maximizes: None,
        }
    }
}

/// Facts read later, to lay over what the environment said ([`with_facts`]): each that is `None` couldn't be read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MoreFacts {
    /// The desktop's family.
    pub family: Option<Family>,
    /// The window manager.
    pub wm: Option<String>,
    /// GNOME Shell's major version.
    pub gnome_version: Option<u32>,
    /// Plasma's major version.
    pub plasma_version: Option<u32>,
    /// The GTK theme.
    pub gtk_theme: Option<String>,
    /// KWin's decoration plugin.
    pub kde_decoration: Option<String>,
    /// KDE's colour scheme.
    pub kde_color_scheme: Option<String>,
    /// Whether the X11 window manager moves a window on its asking.
    pub wm_moves: Option<bool>,
    /// Whether a double-click on the title bar maximizes.
    pub double_click_maximizes: Option<bool>,
}

/// How the window is dressed. mac: the system's traffic lights over Althar's bar. frame: the window manager's own title
/// bar, no buttons of Althar's (only where a frameless window couldn't be moved). drawn: Althar's bar draws them. bare:
/// none at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChromeKind {
    /// The system's traffic lights.
    Mac,
    /// The window manager's own frame.
    Frame,
    /// Althar's bar draws the buttons.
    Drawn,
    /// No buttons.
    Bare,
}

/// Whose manner drawn buttons follow.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ButtonsLook {
    /// GNOME's.
    Gnome,
    /// KDE's.
    Kde,
    /// Windows'.
    Windows,
}

/// A tuning of the GNOME look for a theme: adwaita (GNOME 40 and later: libadwaita's faint discs), legacy (GTK 3 themes,
/// an unknown desktop: no disc at rest), yaru (Ubuntu's theme: an orange close).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ButtonsTone {
    /// libadwaita's.
    Adwaita,
    /// GTK 3's plain buttons.
    Legacy,
    /// Ubuntu's orange close.
    Yaru,
}

/// How the window is dressed, and with `kind` drawn in whose manner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChromeDecision {
    /// How the window is dressed.
    pub kind: ChromeKind,
    /// With kind drawn: whose manner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<ButtonsLook>,
    /// With the GNOME look: its tuning.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<ButtonsTone>,
}

impl ChromeDecision {
    const fn of(kind: ChromeKind) -> Self {
        Self {
            kind,
            look: None,
            tone: None,
        }
    }

    const fn drawn(look: ButtonsLook, tone: Option<ButtonsTone>) -> Self {
        Self {
            kind: ChromeKind::Drawn,
            look: Some(look),
            tone,
        }
    }
}

/// What the window is told of its desktop.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesktopChrome {
    /// How the window is dressed.
    #[serde(flatten)]
    pub decision: ChromeDecision,
    /// The desktop's family.
    pub family: Family,
    /// Which buttons the desktop shows, and where; its own default where its setting can't be read.
    pub layout: ButtonLayout,
    /// The system's accent colour, where it has one.
    pub accent: Option<Rgb>,
}

// ---- the session and the desktop -----------------------------------------------------------------------------------

/// Where the environment is read from: a variable's value, where it is set.
pub type Env<'a> = &'a dyn Fn(&str) -> Option<String>;

/// Wayland or X11: XDG_SESSION_TYPE where it says, else a Wayland display, else an X display.
pub fn session_of(env: Env) -> Session {
    let kind = env("XDG_SESSION_TYPE")
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    let set = |key: &str| env(key).is_some_and(|value| !value.is_empty());
    if kind == "wayland" {
        Session::Wayland
    } else if kind == "x11" {
        Session::X11
    } else if set("WAYLAND_DISPLAY") {
        Session::Wayland
    } else if set("DISPLAY") {
        Session::X11
    } else {
        Session::Unknown
    }
}

/// Tiling window managers and compositors: they place every window, and draw no buttons an app should mimic.
const TILING: [&str; 15] = [
    "sway",
    "swayfx",
    "hyprland",
    "i3",
    "river",
    "niri",
    "bspwm",
    "dwm",
    "dwl",
    "awesome",
    "qtile",
    "xmonad",
    "herbstluftwm",
    "spectrwm",
    "leftwm",
];

/// A desktop's name as a session gives it, and what it is: its family and the window manager it names, if any.
fn desktop_named(name: &str) -> Option<(Family, Option<&'static str>)> {
    Some(match name {
        "gnome" | "gnome-classic" | "gnome-xorg" | "gnome-wayland" | "ubuntu"
        | "ubuntu-wayland" | "ubuntu-xorg" | "pop" | "zorin" => (Family::Gnome, None),
        "gnome-flashback" => (Family::Gnome, Some("metacity")),
        "kde" | "plasma" | "plasmawayland" | "plasmax11" => (Family::Kde, Some("kwin")),
        "cinnamon" | "x-cinnamon" | "cinnamon-wayland" => (Family::Cinnamon, Some("muffin")),
        "mate" => (Family::Mate, Some("marco")),
        "xfce" | "xfce4" => (Family::Xfce, None),
        "budgie" | "budgie-desktop" => (Family::Budgie, None),
        "pantheon" => (Family::Pantheon, Some("gala")),
        "cosmic" => (Family::Cosmic, Some("cosmic-comp")),
        "lxqt" => (Family::Lxqt, None),
        "lxde" => (Family::Lxde, Some("openbox")),
        "unity" => (Family::Unity, Some("compiz")),
        "deepin" | "dde" => (Family::Deepin, None),
        "openbox" => (Family::Unknown, Some("openbox")),
        "labwc" => (Family::Unknown, Some("labwc")),
        "wayfire" => (Family::Unknown, Some("wayfire")),
        "fluxbox" => (Family::Unknown, Some("fluxbox")),
        "icewm" => (Family::Unknown, Some("icewm")),
        "enlightenment" => (Family::Unknown, Some("enlightenment")),
        _ => return None,
    })
}

/// A desktop or window manager by a name a session gives: `KDE`, `X-Cinnamon`, `Hyprland`.
fn named(raw: &str) -> Option<(Family, Option<String>)> {
    let name = raw.trim().to_lowercase();
    if name.is_empty() {
        return None;
    }
    if TILING.contains(&name.as_str()) {
        return Some((Family::Tiling, Some(name)));
    }
    desktop_named(&name).map(|(family, wm)| (family, wm.map(str::to_string)))
}

/// Sockets a compositor or window manager leaves in the session, which name it even where the desktop says otherwise
/// (XFCE with i3).
const WM_SOCKETS: [(&str, &str); 4] = [
    ("SWAYSOCK", "sway"),
    ("HYPRLAND_INSTANCE_SIGNATURE", "hyprland"),
    ("NIRI_SOCKET", "niri"),
    ("I3SOCK", "i3"),
];

/// JavaScript's `Number.parseInt(text, 10)`, for an integer: leading space, a sign and the digits before anything else.
fn parse_int(text: &str) -> Option<i64> {
    let text = text.trim_start();
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let end = digits
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(digits.len());
    if end == 0 {
        return None;
    }
    let value = digits[..end].parse::<i64>().unwrap_or(i64::MAX);
    Some(if negative { -value } else { value })
}

/// What the environment says of the desktop: the system, the session, and on Linux the desktop's family and its window
/// manager, from `XDG_CURRENT_DESKTOP` (a list, `ubuntu:GNOME`, read in order), `XDG_SESSION_DESKTOP`, `DESKTOP_SESSION`
/// (which may be a path), KDE's own `KDE_FULL_SESSION` and `KDE_SESSION_VERSION`, and the sockets a tiling compositor
/// leaves, which win over the desktop's name.
pub fn facts_from_env(platform: &str, env: Env) -> DesktopFacts {
    if platform == "darwin" {
        return DesktopFacts::new(platform, Session::Unknown, Family::Mac);
    }
    if platform == "win32" {
        return DesktopFacts::new(platform, Session::Unknown, Family::Windows);
    }
    let session = session_of(env);
    let set = |key: &str| env(key).is_some_and(|value| !value.is_empty());
    let mut found: Option<(Family, Option<String>)> = None;
    'names: for key in [
        "XDG_CURRENT_DESKTOP",
        "XDG_SESSION_DESKTOP",
        "DESKTOP_SESSION",
    ] {
        for part in env(key).unwrap_or_default().split(':') {
            // DESKTOP_SESSION may be a path to a session file (/usr/share/xsessions/plasma.desktop).
            let last = part.rsplit('/').next().unwrap_or("");
            let cut = last.len().saturating_sub(".desktop".len());
            let name = match last.get(cut..) {
                Some(tail) if last.len() >= 8 && tail.eq_ignore_ascii_case(".desktop") => {
                    &last[..cut]
                }
                _ => last,
            };
            found = named(name);
            if found.is_some() {
                break 'names;
            }
        }
    }
    let plasma = parse_int(&env("KDE_SESSION_VERSION").unwrap_or_default());
    if found.is_none() && (env("KDE_FULL_SESSION").as_deref() == Some("true") || plasma.is_some()) {
        found = Some((Family::Kde, Some("kwin".to_string())));
    }
    if found.is_none() && set("GNOME_SHELL_SESSION_MODE") {
        found = Some((Family::Gnome, None));
    }
    let socket = WM_SOCKETS.iter().find(|(key, _)| set(key));
    let family = match socket {
        Some(_) => Family::Tiling,
        None => found
            .as_ref()
            .map_or(Family::Unknown, |(family, _)| *family),
    };
    let mut facts = DesktopFacts::new(platform, session, family);
    facts.wm = match socket {
        Some((_, wm)) => Some((*wm).to_string()),
        None => found.and_then(|(_, wm)| wm),
    };
    if facts.family == Family::Kde
        && let Some(version) = plasma.filter(|version| *version > 0 && *version < 100)
    {
        facts.plasma_version = Some(version as u32);
    }
    facts
}

/// An X11 window manager by its own name (`_NET_WM_NAME`): `Xfwm4`, `KWin`, `Mutter (Muffin)`, `GNOME Shell`, `i3`.
pub fn wm_from_name(raw: &str) -> Option<String> {
    let name = raw.trim().to_lowercase();
    if name.is_empty() {
        return None;
    }
    if name.contains("muffin") {
        return Some("muffin".to_string());
    }
    if name == "gnome shell" || name.starts_with("mutter") {
        return Some("mutter".to_string());
    }
    if name.starts_with("kwin") {
        return Some("kwin".to_string());
    }
    if name.starts_with("xfwm") {
        return Some("xfwm4".to_string());
    }
    let plain: String = name
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '.' | '-'))
        .take(40)
        .collect();
    if plain.is_empty() { None } else { Some(plain) }
}

/// Facts read later, laid over what the environment said: what a later read names wins; what it couldn't read leaves
/// the fact as it was. A tiling window manager makes the session a tiling one, whatever the desktop's name.
pub fn with_facts(facts: &DesktopFacts, more: &MoreFacts) -> DesktopFacts {
    let mut next = facts.clone();
    if let Some(family) = more.family {
        next.family = family;
    }
    let lay = |slot: &mut Option<String>, value: &Option<String>| {
        if value.is_some() {
            slot.clone_from(value);
        }
    };
    lay(&mut next.wm, &more.wm);
    lay(&mut next.gtk_theme, &more.gtk_theme);
    lay(&mut next.kde_decoration, &more.kde_decoration);
    lay(&mut next.kde_color_scheme, &more.kde_color_scheme);
    next.gnome_version = more.gnome_version.or(next.gnome_version);
    next.plasma_version = more.plasma_version.or(next.plasma_version);
    next.wm_moves = more.wm_moves.or(next.wm_moves);
    next.double_click_maximizes = more.double_click_maximizes.or(next.double_click_maximizes);
    if next.wm.as_deref().is_some_and(|wm| TILING.contains(&wm)) {
        next.family = Family::Tiling;
    }
    next
}

// ---- the decision --------------------------------------------------------------------------------------------------

/// The GNOME look's tuning: Yaru's orange close wherever Yaru is the theme; libadwaita's discs on GNOME 40 and later, or
/// where the version is unknown; GTK 3's plain buttons elsewhere.
fn tone_for(facts: &DesktopFacts) -> ButtonsTone {
    let yaru = facts
        .gtk_theme
        .as_deref()
        .and_then(|theme| theme.get(..4))
        .is_some_and(|start| start.eq_ignore_ascii_case("yaru"));
    if yaru {
        ButtonsTone::Yaru
    } else if facts.family != Family::Gnome
        || facts.gnome_version.is_some_and(|version| version < 40)
    {
        ButtonsTone::Legacy
    } else {
        ButtonsTone::Adwaita
    }
}

/// The buttons Althar draws on a Linux desktop: KDE's manner for the Qt desktops (KDE, LXQt, Deepin) and wherever KWin
/// runs, GNOME's (tuned for the theme) for the rest.
pub fn drawn_for(facts: &DesktopFacts) -> ChromeDecision {
    let qt = matches!(facts.family, Family::Kde | Family::Lxqt | Family::Deepin);
    if qt || matches!(facts.wm.as_deref(), Some("kwin" | "deepin-kwin")) {
        ChromeDecision::drawn(ButtonsLook::Kde, None)
    } else {
        ChromeDecision::drawn(ButtonsLook::Gnome, Some(tone_for(facts)))
    }
}

/// How the window is dressed on this desktop (ADR-098's table): one bar, Althar's, on every Linux desktop that allows it.
/// - a Mac: the system's traffic lights; Windows: Althar's caption buttons, in Windows' manner.
/// - a tiling compositor or window manager: no buttons at all.
/// - an X11 window manager known not to move or resize a window on its asking (no `_NET_WM_MOVERESIZE`, or one from
///   before EWMH that says so otherwise): the system's frame, since a frameless window could be neither dragged nor
///   resized there.
/// - a window manager whose title bar the person set to do something else than maximize on a double-click: its frame,
///   which does it, as a frameless bar can't.
/// - every other Linux desktop, stacking window managers that would draw a frame of their own included: Althar draws the
///   window's buttons in that desktop's manner on its own bar.
pub fn decide_chrome(facts: &DesktopFacts) -> ChromeDecision {
    if facts.family == Family::Mac {
        return ChromeDecision::of(ChromeKind::Mac);
    }
    if facts.family == Family::Windows {
        return ChromeDecision::drawn(ButtonsLook::Windows, None);
    }
    if facts.family == Family::Tiling || facts.wm.as_deref().is_some_and(|wm| TILING.contains(&wm))
    {
        return ChromeDecision::of(ChromeKind::Bare);
    }
    if facts.session != Session::Wayland && facts.wm_moves == Some(false) {
        return ChromeDecision::of(ChromeKind::Frame);
    }
    if facts.double_click_maximizes == Some(false) {
        return ChromeDecision::of(ChromeKind::Frame);
    }
    drawn_for(facts)
}

/// The decision for a window that already has, or hasn't, the system's frame: the frame can't be put on or taken off a
/// window once it is open, so where what is now known says otherwise (the X11 window manager's word came after the
/// window opened), a framed window keeps its frame and draws nothing, and an unframed one draws its desktop's buttons.
pub fn decide_for(facts: &DesktopFacts, framed: bool) -> ChromeDecision {
    if framed {
        return ChromeDecision::of(ChromeKind::Frame);
    }
    let decision = decide_chrome(facts);
    if decision.kind == ChromeKind::Frame {
        drawn_for(facts)
    } else {
        decision
    }
}

/// Where a desktop keeps its window buttons' layout, by the window manager that reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LayoutSource {
    /// GNOME's `button-layout` key.
    Gnome,
    /// kwinrc.
    Kwin,
    /// Cinnamon's (Muffin's) gsettings.
    Cinnamon,
    /// MATE's (Marco's) gsettings.
    Marco,
    /// Xfwm4's xfconf file.
    Xfwm4,
    /// Openbox's rc file.
    Openbox,
    /// labwc's rc file.
    Labwc,
    /// wayfire.ini.
    Wayfire,
    /// COSMIC's toolkit files.
    Cosmic,
}

/// Window managers by where their layout is kept: GNOME's key for Mutter and those built on or beside it.
fn wm_source(wm: &str) -> Option<LayoutSource> {
    Some(match wm {
        "mutter" | "gala" | "budgie-wm" | "metacity" | "compiz" => LayoutSource::Gnome,
        "kwin" => LayoutSource::Kwin,
        "muffin" => LayoutSource::Cinnamon,
        "marco" => LayoutSource::Marco,
        "xfwm4" => LayoutSource::Xfwm4,
        "openbox" => LayoutSource::Openbox,
        "labwc" => LayoutSource::Labwc,
        "wayfire" => LayoutSource::Wayfire,
        "cosmic-comp" => LayoutSource::Cosmic,
        _ => return None,
    })
}

/// Desktops by where their layout is kept, where nothing names the window manager: their own one's.
fn family_source(family: Family) -> Option<LayoutSource> {
    match family {
        Family::Gnome | Family::Budgie | Family::Pantheon | Family::Unity => {
            Some(LayoutSource::Gnome)
        }
        Family::Kde => Some(LayoutSource::Kwin),
        Family::Cinnamon => Some(LayoutSource::Cinnamon),
        Family::Mate => Some(LayoutSource::Marco),
        Family::Xfce => Some(LayoutSource::Xfwm4),
        Family::Lxde => Some(LayoutSource::Openbox),
        Family::Cosmic => Some(LayoutSource::Cosmic),
        _ => None,
    }
}

/// Where this desktop's own button layout is read from: its window manager's, where something named it, else its
/// desktop's own one's. LXQt's is Openbox on X11 and unsaid on Wayland, where it runs on several; Deepin's isn't read.
/// Nothing on a Mac or Windows.
pub fn layout_source(facts: &DesktopFacts) -> Option<LayoutSource> {
    if facts.platform != "linux" {
        return None;
    }
    if let Some(source) = facts.wm.as_deref().and_then(wm_source) {
        return Some(source);
    }
    if facts.family == Family::Lxqt {
        return if facts.session == Session::Wayland {
            None
        } else {
            Some(LayoutSource::Openbox)
        };
    }
    family_source(facts.family)
}

fn layout(start: &[WindowButton], end: &[WindowButton]) -> ButtonLayout {
    ButtonLayout {
        start: start.to_vec(),
        end: end.to_vec(),
    }
}

/// Where each desktop puts the window's buttons out of the box, for where its own setting can't be read: GNOME close
/// alone on the right; Pantheon close on the left and maximize on the right; Unity all three on the left, close first; a
/// Mac its lights on the left; and every other one (KDE, Xfce, MATE, Cinnamon, Budgie, COSMIC, Deepin, LXQt, LXDE,
/// Openbox, labwc, Wayfire, Windows, one it doesn't know) minimize, maximize and close on the right.
pub fn default_layout(family: Family) -> ButtonLayout {
    use WindowButton::{Close, Maximize, Minimize};
    match family {
        Family::Gnome => layout(&[], &[Close]),
        Family::Pantheon => layout(&[Close], &[Maximize]),
        Family::Unity | Family::Mac => layout(&[Close, Minimize, Maximize], &[]),
        _ => layout(&[], &[Minimize, Maximize, Close]),
    }
}

/// [`default_layout`] of every family, as the TypeScript's `DEFAULT_LAYOUTS` table.
pub fn default_layouts() -> HashMap<Family, ButtonLayout> {
    FAMILIES
        .iter()
        .map(|family| (*family, default_layout(*family)))
        .collect()
}

// ---- reading what the desktop's settings say ------------------------------------------------------------------------

fn gnome_button(name: &str) -> Option<WindowButton> {
    match name {
        "close" => Some(WindowButton::Close),
        "minimize" => Some(WindowButton::Minimize),
        "maximize" => Some(WindowButton::Maximize),
        _ => None,
    }
}

/// Each button once, at the first place it is named: a layout that names one twice draws it once.
fn once(start: Vec<WindowButton>, end: Vec<WindowButton>) -> ButtonLayout {
    let mut seen: Vec<WindowButton> = Vec::new();
    let mut keep = |button: &WindowButton| {
        let fresh = !seen.contains(button);
        if fresh {
            seen.push(*button);
        }
        fresh
    };
    let start: Vec<WindowButton> = start.into_iter().filter(&mut keep).collect();
    let end = end.into_iter().filter(&mut keep).collect();
    ButtonLayout { start, end }
}

/// A layout from names on each side, by a table of names to buttons; names not in it take no place.
fn by_names<S: AsRef<str>>(
    start: &[S],
    end: &[S],
    button: impl Fn(&str) -> Option<WindowButton>,
) -> ButtonLayout {
    let buttons = |side: &[S]| {
        side.iter()
            .filter_map(|name| button(name.as_ref()))
            .collect()
    };
    once(buttons(start), buttons(end))
}

/// The quoted string in what gdbus prints for a read (`(<<'Adwaita'>>,)`) or a change signal (`<'Adwaita'>`); nothing
/// where there is none.
pub fn parse_quoted(text: &str) -> Option<String> {
    re!(r"'([^']*)'")
        .captures(text)
        .map(|found| found[1].to_string())
}

/// What is left of `text` once its whitespace is gone.
fn squeezed(text: &str) -> String {
    text.split_whitespace().collect()
}

/// GNOME's `org.gnome.desktop.wm.preferences` `button-layout`, as the portal prints it (`(<<'appmenu:close'>>,)`) or
/// bare (`appmenu:minimize,maximize,close`): what is before the colon is on the left, what is after on the right, in the
/// order written; names other than the three buttons (appmenu, menu, icon, spacer) take no place here. Without a colon
/// everything is on the left, as GTK has it. Nothing where it isn't a layout: anything but names, commas and one colon.
pub fn parse_gnome_layout(text: &str) -> Option<ButtonLayout> {
    let value = squeezed(&parse_quoted(text).unwrap_or_else(|| text.to_string()));
    if !re!(r"^[a-z_-]*(?:,[a-z_-]*)*(?::[a-z_-]*(?:,[a-z_-]*)*)?$").is_match(&value) {
        return None;
    }
    let mut sides = value.split(':');
    let left = sides.next().unwrap_or("");
    let right = sides.next().unwrap_or("");
    let names = |side: &str| side.split(',').map(str::to_string).collect::<Vec<_>>();
    Some(by_names(&names(left), &names(right), gnome_button))
}

/// A name as KDE and the portal print one: letters, digits and the usual punctuation, at most 80.
fn is_name(text: &str) -> bool {
    re!(r"^[A-Za-z0-9_ .+@-]{1,80}$").is_match(text)
}

/// A theme's name as the portal prints it: letters, digits and the usual punctuation, at most 80; nothing for anything
/// else.
pub fn parse_theme_name(text: &str) -> Option<String> {
    let name = parse_quoted(text)?.trim().to_string();
    is_name(&name).then_some(name)
}

/// An INI file of KDE's, as groups of keys.
pub type Ini = HashMap<String, HashMap<String, String>>;

/// `[Group]` lines, `key=value` lines, `#` and `;` comments, a key's `[$i]` flags dropped, the first of a key kept.
/// Anything else is passed over.
pub fn parse_ini(text: &str) -> Ini {
    let mut groups = Ini::new();
    let mut group: Option<String> = None;
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw).trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') {
            group = re!(r"^\[([^\]]*)\]")
                .captures(line)
                .map(|found| found[1].to_string());
            if let Some(name) = &group {
                groups.entry(name.clone()).or_default();
            }
            continue;
        }
        let at = line.find('=').unwrap_or(0);
        let Some(group) = &group else { continue };
        if at < 1 {
            continue;
        }
        let key = re!(r"(?i-u)\[\$[a-z]+\]$")
            .replace(line[..at].trim(), "")
            .into_owned();
        groups
            .entry(group.clone())
            .or_default()
            .entry(key)
            .or_insert_with(|| line[at + 1..].trim().to_string());
    }
    groups
}

/// KDE's cascade: the person's own file first, then each system one; a key is read from the first that has it.
pub fn ini_value<'a>(files: &'a [Ini], group: &str, key: &str) -> Option<&'a str> {
    files
        .iter()
        .find_map(|file| file.get(group)?.get(key))
        .map(String::as_str)
}

/// KWin's own default, where kwinrc doesn't say: the window menu and on-all-desktops on the left, minimize, maximize and
/// close on the right.
const KDE_DEFAULT: (&str, &str) = ("MS", "IAX");

/// KDE's buttons from kwinrc's `[org.kde.kdecoration2]` `ButtonsOnLeft` and `ButtonsOnRight`, through the cascade: a
/// letter each, X close, I minimize, A maximize, and others (M menu, S all desktops, H help, F above, B below, L shade, N
/// app menu, `_` a gap) that take no place here. A side no file names is KWin's default for it.
pub fn kwin_layout(files: &[Ini]) -> ButtonLayout {
    let buttons = |letters: &str| -> Vec<WindowButton> {
        letters
            .chars()
            .filter_map(|letter| match letter {
                'X' => Some(WindowButton::Close),
                'I' => Some(WindowButton::Minimize),
                'A' => Some(WindowButton::Maximize),
                _ => None,
            })
            .collect()
    };
    let left = ini_value(files, "org.kde.kdecoration2", "ButtonsOnLeft").unwrap_or(KDE_DEFAULT.0);
    let right = ini_value(files, "org.kde.kdecoration2", "ButtonsOnRight").unwrap_or(KDE_DEFAULT.1);
    once(buttons(left), buttons(right))
}

/// Whether KWin maximizes on a double-click of the title bar (`kwinrc [Windows] TitlebarDoubleClickCommand`, `Maximize`
/// by default).
pub fn kwin_double_click_maximizes(files: &[Ini]) -> bool {
    ini_value(files, "Windows", "TitlebarDoubleClickCommand").unwrap_or("Maximize") == "Maximize"
}

/// Whether Xfwm4 maximizes on a double-click of the title bar (its xfconf file's `double_click_action`); nothing where
/// unsaid.
pub fn parse_xfwm_double_click(xml: &str) -> Option<bool> {
    let found = re!(r#"<property\s+name="double_click_action"\s+type="string"\s+value="([^"]*)""#)
        .captures(xml)?;
    Some(&found[1] == "maximize")
}

/// Whether Marco or Muffin maximizes on a double-click, from gsettings' `action-double-click-titlebar`
/// (`'toggle_maximize'`, `'toggle-maximize'`).
pub fn parse_gsettings_double_click(text: &str) -> Option<bool> {
    let value = parse_quoted(text)?;
    Some(re!(r"^toggle[-_]maximize$").is_match(&value))
}

/// A name from a KDE file, kept only where it looks like one (`org.kde.breeze`, `BreezeDark`, `__aurorae__svg__Sweet`).
fn kde_name(value: Option<&str>) -> Option<String> {
    value.filter(|name| is_name(name)).map(str::to_string)
}

/// What KDE's files say of the window's decoration and colours.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KdeFacts {
    /// KWin's decoration plugin.
    pub kde_decoration: Option<String>,
    /// KDE's colour scheme.
    pub kde_color_scheme: Option<String>,
}

/// What KDE's files say of the window's decoration and colours: KWin's decoration plugin, and the colour scheme.
pub fn kde_facts(kwinrc: &[Ini], kdeglobals: &[Ini]) -> KdeFacts {
    KdeFacts {
        kde_decoration: kde_name(ini_value(kwinrc, "org.kde.kdecoration2", "library")),
        kde_color_scheme: kde_name(ini_value(kdeglobals, "General", "ColorScheme")),
    }
}

/// GNOME Shell's major version from its `ShellVersion` property as gdbus prints it, `(<'46.2'>,)`; nothing for anything
/// else.
pub fn parse_shell_version(text: &str) -> Option<u32> {
    let quoted = parse_quoted(text).unwrap_or_default();
    re!(r"^([0-9]{1,3})(?:\.|$)").captures(&quoted)?[1]
        .parse()
        .ok()
}

/// The window id in `xprop -root _NET_SUPPORTING_WM_CHECK`: `_NET_SUPPORTING_WM_CHECK: window id # 0x1a00003`.
pub fn parse_xprop_window(text: &str) -> Option<String> {
    re!(r"(?i-u)window id # (0x[0-9a-f]{1,8})\b")
        .captures(text)
        .map(|found| found[1].to_string())
}

/// The name in `xprop -id … _NET_WM_NAME`: `_NET_WM_NAME(UTF8_STRING) = "Xfwm4"`.
pub fn parse_xprop_name(text: &str) -> Option<String> {
    re!(r#"_NET_WM_NAME(?:\([A-Za-z0-9_]+\))?\s*=\s*"([^"]{1,80})""#)
        .captures(text)
        .map(|found| found[1].to_string())
}

/// Whether the X11 window manager moves and resizes a window on its asking, from `xprop -root -notype _NET_SUPPORTED`:
/// yes where the list names `_NET_WM_MOVERESIZE`, no where it doesn't or the root has no such list (a window manager
/// from before EWMH, as twm is); nothing where xprop printed something else.
pub fn parse_xprop_moves(text: &str) -> Option<bool> {
    if re!(r"_NET_SUPPORTED:\s+not found").is_match(text) {
        return Some(false);
    }
    if !re!(r"_NET_SUPPORTED(?:\([A-Za-z0-9_]+\))?\s*=").is_match(text) {
        return None;
    }
    Some(re!(r"(?-u:\b)_NET_WM_MOVERESIZE(?-u:\b)").is_match(text))
}

/// On X11 where no window manager says it is one by EWMH (no `_NET_SUPPORTING_WM_CHECK`), what the root window's
/// properties (`xprop -root -notype`) say of an older one: `_NET_SUPPORTED` alone, its word on moving; Motif's, GNOME 1's,
/// Window Maker's or CDE's marks, one that would take a frameless window's asking to go undecorated but never moves it
/// on its asking, so false. None of them: nothing, no window manager known (a bare display, as a test's, with nothing to
/// draw a frame; or twm, which frames every window whatever it asks, so the window moves by its frame still).
pub fn parse_xprop_older_wm(text: &str) -> Option<bool> {
    if let Some(supported) =
        re!(r"(?m)^_NET_SUPPORTED(?:\([A-Za-z0-9_]+\))?\s*=[^\r\n\u{2028}\u{2029}]*").find(text)
    {
        return parse_xprop_moves(supported.as_str());
    }
    re!(
        r"(?m)^(?:_MOTIF_WM_INFO|_WIN_SUPPORTING_WM_CHECK|_WIN_PROTOCOLS|_WINDOWMAKER_[A-Za-z0-9_]+|_DT_[A-Za-z0-9_]+)(?-u:\b)"
    )
    .is_match(text)
    .then_some(false)
}

/// Xfwm4's `button_layout`, from its xfconf channel's file (`xfwm4.xml`,
/// `<property name="button_layout" type="string" value="O|HMC"/>`): a letter each, H minimize (hide), M maximize, C
/// close, and others (O menu, T stick, S shade) that take no place here; what is before the bar (the title) is on the
/// left. Nothing where the file doesn't say, or says something that isn't a layout.
pub fn parse_xfwm_layout(xml: &str) -> Option<ButtonLayout> {
    let found = re!(r#"<property\s+name="button_layout"\s+type="string"\s+value="([^"]*)""#)
        .captures(xml)?;
    let value = &found[1];
    if !re!(r"^[A-Za-z|_ ]{0,20}$").is_match(value) || value.matches('|').count() > 1 {
        return None;
    }
    let mut sides = value.split('|');
    let letters = |side: &str| side.chars().map(String::from).collect::<Vec<_>>();
    let left = letters(sides.next().unwrap_or(""));
    let right = letters(sides.next().unwrap_or(""));
    Some(by_names(&left, &right, |letter| match letter {
        "H" => Some(WindowButton::Minimize),
        "M" => Some(WindowButton::Maximize),
        "C" => Some(WindowButton::Close),
        _ => None,
    }))
}

/// Openbox's `<titleLayout>` (`NLIMC`), from its rc file: a letter each, I minimize (iconify), M maximize, C close, and
/// others (N icon, D all desktops, S shade) that take no place here; what is before L (the title) is on the left, and
/// without an L all are.
pub fn parse_openbox_layout(xml: &str) -> Option<ButtonLayout> {
    let found = re!(r"<titleLayout>\s*([^<]*?)\s*</titleLayout>").captures(xml)?;
    let value = &found[1];
    if !re!(r"^[A-Za-z]{0,12}$").is_match(value) {
        return None;
    }
    let value = value.to_ascii_uppercase();
    let letters: Vec<String> = value.chars().map(String::from).collect();
    let button = |letter: &str| match letter {
        "I" => Some(WindowButton::Minimize),
        "M" => Some(WindowButton::Maximize),
        "C" => Some(WindowButton::Close),
        _ => None,
    };
    Some(match value.find('L') {
        None => by_names(&letters, &[], button),
        Some(at) => by_names(&letters[..at], &letters[at + 1..], button),
    })
}

/// labwc's `<titlebar><layout>` (`icon:iconify,max,close`), from its rc file: GNOME's form, iconify minimize, max
/// maximize, close, and others (icon, menu, shade, desk) that take no place here. Nothing where the file doesn't say.
pub fn parse_labwc_layout(xml: &str) -> Option<ButtonLayout> {
    let found = re!(r"<titlebar>[\s\S]*?<layout>\s*([^<]*?)\s*</layout>").captures(xml)?;
    let value = squeezed(&found[1]);
    if !re!(r"^[a-z_-]*(?:,[a-z_-]*)*(?::[a-z_-]*(?:,[a-z_-]*)*)?$").is_match(&value) {
        return None;
    }
    let mut sides = value.split(':');
    let names = |side: &str| side.split(',').map(str::to_string).collect::<Vec<_>>();
    let left = names(sides.next().unwrap_or(""));
    let right = names(sides.next().unwrap_or(""));
    Some(by_names(&left, &right, |name| match name {
        "iconify" => Some(WindowButton::Minimize),
        "max" => Some(WindowButton::Maximize),
        "close" => Some(WindowButton::Close),
        _ => None,
    }))
}

/// Wayfire's `[decoration] button_order` (`minimize maximize close`), from wayfire.ini: all on the right, in the order
/// written.
pub fn wayfire_layout(files: &[Ini]) -> Option<ButtonLayout> {
    let value = ini_value(files, "decoration", "button_order")?;
    let names: Vec<&str> = value.split_whitespace().collect();
    Some(by_names(&[], &names, gnome_button))
}

/// COSMIC's buttons, from its toolkit's `show_minimize` and `show_maximize` (`~/.config/cosmic/com.system76.CosmicTk/v1/`,
/// each `true` or `false`): each shown unless it says false, with close always, all on the right. Nothing where neither
/// file says.
pub fn cosmic_layout(minimize: Option<&str>, maximize: Option<&str>) -> Option<ButtonLayout> {
    if minimize.is_none() && maximize.is_none() {
        return None;
    }
    let shown = |text: Option<&str>| text.is_none_or(|text| text.trim() != "false");
    let mut end = Vec::new();
    if shown(minimize) {
        end.push(WindowButton::Minimize);
    }
    if shown(maximize) {
        end.push(WindowButton::Maximize);
    }
    end.push(WindowButton::Close);
    Some(ButtonLayout {
        start: Vec::new(),
        end,
    })
}

/// The portal's `org.freedesktop.appearance` `accent-color`, as gdbus prints it (`(<<(0.21, 0.52, 0.89)>>,)`, or the
/// change signal's `<(0.21, 0.52, 0.89)>`): three channels from 0 to 1. Nothing (the outer `None`) where it isn't a
/// colour; `Some(None)` where a channel is outside that range, which is the portal saying there is none.
pub fn parse_portal_accent(text: &str) -> Option<Option<Rgb>> {
    let found = re!(
        r"(?i)\(\s*(-?[0-9.]+(?:e[-+]?[0-9]+)?)\s*,\s*(-?[0-9.]+(?:e[-+]?[0-9]+)?)\s*,\s*(-?[0-9.]+(?:e[-+]?[0-9]+)?)\s*\)"
    )
    .captures(text)?;
    let mut channels = [0.0_f64; 3];
    for (slot, group) in channels.iter_mut().zip(1..=3) {
        *slot = found[group]
            .parse::<f64>()
            .ok()
            .filter(|channel| channel.is_finite())?;
    }
    if channels
        .iter()
        .any(|channel| !(0.0..=1.0).contains(channel))
    {
        return Some(None);
    }
    let [r, g, b] = channels.map(|channel| (channel * 255.0).round() as u8);
    Some(Some(Rgb { r, g, b }))
}

/// Electron's `systemPreferences.getAccentColor()`, `RRGGBBAA` (or `RRGGBB`), as a colour; nothing for anything else.
pub fn parse_hex_accent(hex: &str) -> Option<Rgb> {
    let found = re!(r"(?i-u)^#?([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})(?:[0-9a-f]{2})?$")
        .captures(hex.trim())?;
    let channel = |group: usize| u8::from_str_radix(&found[group], 16).ok();
    Some(Rgb {
        r: channel(1)?,
        g: channel(2)?,
        b: channel(3)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ButtonsLook::{Gnome as GnomeLook, Kde as KdeLook};
    use ButtonsTone::{Adwaita, Legacy};
    use WindowButton::{Close, Maximize, Minimize};

    // Every fixture here is a string or a struct: nothing reads this computer's own desktop, config or bus.

    fn env_of<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |key| {
            pairs
                .iter()
                .find(|(name, _)| *name == key)
                .map(|(_, value)| (*value).to_string())
        }
    }

    fn linux(pairs: &[(&str, &str)]) -> DesktopFacts {
        facts_from_env("linux", &env_of(pairs))
    }

    fn side(buttons: &[WindowButton]) -> Vec<WindowButton> {
        buttons.to_vec()
    }

    fn lay(start: &[WindowButton], end: &[WindowButton]) -> ButtonLayout {
        ButtonLayout {
            start: side(start),
            end: side(end),
        }
    }

    const KDE: ChromeDecision = ChromeDecision::drawn(KdeLook, None);
    const PLAIN: ChromeDecision = ChromeDecision::drawn(GnomeLook, Some(Legacy));
    const ADWAITA: ChromeDecision = ChromeDecision::drawn(GnomeLook, Some(Adwaita));
    const FRAME: ChromeDecision = ChromeDecision::of(ChromeKind::Frame);
    const BARE: ChromeDecision = ChromeDecision::of(ChromeKind::Bare);

    #[test]
    fn the_session_is_what_xdg_session_type_says_else_what_display_there_is() {
        let of = |pairs: &[(&str, &str)]| session_of(&env_of(pairs));
        assert_eq!(of(&[("XDG_SESSION_TYPE", "wayland")]), Session::Wayland);
        assert_eq!(
            of(&[
                ("XDG_SESSION_TYPE", "x11"),
                ("WAYLAND_DISPLAY", "wayland-0")
            ]),
            Session::X11
        );
        assert_eq!(
            of(&[
                ("XDG_SESSION_TYPE", "tty"),
                ("WAYLAND_DISPLAY", "wayland-0")
            ]),
            Session::Wayland
        );
        assert_eq!(of(&[("DISPLAY", ":0")]), Session::X11);
        assert_eq!(of(&[("XDG_SESSION_TYPE", "Wayland ")]), Session::Wayland);
        assert_eq!(of(&[]), Session::Unknown);
    }

    #[test]
    fn names_a_mac_and_windows_by_the_system_alone() {
        let kde = env_of(&[("XDG_CURRENT_DESKTOP", "KDE")]);
        assert_eq!(facts_from_env("darwin", &kde).family, Family::Mac);
        assert_eq!(
            facts_from_env("win32", &env_of(&[])).family,
            Family::Windows
        );
    }

    #[test]
    fn reads_gnome_and_its_remixes_colon_lists_included() {
        for desktop in [
            "GNOME",
            "ubuntu:GNOME",
            "pop:GNOME",
            "Zorin:GNOME",
            "GNOME-Classic:GNOME",
        ] {
            assert_eq!(
                linux(&[("XDG_CURRENT_DESKTOP", desktop)]).family,
                Family::Gnome
            );
        }
        assert_eq!(
            linux(&[("DESKTOP_SESSION", "gnome-xorg")]).family,
            Family::Gnome
        );
        assert_eq!(
            linux(&[("GNOME_SHELL_SESSION_MODE", "user")]).family,
            Family::Gnome
        );
    }

    #[test]
    fn reads_kde_by_its_name_its_session_or_its_own_variables_with_plasmas_version() {
        let mut expected = DesktopFacts::new("linux", Session::Unknown, Family::Kde);
        expected.wm = Some("kwin".to_string());
        expected.plasma_version = Some(6);
        assert_eq!(
            linux(&[("XDG_CURRENT_DESKTOP", "KDE"), ("KDE_SESSION_VERSION", "6")]),
            expected
        );
        assert_eq!(
            linux(&[("DESKTOP_SESSION", "/usr/share/xsessions/plasma")]).family,
            Family::Kde
        );
        assert_eq!(
            linux(&[("DESKTOP_SESSION", "plasmawayland.desktop")]).family,
            Family::Kde
        );
        assert_eq!(linux(&[("KDE_FULL_SESSION", "true")]).family, Family::Kde);
        assert_eq!(
            linux(&[("KDE_SESSION_VERSION", "5")]).plasma_version,
            Some(5)
        );
        // A version that isn't one is left out.
        let six = linux(&[
            ("XDG_CURRENT_DESKTOP", "KDE"),
            ("KDE_SESSION_VERSION", "six"),
        ]);
        assert_eq!(six.plasma_version, None);
    }

    #[test]
    fn reads_the_other_desktops_and_their_window_managers() {
        let is = |desktop: &str, family: Family, wm: Option<&str>| {
            let facts = linux(&[("XDG_CURRENT_DESKTOP", desktop)]);
            assert_eq!(facts.family, family, "{desktop}");
            if wm.is_some() {
                assert_eq!(facts.wm.as_deref(), wm, "{desktop}");
            }
        };
        is("X-Cinnamon", Family::Cinnamon, Some("muffin"));
        is("MATE", Family::Mate, Some("marco"));
        is("XFCE", Family::Xfce, None);
        is("Budgie:GNOME", Family::Budgie, None);
        is("Pantheon", Family::Pantheon, Some("gala"));
        is("COSMIC", Family::Cosmic, Some("cosmic-comp"));
        is("LXQt", Family::Lxqt, None);
        is("LXDE", Family::Lxde, Some("openbox"));
        is("Unity", Family::Unity, Some("compiz"));
        is("Deepin", Family::Deepin, None);
        is("labwc:wlroots", Family::Unknown, Some("labwc"));
    }

    #[test]
    fn reads_the_tiling_compositors_by_name_or_by_the_socket_they_leave_over_the_desktops_name() {
        for name in ["sway", "Hyprland", "i3", "river", "niri", "bspwm", "qtile"] {
            assert_eq!(
                linux(&[("XDG_CURRENT_DESKTOP", name)]).family,
                Family::Tiling
            );
        }
        let is = |pairs: &[(&str, &str)], wm: &str| {
            let facts = linux(pairs);
            assert_eq!(facts.family, Family::Tiling);
            assert_eq!(facts.wm.as_deref(), Some(wm));
        };
        is(
            &[
                ("XDG_CURRENT_DESKTOP", "XFCE"),
                ("I3SOCK", "/run/user/1000/i3/ipc"),
            ],
            "i3",
        );
        is(
            &[
                ("XDG_CURRENT_DESKTOP", "GNOME"),
                ("SWAYSOCK", "/run/sway.sock"),
            ],
            "sway",
        );
        is(&[("HYPRLAND_INSTANCE_SIGNATURE", "abc")], "hyprland");
        is(&[("NIRI_SOCKET", "/run/niri.sock")], "niri");
    }

    #[test]
    fn reads_a_list_in_order_passing_over_names_it_doesnt_know_and_leaves_the_rest_unknown() {
        assert_eq!(
            linux(&[("XDG_CURRENT_DESKTOP", "Foo:KDE")]).family,
            Family::Kde
        );
        assert_eq!(
            linux(&[("XDG_CURRENT_DESKTOP", "::"), ("DESKTOP_SESSION", "")]).family,
            Family::Unknown
        );
        assert_eq!(
            linux(&[("XDG_CURRENT_DESKTOP", "constructor")]).family,
            Family::Unknown
        );
        assert_eq!(
            linux(&[("XDG_CURRENT_DESKTOP", "Enlightenment")])
                .wm
                .as_deref(),
            Some("enlightenment")
        );
        assert_eq!(linux(&[]).family, Family::Unknown);
    }

    #[test]
    fn reads_kwins_maximize_by_default() {
        let ini = |text: &str| vec![parse_ini(text)];
        assert!(kwin_double_click_maximizes(&[]));
        assert!(kwin_double_click_maximizes(&ini(
            "[Windows]\nTitlebarDoubleClickCommand=Maximize\n"
        )));
        assert!(!kwin_double_click_maximizes(&ini(
            "[Windows]\nTitlebarDoubleClickCommand=Shade\n"
        )));
        assert!(!kwin_double_click_maximizes(&ini(
            "[Windows]\nTitlebarDoubleClickCommand=Maximize (vertical only)\n"
        )));
    }

    #[test]
    fn reads_xfwm4s_and_marcos_and_muffins_from_gsettings() {
        let xml = |value: &str| {
            format!(r#"<property name="double_click_action" type="string" value="{value}"/>"#)
        };
        assert_eq!(parse_xfwm_double_click(&xml("maximize")), Some(true));
        assert_eq!(parse_xfwm_double_click(&xml("none")), Some(false));
        assert_eq!(parse_xfwm_double_click(r#"<channel name="xfwm4"/>"#), None);
        assert_eq!(
            parse_gsettings_double_click("'toggle_maximize'\n"),
            Some(true)
        );
        assert_eq!(
            parse_gsettings_double_click("'toggle-maximize'\n"),
            Some(true)
        );
        assert_eq!(
            parse_gsettings_double_click("'toggle-shade'\n"),
            Some(false)
        );
        assert_eq!(parse_gsettings_double_click("No such schema"), None);
    }

    #[test]
    fn tells_one_from_before_ewmh_by_its_marks_on_the_root_window_and_a_bare_display_from_it() {
        assert_eq!(
            parse_xprop_older_wm("_MOTIF_WM_INFO = 0x2, 0x1a00005"),
            Some(false)
        );
        assert_eq!(
            parse_xprop_older_wm(
                "_WIN_SUPPORTING_WM_CHECK = 0x400001\n_WIN_PROTOCOLS = _WIN_LAYER"
            ),
            Some(false)
        );
        assert_eq!(
            parse_xprop_older_wm("_WINDOWMAKER_WM_PROTOCOLS = _WINDOWMAKER_MENU"),
            Some(false)
        );
        assert_eq!(
            parse_xprop_older_wm(
                "_NET_SUPPORTED = _NET_WM_NAME, _NET_WM_MOVERESIZE\nRESOURCE_MANAGER = \"Xft.dpi: 96\""
            ),
            Some(true)
        );
        assert_eq!(
            parse_xprop_older_wm("_NET_SUPPORTED = _NET_WM_NAME\n_MOTIF_WM_INFO = 0x2"),
            Some(false)
        );
        assert_eq!(
            parse_xprop_older_wm(
                "_XKB_RULES_NAMES = \"evdev\", \"pc105\", \"us\", \"\", \"\"\nRESOURCE_MANAGER = \"_MOTIF_WM_INFO\""
            ),
            None
        );
        assert_eq!(parse_xprop_older_wm(""), None);
    }

    #[test]
    fn reads_whether_it_moves_and_resizes_a_window_on_its_asking() {
        assert_eq!(
            parse_xprop_moves(
                "_NET_SUPPORTED = _NET_SUPPORTED, _NET_WM_NAME, _NET_WM_MOVERESIZE, _NET_ACTIVE_WINDOW"
            ),
            Some(true)
        );
        assert_eq!(
            parse_xprop_moves(
                "_NET_SUPPORTED(ATOM) = _NET_SUPPORTED, _NET_WM_NAME, _NET_ACTIVE_WINDOW"
            ),
            Some(false)
        );
        assert_eq!(
            parse_xprop_moves("_NET_SUPPORTED = _NET_WM_MOVERESIZE_CANCEL"),
            Some(false)
        );
        assert_eq!(
            parse_xprop_moves("_NET_SUPPORTED:  not found."),
            Some(false)
        );
        assert_eq!(parse_xprop_moves("xprop: unable to open display"), None);
    }

    #[test]
    fn reads_xprops_window_id_and_name() {
        let some = |text: &str| Some(text.to_string());
        assert_eq!(
            parse_xprop_window("_NET_SUPPORTING_WM_CHECK: window id # 0x1a00003\n"),
            some("0x1a00003")
        );
        assert_eq!(
            parse_xprop_window("_NET_SUPPORTING_WM_CHECK:  not found."),
            None
        );
        assert_eq!(
            parse_xprop_window("xprop: unable to open display ':0'"),
            None
        );
        assert_eq!(parse_xprop_name("_NET_WM_NAME = \"Xfwm4\""), some("Xfwm4"));
        assert_eq!(
            parse_xprop_name("_NET_WM_NAME(UTF8_STRING) = \"Mutter (Muffin)\""),
            some("Mutter (Muffin)")
        );
        assert_eq!(parse_xprop_name("_NET_WM_NAME:  not found."), None);
    }

    #[test]
    fn names_the_window_manager_forks_included() {
        let some = |text: &str| Some(text.to_string());
        assert_eq!(wm_from_name("Mutter (Muffin)"), some("muffin"));
        assert_eq!(wm_from_name("GNOME Shell"), some("mutter"));
        assert_eq!(wm_from_name("KWin"), some("kwin"));
        assert_eq!(wm_from_name("Xfwm4"), some("xfwm4"));
        assert_eq!(wm_from_name("Marco"), some("marco"));
        assert_eq!(wm_from_name("i3"), some("i3"));
        assert_eq!(wm_from_name("  "), None);
        assert_eq!(wm_from_name("\"; rm -rf ~"), some("rm-rf"));
    }

    #[test]
    fn wins_over_the_desktops_name_and_a_tiling_one_makes_the_session_tiling() {
        let xfce = linux(&[("XDG_CURRENT_DESKTOP", "XFCE"), ("XDG_SESSION_TYPE", "x11")]);
        let wm = |name: &str| MoreFacts {
            wm: Some(name.to_string()),
            ..MoreFacts::default()
        };
        let laid = with_facts(&xfce, &wm("xfwm4"));
        assert_eq!(
            (laid.family, laid.wm.as_deref()),
            (Family::Xfce, Some("xfwm4"))
        );
        let laid = with_facts(&xfce, &wm("i3"));
        assert_eq!(
            (laid.family, laid.wm.as_deref()),
            (Family::Tiling, Some("i3"))
        );
        // What couldn't be read leaves the fact as it was.
        let mut known = xfce.clone();
        known.wm = Some("xfwm4".to_string());
        assert_eq!(
            with_facts(&known, &MoreFacts::default()).wm.as_deref(),
            Some("xfwm4")
        );
    }

    /// The decision on this environment's desktop, after `tweak` has laid more facts over it.
    fn on(pairs: &[(&str, &str)], tweak: impl FnOnce(&mut DesktopFacts)) -> ChromeDecision {
        let mut facts = linux(pairs);
        tweak(&mut facts);
        decide_chrome(&facts)
    }

    fn plain_on(pairs: &[(&str, &str)]) -> ChromeDecision {
        on(pairs, |_| {})
    }

    fn wayland(desktop: &str) -> ChromeDecision {
        plain_on(&[
            ("XDG_CURRENT_DESKTOP", desktop),
            ("XDG_SESSION_TYPE", "wayland"),
        ])
    }

    fn x11(desktop: &str) -> ChromeDecision {
        plain_on(&[
            ("XDG_CURRENT_DESKTOP", desktop),
            ("XDG_SESSION_TYPE", "x11"),
        ])
    }

    #[test]
    fn keeps_a_macs_traffic_lights_and_draws_windows_caption_buttons() {
        let none = env_of(&[]);
        assert_eq!(
            decide_chrome(&facts_from_env("darwin", &none)),
            ChromeDecision::of(ChromeKind::Mac)
        );
        assert_eq!(
            decide_chrome(&facts_from_env("win32", &none)),
            ChromeDecision::drawn(ButtonsLook::Windows, None)
        );
    }

    #[test]
    fn draws_gnomes_buttons_on_gnome_and_the_desktops_whose_apps_draw_their_own_bars_x11_too() {
        assert_eq!(wayland("GNOME"), ADWAITA);
        assert_eq!(x11("GNOME"), ADWAITA);
        assert_eq!(wayland("Budgie:GNOME"), PLAIN);
        assert_eq!(x11("Pantheon"), PLAIN);
    }

    #[test]
    fn tunes_gnomes_look_for_its_version_and_theme() {
        let gnome = [("XDG_CURRENT_DESKTOP", "GNOME")];
        let ubuntu = [("XDG_CURRENT_DESKTOP", "ubuntu:GNOME")];
        assert_eq!(on(&gnome, |f| f.gnome_version = Some(3)).tone, Some(Legacy));
        assert_eq!(
            on(&gnome, |f| f.gnome_version = Some(47)).tone,
            Some(Adwaita)
        );
        assert_eq!(
            on(&ubuntu, |f| f.gtk_theme = Some("Yaru-dark".to_string())).tone,
            Some(ButtonsTone::Yaru)
        );
        assert_eq!(
            on(&gnome, |f| f.gtk_theme = Some("Adwaita".to_string())).tone,
            Some(Adwaita)
        );
    }

    #[test]
    fn draws_one_bar_on_every_stacking_desktop_that_would_frame_the_window_kdes_manner_on_the_qt_ones_gnomes_plain_on_the_rest()
     {
        assert_eq!(wayland("KDE"), KDE);
        assert_eq!(x11("KDE"), KDE);
        assert_eq!(x11("LXQt"), KDE);
        assert_eq!(wayland("LXQt"), KDE);
        assert_eq!(wayland("Deepin"), KDE);
        for desktop in [
            "XFCE",
            "MATE",
            "LXDE",
            "X-Cinnamon",
            "Unity",
            "openbox",
            "fluxbox",
            "icewm",
        ] {
            assert_eq!(x11(desktop), PLAIN, "{desktop}");
        }
        for desktop in ["X-Cinnamon", "COSMIC", "labwc", "wayfire", "XFCE"] {
            assert_eq!(wayland(desktop), PLAIN, "{desktop}");
        }
        // Wherever KWin runs, its manner.
        let xfce = [("XDG_CURRENT_DESKTOP", "XFCE"), ("XDG_SESSION_TYPE", "x11")];
        assert_eq!(on(&xfce, |f| f.wm = Some("kwin".to_string())), KDE);
    }

    #[test]
    fn keeps_the_systems_frame_only_where_an_x11_window_manager_cant_move_or_resize_a_frameless_window()
     {
        let xfce = [("XDG_CURRENT_DESKTOP", "XFCE"), ("XDG_SESSION_TYPE", "x11")];
        assert_eq!(on(&xfce, |f| f.wm_moves = Some(false)), FRAME);
        assert_eq!(
            on(&[("XDG_SESSION_TYPE", "x11")], |f| {
                f.wm = Some("evilwm".to_string());
                f.wm_moves = Some(false);
            }),
            FRAME
        );
        assert_eq!(
            on(&xfce, |f| f.wm_moves = Some(true)).kind,
            ChromeKind::Drawn
        );
        // Every Wayland compositor moves a window on its asking (xdg-shell), and a tiling one has no buttons whatever it says.
        let kde = [
            ("XDG_CURRENT_DESKTOP", "KDE"),
            ("XDG_SESSION_TYPE", "wayland"),
        ];
        assert_eq!(
            on(&kde, |f| f.wm_moves = Some(false)).kind,
            ChromeKind::Drawn
        );
        assert_eq!(
            on(&[("XDG_SESSION_TYPE", "x11")], |f| {
                f.wm = Some("i3".to_string());
                f.wm_moves = Some(false);
            }),
            BARE
        );
    }

    #[test]
    fn keeps_the_systems_frame_where_the_window_managers_double_click_was_set_to_do_something_else_than_maximize()
     {
        let kde = [
            ("XDG_CURRENT_DESKTOP", "KDE"),
            ("XDG_SESSION_TYPE", "wayland"),
        ];
        assert_eq!(on(&kde, |f| f.double_click_maximizes = Some(false)), FRAME);
        assert_eq!(on(&kde, |f| f.double_click_maximizes = Some(true)), KDE);
        assert_eq!(
            on(&[("XDG_SESSION_TYPE", "x11")], |f| {
                f.wm = Some("i3".to_string());
                f.double_click_maximizes = Some(false);
            }),
            BARE
        );
    }

    #[test]
    fn draws_gnomes_where_gnomes_window_manager_runs_under_another_desktops_name() {
        let xfce = [("XDG_CURRENT_DESKTOP", "XFCE"), ("XDG_SESSION_TYPE", "x11")];
        let decision = on(&xfce, |f| f.wm = Some("mutter".to_string()));
        assert_eq!(
            (decision.kind, decision.look),
            (ChromeKind::Drawn, Some(GnomeLook))
        );
    }

    #[test]
    fn draws_no_buttons_on_a_tiling_compositor() {
        for name in ["sway", "Hyprland", "i3", "river", "niri"] {
            assert_eq!(wayland(name), BARE, "{name}");
        }
        let kde = [("XDG_CURRENT_DESKTOP", "KDE"), ("XDG_SESSION_TYPE", "x11")];
        assert_eq!(on(&kde, |f| f.wm = Some("i3".to_string())), BARE);
    }

    #[test]
    fn draws_neutral_ones_on_a_desktop_it_doesnt_know() {
        assert_eq!(wayland("Foo"), PLAIN);
        assert_eq!(plain_on(&[("XDG_SESSION_TYPE", "x11")]), PLAIN);
        assert_eq!(
            on(&[("XDG_SESSION_TYPE", "x11")], |f| f.wm =
                Some("openbox".to_string())),
            PLAIN
        );
    }

    #[test]
    fn keeps_a_windows_frame_as_it_opened_framed_stays_framed_unframed_draws_its_desktops_buttons()
    {
        let kde = linux(&[
            ("XDG_CURRENT_DESKTOP", "KDE"),
            ("XDG_SESSION_TYPE", "wayland"),
        ]);
        assert_eq!(decide_for(&kde, true), FRAME);
        assert_eq!(decide_for(&kde, false), KDE);
        // The X11 window manager's word came after an unframed window opened: it draws its buttons still.
        let mut xfce = linux(&[("XDG_CURRENT_DESKTOP", "XFCE"), ("XDG_SESSION_TYPE", "x11")]);
        xfce.wm_moves = Some(false);
        assert_eq!(decide_for(&xfce, false), PLAIN);
        let gnome = linux(&[
            ("XDG_CURRENT_DESKTOP", "GNOME"),
            ("XDG_SESSION_TYPE", "wayland"),
        ]);
        assert_eq!(decide_for(&gnome, false), ADWAITA);
    }

    #[test]
    fn puts_them_where_each_desktop_does_gnome_close_alone_on_the_right_pantheon_close_left_and_maximize_right_unity_all_left()
     {
        assert_eq!(default_layout(Family::Gnome), lay(&[], &[Close]));
        assert_eq!(default_layout(Family::Pantheon), lay(&[Close], &[Maximize]));
        assert_eq!(
            default_layout(Family::Unity),
            lay(&[Close, Minimize, Maximize], &[])
        );
        assert_eq!(
            default_layout(Family::Mac),
            lay(&[Close, Minimize, Maximize], &[])
        );
    }

    #[test]
    fn puts_minimize_maximize_and_close_on_the_right_on_kde_and_every_other_desktop_that_does_and_one_it_doesnt_know()
     {
        let right = lay(&[], &[Minimize, Maximize, Close]);
        for family in [
            Family::Kde,
            Family::Xfce,
            Family::Mate,
            Family::Cinnamon,
            Family::Budgie,
            Family::Cosmic,
            Family::Lxqt,
            Family::Lxde,
            Family::Deepin,
            Family::Unknown,
            Family::Windows,
        ] {
            assert_eq!(default_layout(family), right, "{family:?}");
        }
        // The table has every family, and says what each one's default is.
        let table = default_layouts();
        assert_eq!(table.len(), FAMILIES.len());
        assert_eq!(table[&Family::Tiling], right);
        assert_eq!(table[&Family::Gnome], default_layout(Family::Gnome));
    }

    #[test]
    fn reads_each_desktops_layout_where_its_window_manager_keeps_it() {
        let where_ = |desktop: &str, session: &str, wm: Option<&str>| {
            let mut facts = linux(&[
                ("XDG_CURRENT_DESKTOP", desktop),
                ("XDG_SESSION_TYPE", session),
            ]);
            if let Some(wm) = wm {
                facts.wm = Some(wm.to_string());
            }
            layout_source(&facts)
        };
        use LayoutSource as S;
        assert_eq!(where_("GNOME", "wayland", None), Some(S::Gnome));
        assert_eq!(where_("Budgie:GNOME", "x11", None), Some(S::Gnome));
        assert_eq!(where_("Pantheon", "wayland", None), Some(S::Gnome));
        assert_eq!(where_("Unity", "x11", None), Some(S::Gnome));
        assert_eq!(where_("KDE", "wayland", None), Some(S::Kwin));
        assert_eq!(where_("X-Cinnamon", "x11", None), Some(S::Cinnamon));
        assert_eq!(where_("MATE", "x11", None), Some(S::Marco));
        assert_eq!(where_("XFCE", "x11", None), Some(S::Xfwm4));
        assert_eq!(where_("LXDE", "x11", None), Some(S::Openbox));
        assert_eq!(where_("LXQt", "x11", None), Some(S::Openbox));
        assert_eq!(where_("COSMIC", "wayland", None), Some(S::Cosmic));
        assert_eq!(where_("labwc", "wayland", None), Some(S::Labwc));
        assert_eq!(where_("wayfire", "wayland", None), Some(S::Wayfire));
        // The window manager, where something names it, over the desktop's own: LXQt on KWin, Xfce on Mutter.
        assert_eq!(where_("LXQt", "x11", Some("kwin")), Some(S::Kwin));
        assert_eq!(where_("XFCE", "x11", Some("mutter")), Some(S::Gnome));
        // Where it isn't known or read: the default stands.
        assert_eq!(where_("LXQt", "wayland", None), None);
        assert_eq!(where_("Deepin", "wayland", None), None);
        assert_eq!(where_("Foo", "wayland", None), None);
        assert_eq!(layout_source(&facts_from_env("win32", &env_of(&[]))), None);
    }

    #[test]
    fn reads_xfwm4s_letters_from_its_xfconf_file_the_titles_bar_between_the_sides() {
        let file = |value: &str| {
            format!(
                "<?xml version=\"1.0\"?>\n<channel name=\"xfwm4\" version=\"1.0\">\n  <property name=\"general\" type=\"empty\">\n    <property name=\"button_layout\" type=\"string\" value=\"{value}\"/>\n  </property>\n</channel>\n"
            )
        };
        assert_eq!(
            parse_xfwm_layout(&file("O|HMC")),
            Some(lay(&[], &[Minimize, Maximize, Close]))
        );
        assert_eq!(
            parse_xfwm_layout(&file("CHM|O")),
            Some(lay(&[Close, Minimize, Maximize], &[]))
        );
        assert_eq!(
            parse_xfwm_layout(&file("C|STHM")),
            Some(lay(&[Close], &[Minimize, Maximize]))
        );
        assert_eq!(parse_xfwm_layout(r#"<channel name="xfwm4"/>"#), None);
        assert_eq!(parse_xfwm_layout(&file("O|H|C")), None);
        assert_eq!(parse_xfwm_layout(&file("<script>")), None);
    }

    #[test]
    fn reads_openboxs_title_layout_the_label_between_the_sides() {
        let rc = |layout: &str| {
            format!(
                "<openbox_config><theme><name>Clearlooks</name><titleLayout>{layout}</titleLayout></theme></openbox_config>"
            )
        };
        assert_eq!(
            parse_openbox_layout(&rc("NLIMC")),
            Some(lay(&[], &[Minimize, Maximize, Close]))
        );
        assert_eq!(
            parse_openbox_layout(&rc("CIMLN")),
            Some(lay(&[Close, Minimize, Maximize], &[]))
        );
        assert_eq!(
            parse_openbox_layout(&rc("CMI")),
            Some(lay(&[Close, Maximize, Minimize], &[]))
        );
        assert_eq!(parse_openbox_layout("<openbox_config/>"), None);
        assert_eq!(parse_openbox_layout(&rc("N L C")), None);
    }

    #[test]
    fn reads_labwcs_titlebar_layout_in_gnomes_form_with_its_own_names() {
        let rc = |layout: &str| {
            format!(
                "<labwc_config><theme><titlebar>\n<layout>{layout}</layout>\n</titlebar></theme></labwc_config>"
            )
        };
        assert_eq!(
            parse_labwc_layout(&rc("icon:iconify,max,close")),
            Some(lay(&[], &[Minimize, Maximize, Close]))
        );
        assert_eq!(
            parse_labwc_layout(&rc("close,iconify:max")),
            Some(lay(&[Close, Minimize], &[Maximize]))
        );
        assert_eq!(
            parse_labwc_layout("<labwc_config><theme/></labwc_config>"),
            None
        );
        assert_eq!(parse_labwc_layout(&rc("close;max")), None);
    }

    #[test]
    fn reads_wayfires_button_order_all_on_the_right() {
        let ini = |text: &str| vec![parse_ini(text)];
        assert_eq!(
            wayfire_layout(&ini("[decoration]\nbutton_order = close maximize\n")),
            Some(lay(&[], &[Close, Maximize]))
        );
        assert_eq!(wayfire_layout(&ini("[core]\nplugins = decoration\n")), None);
    }

    #[test]
    fn reads_cosmics_shown_buttons_close_always_and_last() {
        assert_eq!(
            cosmic_layout(Some("true"), Some("true")),
            Some(lay(&[], &[Minimize, Maximize, Close]))
        );
        assert_eq!(
            cosmic_layout(Some("false\n"), None),
            Some(lay(&[], &[Maximize, Close]))
        );
        assert_eq!(
            cosmic_layout(None, Some("false")),
            Some(lay(&[], &[Minimize, Close]))
        );
        assert_eq!(cosmic_layout(None, None), None);
    }

    #[test]
    fn reads_each_side_in_order_as_the_portal_prints_it_or_bare() {
        assert_eq!(
            parse_gnome_layout("(<<'appmenu:minimize,maximize,close'>>,)"),
            Some(lay(&[], &[Minimize, Maximize, Close]))
        );
        assert_eq!(
            parse_gnome_layout("appmenu:close"),
            Some(lay(&[], &[Close]))
        );
        assert_eq!(
            parse_gnome_layout("<'close,minimize,maximize:'>"),
            Some(lay(&[Close, Minimize, Maximize], &[]))
        );
        assert_eq!(
            parse_gnome_layout("'close:maximize'"),
            Some(lay(&[Close], &[Maximize]))
        );
    }

    #[test]
    fn passes_over_what_isnt_a_button_and_draws_each_once() {
        assert_eq!(
            parse_gnome_layout("'icon,menu:spacer,close'"),
            Some(lay(&[], &[Close]))
        );
        assert_eq!(
            parse_gnome_layout("'close:close,minimize'"),
            Some(lay(&[Close], &[Minimize]))
        );
        assert_eq!(
            parse_gnome_layout("'constructor,__proto__:close'"),
            Some(lay(&[], &[Close]))
        );
        assert_eq!(parse_gnome_layout("'appmenu:'"), Some(lay(&[], &[])));
    }

    #[test]
    fn puts_everything_on_the_left_without_a_colon_as_gtk_does() {
        assert_eq!(
            parse_gnome_layout("'close,maximize'"),
            Some(lay(&[Close, Maximize], &[]))
        );
    }

    #[test]
    fn reads_nothing_from_what_isnt_a_layout() {
        assert_eq!(parse_gnome_layout("'a:b:c'"), None);
        assert_eq!(parse_gnome_layout("'close;rm'"), None);
        assert_eq!(
            parse_gnome_layout(
                "Error: GDBus.Error:org.freedesktop.portal.Error.NotFound: Requested setting not found"
            ),
            None
        );
        assert_eq!(parse_gnome_layout("(<<uint32 1>>,)"), None);
    }

    const KWINRC: &str = "
# KWin's own
[Compositing]
Backend=OpenGL

[org.kde.kdecoration2]
ButtonsOnLeft=XIA
ButtonsOnRight=HS
library=org.kde.kwin.aurorae
theme=__aurorae__svg__Sweet
";

    #[test]
    fn reads_kwins_buttons_by_letter_on_each_side() {
        assert_eq!(
            kwin_layout(&[parse_ini(KWINRC)]),
            lay(&[Close, Minimize, Maximize], &[])
        );
        assert_eq!(
            kwin_layout(&[parse_ini("[org.kde.kdecoration2]\nButtonsOnRight=IA_X\n")]),
            lay(&[], &[Minimize, Maximize, Close])
        );
    }

    #[test]
    fn takes_kwins_defaults_where_no_file_says_and_a_side_no_file_names() {
        assert_eq!(kwin_layout(&[]), lay(&[], &[Minimize, Maximize, Close]));
        assert_eq!(
            kwin_layout(&[parse_ini("[org.kde.kdecoration2]\nButtonsOnLeft=X\n")]),
            lay(&[Close], &[Minimize, Maximize])
        );
    }

    #[test]
    fn reads_the_cascade_the_persons_file_first_then_the_systems() {
        let system = parse_ini(
            "[org.kde.kdecoration2]\nButtonsOnLeft=X\nButtonsOnRight=IA\nlibrary=org.kde.oxygen\n",
        );
        let own = parse_ini("[org.kde.kdecoration2]\nButtonsOnRight=AX\n");
        let files = [own, system];
        // The left side is the system's (close), the right the person's (maximize, close): close shows once, where it comes first.
        assert_eq!(kwin_layout(&files), lay(&[Close], &[Maximize]));
        assert_eq!(
            kde_facts(&files, &[]),
            KdeFacts {
                kde_decoration: Some("org.kde.oxygen".to_string()),
                kde_color_scheme: None
            }
        );
    }

    #[test]
    fn reads_the_decoration_plugin_and_the_colour_scheme() {
        assert_eq!(
            kde_facts(
                &[parse_ini(KWINRC)],
                &[parse_ini("[General]\nColorScheme=BreezeDark\n")]
            ),
            KdeFacts {
                kde_decoration: Some("org.kde.kwin.aurorae".to_string()),
                kde_color_scheme: Some("BreezeDark".to_string()),
            }
        );
    }

    #[test]
    fn survives_malformed_files_no_group_broken_lines_flags_a_value_that_isnt_a_name() {
        let broken = parse_ini(
            "ButtonsOnLeft=X\n[org.kde.kdecoration2\n=nothing\nButtonsOnRight[$i]=X\n[General]\nColorScheme=<script>\n",
        );
        let files = [broken];
        assert_eq!(kwin_layout(&files), lay(&[], &[Minimize, Maximize, Close]));
        assert_eq!(kde_facts(&files, &files), KdeFacts::default());
        assert_eq!(
            kwin_layout(&[parse_ini("[org.kde.kdecoration2]\nButtonsOnRight[$i]=X\n")]),
            lay(&[], &[Close])
        );
        assert_eq!(parse_ini("\u{0}\u{1}garbage").len(), 0);
    }

    #[test]
    fn reads_gnome_shells_major_version() {
        assert_eq!(parse_shell_version("(<'46.2'>,)"), Some(46));
        assert_eq!(parse_shell_version("(<'3.38.6'>,)"), Some(3));
        assert_eq!(parse_shell_version("(<'50'>,)"), Some(50));
        assert_eq!(parse_shell_version("(<'beta'>,)"), None);
        assert_eq!(
            parse_shell_version("Error: GDBus.Error:org.freedesktop.DBus.Error.ServiceUnknown"),
            None
        );
    }

    #[test]
    fn reads_a_themes_name_and_nothing_that_isnt_one() {
        assert_eq!(
            parse_theme_name("(<<'Yaru-dark'>>,)"),
            Some("Yaru-dark".to_string())
        );
        assert_eq!(parse_theme_name("<'Adwaita'>"), Some("Adwaita".to_string()));
        assert_eq!(parse_theme_name("(<<''>>,)"), None);
        assert_eq!(parse_theme_name("(<<uint32 1>>,)"), None);
    }

    #[test]
    fn reads_the_portals_three_channels_and_its_saying_there_is_none() {
        let rgb = |r, g, b| Some(Some(Rgb { r, g, b }));
        assert_eq!(
            parse_portal_accent(
                "(<<(0.20784313725490197, 0.51764705882352946, 0.89411764705882357)>>,)"
            ),
            rgb(53, 132, 228)
        );
        assert_eq!(
            parse_portal_accent(", <(1.0, 0.0, 0.5)>)"),
            rgb(255, 0, 128)
        );
        assert_eq!(parse_portal_accent("(<<(-1.0, -1.0, -1.0)>>,)"), Some(None));
        assert_eq!(parse_portal_accent("(<<(1.5, 0.2, 0.2)>>,)"), Some(None));
        assert_eq!(
            parse_portal_accent("Error: GDBus.Error: No such interface"),
            None
        );
        assert_eq!(parse_portal_accent("(<<(0.1, 0.2)>>,)"), None);
    }

    #[test]
    fn reads_electrons_hex() {
        assert_eq!(
            parse_hex_accent("0078d4ff"),
            Some(Rgb {
                r: 0,
                g: 120,
                b: 212
            })
        );
        assert_eq!(
            parse_hex_accent("#3584e4"),
            Some(Rgb {
                r: 53,
                g: 132,
                b: 228
            })
        );
        assert_eq!(parse_hex_accent(""), None);
        assert_eq!(parse_hex_accent("blue"), None);
    }

    #[test]
    fn reads_and_writes_the_json_the_typescript_keeps() {
        // What the cache file holds: camelCase names, lowercase values, absent facts left out, no accent as null.
        let chrome = DesktopChrome {
            decision: ChromeDecision::drawn(GnomeLook, Some(ButtonsTone::Yaru)),
            family: Family::Gnome,
            layout: lay(&[], &[Close]),
            accent: Some(Rgb { r: 1, g: 2, b: 3 }),
        };
        let json = serde_json::json!({
            "kind": "drawn", "look": "gnome", "tone": "yaru", "family": "gnome",
            "layout": { "start": [], "end": ["close"] }, "accent": { "r": 1, "g": 2, "b": 3 },
        });
        assert_eq!(serde_json::to_value(&chrome).unwrap(), json);
        assert_eq!(
            serde_json::from_value::<DesktopChrome>(json).unwrap(),
            chrome
        );
        let bare = DesktopChrome {
            decision: BARE,
            accent: None,
            ..chrome
        };
        assert_eq!(
            serde_json::to_value(&bare).unwrap(),
            serde_json::json!({
                "kind": "bare", "family": "gnome", "layout": { "start": [], "end": ["close"] }, "accent": null,
            })
        );
        let mut facts = linux(&[("XDG_CURRENT_DESKTOP", "KDE"), ("KDE_SESSION_VERSION", "6")]);
        facts.wm_moves = Some(true);
        let json = serde_json::to_value(&facts).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "platform": "linux", "session": "unknown", "family": "kde", "wm": "kwin",
                "plasmaVersion": 6, "wmMoves": true,
            })
        );
        assert_eq!(serde_json::from_value::<DesktopFacts>(json).unwrap(), facts);
    }
}
