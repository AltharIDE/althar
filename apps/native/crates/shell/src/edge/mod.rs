//! Where Althar shows while you work in another app (apps/desktop/src/main/edge/edge.ts): round the notch, as an island,
//! on a Mac whose screen has one; otherwise as its mark in the menu bar. This finds the notch AppKit tells of, decides
//! the place, says where the menu bar's sheet and the pointer are, asks whether the system shows a tray at all, and
//! names the mark's picture and the tray's menu. The choice itself is kept with the preferences.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::preferences::file;

/// Where Althar shows: round the notch, or as its mark in the menu bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EdgePlace {
    /// Round the notch; where Althar starts.
    #[default]
    Island,
    /// As its mark in the menu bar.
    Menu,
}

/// What the person's choice is kept under in desktop.json.
const KEPT: &str = "edge";

/// Where the person chose, out of `desktop.json`; where Althar starts for none, or what this version doesn't know.
pub fn read_edge(profile: &Path) -> EdgePlace {
    match file::read(profile).get(KEPT) {
        Some(file::Json::String(kept)) if kept == "menu" => EdgePlace::Menu,
        _ => EdgePlace::Island,
    }
}

/// Keeps the person's choice.
pub fn write_edge(profile: &Path, place: EdgePlace) -> std::io::Result<()> {
    let place = match place {
        EdgePlace::Island => "island",
        EdgePlace::Menu => "menu",
    };
    file::write_value(profile, KEPT, &Value::from(place))
}

/// A screen's notch, in Electron's points: its top left, from the primary screen's, and its size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Notch {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

/// A rectangle on the screens, in Electron's points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

/// A point on the screens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    /// Across.
    pub x: f64,
    /// Down.
    pub y: f64,
}

/// A width and a height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

/// Whether the pointer is on what the island draws: where it draws in its page, from where its window is now.
pub fn pointer_on(drawn: Rect, window: Rect, pointer: Point) -> bool {
    let left = window.x + drawn.x;
    let top = window.y + drawn.y;
    pointer.x >= left
        && pointer.x < left + drawn.width
        && pointer.y >= top
        && pointer.y < top + drawn.height
}

/// The island's window: room for it open, and for a call said beside the notch. Clicks go through what it doesn't draw.
pub const ISLAND: Size = Size {
    width: 600.0,
    height: 640.0,
};

/// How often the pointer is looked at, while there is an island: often enough to feel at once, rarely enough to cost
/// nothing.
pub const POINTER: Duration = Duration::from_millis(80);

/// How long focus settles, moving between Althar's windows, before the edge hears whether Althar is in front.
pub const FOCUS_SETTLE: Duration = Duration::from_millis(120);

/// Where the island's window goes: centred on the notch, from its top, which is in the menu bar. To the half point, a pixel
/// of every screen with a notch: an Air's is 179 points wide, and to the whole point, as Electron's goes, black shows for a
/// pixel past the notch.
pub fn island_bounds(notch: &Notch) -> Rect {
    Rect {
        x: round(2.0 * (notch.x + notch.width / 2.0 - ISLAND.width / 2.0)) / 2.0,
        y: round(notch.y),
        width: ISLAND.width,
        height: ISLAND.height,
    }
}

/// The notch's size as the island is drawn for it, in whole points: moved, the island keeps what it draws, and a
/// notch of another size (the screen scaled) is drawn afresh.
pub fn drawn_for(notch: &Notch) -> Size {
    Size {
        width: round(notch.width),
        height: round(notch.height),
    }
}

/// Which of `screens` the notch is on, and where the island's window goes on it, from that screen's own top left; none
/// where no screen holds it. For a toolkit that places a window from its screen's corner, as GPUI does.
pub fn island_on(notch: &Notch, screens: &[Rect]) -> Option<(usize, Rect)> {
    let on = screens.iter().position(|screen| {
        notch.x >= screen.x
            && notch.x + notch.width <= screen.x + screen.width
            && notch.y >= screen.y
            && notch.y + notch.height <= screen.y + screen.height
    })?;
    let bounds = island_bounds(notch);
    Some((
        on,
        Rect {
            x: bounds.x - screens[on].x,
            y: bounds.y - screens[on].y,
            ..bounds
        },
    ))
}

/// Where the island draws in its window, from how large it draws: centred at the top, as its own style puts it over
/// the notch its window is centred on.
pub fn island_drawn(size: Size) -> Rect {
    Rect {
        x: (ISLAND.width - size.width) / 2.0,
        y: 0.0,
        width: size.width,
        height: size.height,
    }
}

/// Whether Althar is in front, as the edge hears it: what its windows say, once they have said the same for
/// [`FOCUS_SETTLE`]. Moving between Althar's windows blurs one before the other has focus, so it settles first.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Front {
    /// What the edge goes by.
    settled: bool,
    /// What the windows last said, and since when.
    said: bool,
    since: Duration,
}

impl Front {
    /// Starts settled: what the windows say as the island is made, which it is shown or hidden by.
    pub fn starting(front: bool) -> Front {
        Front {
            settled: front,
            said: front,
            since: Duration::ZERO,
        }
    }

    /// What the windows say at `now` (counted from any one moment): whether Althar is in front, settled.
    pub fn hear(&mut self, front: bool, now: Duration) -> bool {
        if front != self.said {
            self.said = front;
            self.since = now;
        }
        if now.saturating_sub(self.since) >= FOCUS_SETTLE {
            self.settled = self.said;
        }
        self.settled
    }
}

/// How the island's window stands: whether it shows, and whether the pointer is on what it draws, when clicks land on
/// it rather than go through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IslandStands {
    /// Shown; hidden while one of Althar's windows is in front.
    pub visible: bool,
    /// The pointer is on what it draws: clicks land on it. Off it, they go through.
    pub pointed: bool,
}

/// How the island's window stands after a look: hidden, with clicks going through again so it comes back at rest,
/// while Althar is in front (`front`, settled); shown otherwise, and pointed at where the pointer is on what it draws
/// (`drawn` in its window, `window` where that is now), once it has shown for a look and says where it draws. Until
/// then it stays as it was.
pub fn island_after(
    was: IslandStands,
    front: bool,
    drawn: Option<Rect>,
    window: Rect,
    pointer: Point,
) -> IslandStands {
    if front {
        return IslandStands::default();
    }
    let pointed = match drawn {
        Some(drawn) if was.visible => pointer_on(drawn, window, pointer),
        _ => was.pointed,
    };
    IslandStands {
        visible: true,
        pointed,
    }
}

/// What decides where the menu bar's sheet goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SheetInput {
    /// The mark's place, where the system says it.
    pub mark: Option<Rect>,
    /// The screen's work area.
    pub work_area: Rect,
    /// The sheet's size.
    pub size: Size,
    /// The gap kept from the work area's edges.
    pub gap: f64,
    /// Whether this is a Mac.
    pub mac: bool,
}

/// JavaScript's `Math.round`: halves go up.
fn round(n: f64) -> f64 {
    (n + 0.5).floor()
}

/// Whether the sheet stands on the work area's foot, over a taskbar there: as it grows, its foot stays and its top rises.
pub fn sheet_at_foot(input: &SheetInput) -> bool {
    let area = input.work_area;
    let known = input.mark.filter(|mark| mark.width > 0.0);
    known.is_some_and(|m| !input.mac && m.y + m.height / 2.0 > area.y + area.height / 2.0)
}

/// Where the menu bar's sheet goes: beside the mark, kept on its screen's work area. On a Mac, just under the menu bar,
/// since the system may say the mark is a little off on a second screen; elsewhere above a taskbar at the foot and under
/// one at the top. Without the mark's place, at the top right.
pub fn sheet_bounds(input: &SheetInput) -> Rect {
    let SheetInput {
        mark,
        work_area,
        size,
        gap,
        ..
    } = *input;
    let height = size.height.min(work_area.height - 2.0 * gap);
    let known = mark.filter(|m| m.width > 0.0);
    let x = match known {
        Some(m) => m.x + m.width / 2.0 - size.width / 2.0,
        None => work_area.x + work_area.width - size.width,
    };
    let at_foot = sheet_at_foot(input);
    let low = work_area.x + gap;
    let high = work_area.x + work_area.width - size.width - gap;
    Rect {
        x: round(x.max(low).min(high)),
        y: round(if at_foot {
            work_area.y + work_area.height - height - gap
        } else {
            work_area.y + gap
        }),
        width: size.width,
        height,
    }
}

/// Where it shows: an island needs a notch to go round, so without one it is the menu bar, whatever was chosen.
pub fn edge_in(chosen: EdgePlace, notch: Option<&Notch>) -> EdgePlace {
    if notch.is_none() {
        EdgePlace::Menu
    } else {
        chosen
    }
}

/// Electron has no word for the notch, but each screen tells AppKit: the top of its safe area is the notch's height, and
/// the two areas either side of it end where the notch begins and ends. osascript reads them through JavaScript's bridge
/// to AppKit, with nothing to build and no permission to ask, in a few tenths of a second. Each screen comes back in
/// AppKit's terms: from the primary screen's bottom left, upwards.
pub const SCREENS: &str = "
ObjC.import('AppKit')
const all = $.NSScreen.screens
const out = []
for (let i = 0; i < all.count; i++) {
  const screen = all.objectAtIndex(i)
  const frame = screen.frame
  const left = screen.auxiliaryTopLeftArea
  const right = screen.auxiliaryTopRightArea
  out.push({
    frame: [frame.origin.x, frame.origin.y, frame.size.width, frame.size.height],
    top: screen.safeAreaInsets.top,
    left: [left.origin.x, left.size.width],
    right: [right.origin.x, right.size.width],
  })
}
JSON.stringify(out)
";

/// `value` as `length` finite numbers.
fn numbers(value: Option<&Value>, length: usize) -> Option<Vec<f64>> {
    let items = value?.as_array()?;
    if items.len() != length {
        return None;
    }
    items
        .iter()
        .map(|n| n.as_f64().filter(|n| n.is_finite()))
        .collect()
}

/// The first screen's notch from what osascript said, in Electron's points (from the primary screen's top left,
/// downwards), or none where no screen has one or what it said can't be read.
pub fn notch_in(said: &str, primary_height: f64) -> Option<Notch> {
    let screens: Value = serde_json::from_str(said).ok()?;
    for screen in screens.as_array()? {
        let (Some(frame), Some(top), Some(left), Some(right)) = (
            numbers(screen.get("frame"), 4),
            screen.get("top").and_then(Value::as_f64),
            numbers(screen.get("left"), 2),
            numbers(screen.get("right"), 2),
        ) else {
            continue;
        };
        if top <= 0.0 || left[1] <= 0.0 || right[1] <= 0.0 {
            continue;
        }
        let x = left[0] + left[1];
        let width = right[0] - x;
        if width <= 0.0 {
            continue;
        }
        return Some(Notch {
            x,
            y: primary_height - (frame[1] + frame[3]),
            width,
            height: top,
        });
    }
    None
}

/// Runs `program` with `args` for what it prints; fails where it can't be run, fails, or takes longer than `timeout`
/// (then it is killed).
fn run_for(program: &str, args: &[&str], timeout: Duration) -> Result<String, ()> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| ())?;
    let mut out = child.stdout.take().ok_or(())?;
    let reader = thread::spawn(move || {
        let mut said = Vec::new();
        let _ = out.read_to_end(&mut said);
        said
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() < timeout => thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let said = reader.join().map_err(|_| ())?;
    match status {
        Some(status) if status.success() => Ok(String::from_utf8_lossy(&said).into_owned()),
        _ => Err(()),
    }
}

/// Asks AppKit for the notch; none off a Mac, on a Mac without one, or if asking fails.
#[cfg(target_os = "macos")]
pub fn find_notch(primary_height: f64) -> Option<Notch> {
    let said = run_for(
        "osascript",
        &["-l", "JavaScript", "-e", SCREENS],
        Duration::from_secs(5),
    )
    .ok()?;
    notch_in(&said, primary_height)
}

/// Asks AppKit for the notch; none off a Mac, on a Mac without one, or if asking fails.
#[cfg(not(target_os = "macos"))]
pub fn find_notch(_primary_height: f64) -> Option<Notch> {
    None
}

/// The session bus's StatusNotifierWatcher, which Electron hands the mark to on Linux.
const WATCHER: &str = "org.kde.StatusNotifierWatcher";

/// What gdbus is asked, to know whether the watcher is there (and none is started for the asking).
pub const HAS_WATCHER: [&str; 9] = [
    "call",
    "--session",
    "--dest",
    "org.freedesktop.DBus",
    "--object-path",
    "/org/freedesktop/DBus",
    "--method",
    "org.freedesktop.DBus.NameHasOwner",
    WATCHER,
];

/// What gdbus is asked, to know whether a tray shows what the watcher holds.
pub const HAS_TRAY: [&str; 10] = [
    "call",
    "--session",
    "--dest",
    WATCHER,
    "--object-path",
    "/StatusNotifierWatcher",
    "--method",
    "org.freedesktop.DBus.Properties.Get",
    WATCHER,
    "IsStatusNotifierHostRegistered",
];

/// Whether gdbus printed a yes: `(true,)` from a method, `(<true>,)` from a property.
pub fn said_yes(said: &str) -> bool {
    let rest = said.trim().strip_prefix('(').unwrap_or("\0");
    let rest = rest.strip_prefix('<').unwrap_or(rest);
    let Some(rest) = rest.strip_prefix("true") else {
        return false;
    };
    let rest = rest.strip_prefix('>').unwrap_or(rest);
    rest == ",)"
}

/// Runs gdbus with `args`, for what it prints; fails where it can't be run, fails, or takes more than two seconds.
#[allow(clippy::result_unit_err)]
pub fn gdbus(args: &[&str]) -> Result<String, ()> {
    run_for("gdbus", args, Duration::from_secs(2))
}

/// Whether the system shows a tray, asked afresh: always on a Mac and on Windows, elsewhere as the session bus says; no
/// where it can't be asked. `ask` is [`gdbus`] in the app.
pub fn find_tray(platform: &str, ask: impl Fn(&[&str]) -> Result<String, ()>) -> bool {
    if platform == "darwin" || platform == "win32" {
        return true;
    }
    match ask(&HAS_WATCHER) {
        Ok(said) if said_yes(&said) => matches!(ask(&HAS_TRAY), Ok(said) if said_yes(&said)),
        _ => false,
    }
}

/// Says whether the system shows a tray, now and as that changes, on a thread of its own for as long as the app runs: on
/// Linux a panel may come or go, and nothing else says so; a Mac and Windows always have one.
pub fn follow_tray(changed: impl Fn(bool) + Send + 'static) {
    let _ = thread::Builder::new()
        .name("althar-tray".into())
        .spawn(move || {
            let platform = crate::attention::notify::platform();
            changed(find_tray(platform, gdbus));
            #[cfg(target_os = "linux")]
            {
                let mut last = None;
                let asks = || {
                    let now = find_tray(platform, gdbus);
                    if last.replace(now) != Some(now) {
                        changed(now);
                    }
                };
                // With no bus there is no tray to come.
                let _ = zbus::block_on(tray_changes(asks));
            }
        });
}

/// Calls `asks` each time what holds the tray comes or goes, or a panel that shows it does.
#[cfg(target_os = "linux")]
async fn tray_changes(mut asks: impl FnMut()) -> zbus::Result<()> {
    use futures_lite::StreamExt as _;
    use zbus::message::Type;
    use zbus::{Connection, MatchRule, MessageStream};

    let bus = Connection::session().await?;
    let signals = |rule: MatchRule<'static>| MessageStream::for_match_rule(rule, &bus, None);
    let watcher = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface("org.freedesktop.DBus")
        .member("NameOwnerChanged")
        .arg(0, WATCHER)
        .build()?;
    let panel = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(WATCHER)
        .build()?;
    // An icon that comes or goes is the watcher's to say too, and says nothing of whether there is a tray.
    let panel = signals(panel).await?.filter(|said| {
        said.as_ref().is_ok_and(|said| {
            said.header()
                .member()
                .is_some_and(|name| name.as_str().starts_with("StatusNotifierHost"))
        })
    });
    let mut changes = futures_lite::stream::or(signals(watcher).await?, panel);
    // One that came or went as the listening started.
    asks();
    while changes.next().await.is_some() {
        asks();
    }
    Ok(())
}

/// The mark's picture in resources/tray: a template on a Mac, light for a dark panel and dark for a light one elsewhere.
pub fn mark_file(platform: &str, dark: bool, yours: bool) -> String {
    let ink = if dark { "Light" } else { "Dark" };
    let yours = if yours { "Yours" } else { "" };
    let ink = if platform == "darwin" {
        "Template"
    } else {
        ink
    };
    format!("mark{yours}{ink}.png")
}

/// What a tray's menu item does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    /// Open Althar.
    Open,
    /// Quit Althar.
    Quit,
}

/// What the tray's menu holds off a Mac, where the mark itself may not take a click: open, what waits, quit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrayItem {
    /// An item that does something.
    Item {
        /// What it says.
        label: String,
        /// What it does.
        action: TrayAction,
    },
    /// A line between items.
    Separator,
}

/// The tray's menu, with what waits on the person if anything does.
pub fn tray_items(waiting: u64) -> Vec<TrayItem> {
    let said = &althar_words::words().main.app.edge;
    let open = TrayItem::Item {
        label: said.open.to_string(),
        action: TrayAction::Open,
    };
    let quit = TrayItem::Item {
        label: said.quit.to_string(),
        action: TrayAction::Quit,
    };
    if waiting == 0 {
        return vec![open, TrayItem::Separator, quit];
    }
    let label = said.waiting(waiting as f64);
    vec![
        open,
        TrayItem::Item {
            label,
            action: TrayAction::Open,
        },
        TrayItem::Separator,
        quit,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn keeps_where_the_person_chose_and_starts_round_the_notch() {
        let profile = tempfile::tempdir().unwrap();
        assert_eq!(read_edge(profile.path()), EdgePlace::Island);
        write_edge(profile.path(), EdgePlace::Menu).unwrap();
        assert_eq!(read_edge(profile.path()), EdgePlace::Menu);
        std::fs::write(profile.path().join("desktop.json"), r#"{"edge":"moon"}"#).unwrap();
        assert_eq!(read_edge(profile.path()), EdgePlace::Island);
    }

    /// What osascript says on a MacBook Air 15 with a 27-inch screen beside it.
    const AIR_AND_SCREEN: &str = r#"[
      {"frame":[0,0,1470,956],"top":32,"left":[0,646],"right":[825,645]},
      {"frame":[1470,499,2560,1440],"top":0,"left":[0,0],"right":[0,0]}]"#;

    fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn the_notch_is_where_appkit_says_in_electrons_points_from_the_primary_screens_top_left() {
        assert_eq!(
            notch_in(AIR_AND_SCREEN, 956.0),
            Some(Notch {
                x: 646.0,
                y: 0.0,
                width: 179.0,
                height: 32.0
            })
        );
        let below = r#"[{"frame":[0,-956,1470,956],"top":32,"left":[0,646],"right":[825,645]}]"#;
        assert_eq!(
            notch_in(below, 1440.0),
            Some(Notch {
                x: 646.0,
                y: 1440.0,
                width: 179.0,
                height: 32.0
            })
        );
    }

    #[test]
    fn the_notch_is_none_on_screens_without_one_or_in_what_cant_be_read() {
        let flat = r#"[{"frame":[0,0,2560,1440],"top":0,"left":[0,0],"right":[0,0]}]"#;
        assert_eq!(notch_in(flat, 1440.0), None);
        assert_eq!(notch_in("not json", 956.0), None);
        assert_eq!(notch_in("{}", 956.0), None);
        assert_eq!(notch_in(r#"[{"frame":[0,0],"top":32},null]"#, 956.0), None);
        let backwards = r#"[{"frame":[0,0,1470,956],"top":32,"left":[0,646],"right":[600,645]}]"#;
        assert_eq!(notch_in(backwards, 956.0), None);
    }

    #[test]
    fn the_notch_decides_the_island_without_one_it_is_the_menu_bar_whatever_was_chosen() {
        let notch = Notch {
            x: 646.0,
            y: 0.0,
            width: 179.0,
            height: 32.0,
        };
        assert_eq!(edge_in(EdgePlace::Island, Some(&notch)), EdgePlace::Island);
        assert_eq!(edge_in(EdgePlace::Menu, Some(&notch)), EdgePlace::Menu);
        assert_eq!(edge_in(EdgePlace::Island, None), EdgePlace::Menu);
    }

    #[test]
    fn the_island_is_pointed_at_by_where_it_draws_from_where_its_window_is_now() {
        let drawn = rect(61.0, 0.0, 478.0, 32.0);
        let at = |x, y| Point { x, y };
        let here = rect(436.0, 0.0, 600.0, 640.0);
        assert!(pointer_on(drawn, here, at(735.0, 12.0)));
        assert!(!pointer_on(drawn, here, at(735.0, 40.0)));
        // The screens changed and the window moved: the same page, somewhere else.
        let moved = rect(1906.0, -983.0, 600.0, 640.0);
        assert!(!pointer_on(drawn, moved, at(735.0, 12.0)));
        assert!(pointer_on(drawn, moved, at(2205.0, -970.0)));
    }

    const AIR: Notch = Notch {
        x: 646.0,
        y: 0.0,
        width: 179.0,
        height: 32.0,
    };

    #[test]
    fn the_islands_window_is_centred_on_the_notch_from_its_top() {
        assert_eq!(island_bounds(&AIR), rect(435.5, 0.0, 600.0, 640.0));
        // A notch between points: the window goes to the nearest half one.
        let between = Notch {
            x: 645.5,
            width: 180.0,
            ..AIR
        };
        assert_eq!(island_bounds(&between).x, 435.5);
        assert_eq!(
            drawn_for(&Notch {
                width: 178.5,
                height: 31.4,
                ..AIR
            }),
            Size {
                width: 179.0,
                height: 31.0
            }
        );
    }

    #[test]
    fn the_island_goes_on_whichever_screen_its_notch_is() {
        let alone = [rect(0.0, 0.0, 1470.0, 956.0)];
        let place = rect(435.5, 0.0, 600.0, 640.0);
        assert_eq!(island_on(&AIR, &alone), Some((0, place)));
        // The notched screen under a larger primary one, and to its left: its points are counted from the primary's.
        let below = Notch { y: 1440.0, ..AIR };
        let screens = [
            rect(0.0, 0.0, 2560.0, 1440.0),
            rect(0.0, 1440.0, 1470.0, 956.0),
        ];
        assert_eq!(island_on(&below, &screens), Some((1, place)));
        let beside = Notch {
            x: AIR.x - 1470.0,
            ..AIR
        };
        let screens = [
            rect(0.0, 0.0, 2560.0, 1440.0),
            rect(-1470.0, 0.0, 1470.0, 956.0),
        ];
        assert_eq!(island_on(&beside, &screens), Some((1, place)));
        // Its screen went between the asking and the placing.
        assert_eq!(island_on(&beside, &alone), None);
    }

    #[test]
    fn the_island_draws_centred_at_the_top_of_its_window() {
        let drawn = island_drawn(Size {
            width: 251.0,
            height: 32.0,
        });
        assert_eq!(drawn, rect(174.5, 0.0, 251.0, 32.0));
        // Over the notch its window is centred on, whether its width is odd or even.
        for width in [179.0, 180.0] {
            let notch = Notch { width, ..AIR };
            let window = island_bounds(&notch);
            assert_eq!(
                window.x + drawn.x + drawn.width / 2.0,
                notch.x + notch.width / 2.0
            );
        }
    }

    #[test]
    fn althar_is_in_front_once_its_windows_have_said_so_for_the_settle() {
        let ms = Duration::from_millis;
        let mut front = Front::default();
        assert!(!front.hear(false, ms(0)));
        // A window takes focus: heard once it has held.
        assert!(!front.hear(true, ms(80)));
        assert!(!front.hear(true, ms(160)));
        assert!(front.hear(true, ms(240)));
        // Moving between Althar's windows blurs one before the other has focus: never heard as leaving.
        assert!(front.hear(false, ms(320)));
        assert!(front.hear(true, ms(400)));
        assert!(front.hear(true, ms(480)));
        assert!(front.hear(true, ms(560)));
        // The person goes to another app.
        assert!(front.hear(false, ms(640)));
        assert!(!front.hear(false, ms(760)));
        // Made while Althar is in front, it starts there.
        let mut made = Front::starting(true);
        assert!(made.hear(true, ms(0)));
        assert!(made.hear(false, ms(80)));
        assert!(!made.hear(false, ms(200)));
    }

    #[test]
    fn the_island_hides_while_althar_is_in_front_and_takes_clicks_only_under_the_pointer() {
        let drawn = Some(rect(61.0, 0.0, 478.0, 32.0));
        let window = rect(436.0, 0.0, 600.0, 640.0);
        let on = Point { x: 735.0, y: 12.0 };
        let off = Point { x: 735.0, y: 40.0 };
        let hidden = IslandStands::default();
        // Shown as Althar leaves the front; pointed at only from the next look, once it shows.
        let shown = island_after(hidden, false, drawn, window, on);
        assert_eq!(
            shown,
            IslandStands {
                visible: true,
                pointed: false
            }
        );
        let pointed = island_after(shown, false, drawn, window, on);
        assert!(pointed.visible && pointed.pointed);
        // Off what it draws, clicks go through again.
        assert_eq!(island_after(pointed, false, drawn, window, off), shown);
        // Until it says where it draws, it stays as it was.
        assert_eq!(island_after(shown, false, None, window, on), shown);
        assert_eq!(island_after(pointed, false, None, window, off), pointed);
        // Althar comes to the front: hidden, and at rest, wherever the pointer is.
        assert_eq!(island_after(pointed, true, drawn, window, on), hidden);
    }

    fn sheet(mark: Option<Rect>, work_area: Rect, size: Size, mac: bool) -> Rect {
        sheet_bounds(&SheetInput {
            mark,
            work_area,
            size,
            gap: 6.0,
            mac,
        })
    }

    const SCREEN: Rect = Rect {
        x: 0.0,
        y: 25.0,
        width: 1440.0,
        height: 875.0,
    };
    const SIZE: Size = Size {
        width: 400.0,
        height: 420.0,
    };

    #[test]
    fn the_sheet_hangs_under_the_menu_bar_on_a_mac_under_the_mark_kept_on_the_screen() {
        let under = sheet(Some(rect(1100.0, -40.0, 30.0, 24.0)), SCREEN, SIZE, true);
        assert_eq!(under, rect(915.0, 31.0, 400.0, 420.0));
        assert_eq!(
            sheet(Some(rect(1420.0, 0.0, 20.0, 24.0)), SCREEN, SIZE, true).x,
            1034.0
        );
    }

    /// The sheet of a mark this far down the screen.
    fn at(y: f64, work_area: Rect, mac: bool) -> SheetInput {
        SheetInput {
            mark: Some(rect(1700.0, y, 24.0, 24.0)),
            work_area,
            size: SIZE,
            gap: 6.0,
            mac,
        }
    }

    #[test]
    fn the_sheet_stands_over_a_taskbar_at_the_foot_and_goes_under_one_at_the_top() {
        let foot = rect(0.0, 0.0, 1920.0, 1032.0);
        assert_eq!(
            sheet(Some(rect(1700.0, 1040.0, 24.0, 40.0)), foot, SIZE, false).y,
            606.0
        );
        assert!(sheet_at_foot(&at(1040.0, foot, false)));
        assert!(!sheet_at_foot(&at(1040.0, foot, true)));
        let top = Rect { y: 30.0, ..foot };
        assert_eq!(
            sheet(Some(rect(1700.0, 0.0, 24.0, 24.0)), top, SIZE, false).y,
            36.0
        );
        assert!(!sheet_at_foot(&at(0.0, top, false)));
    }

    #[test]
    fn the_sheet_goes_to_the_top_right_where_the_marks_place_is_unknown_and_is_never_taller_than_the_screen()
     {
        let tall = Size {
            width: 400.0,
            height: 2000.0,
        };
        assert_eq!(
            sheet(None, SCREEN, tall, false),
            rect(1034.0, 31.0, 400.0, 863.0)
        );
    }

    #[test]
    fn the_mark_is_a_light_one_on_a_dark_panel_a_dark_one_on_a_light_panel_and_a_template_on_a_mac()
    {
        assert_eq!(mark_file("linux", true, false), "markLight.png");
        assert_eq!(mark_file("win32", false, true), "markYoursDark.png");
        assert_eq!(mark_file("darwin", true, true), "markYoursTemplate.png");
        assert_eq!(mark_file("darwin", false, false), "markTemplate.png");
    }

    #[test]
    fn the_tray_has_a_menu_that_opens_says_what_waits_and_quits() {
        let labels = |waiting| {
            tray_items(waiting)
                .into_iter()
                .map(|item| match item {
                    TrayItem::Item { label, .. } => label,
                    TrayItem::Separator => "-".to_string(),
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(labels(0), ["Open Althar", "-", "Quit Althar"]);
        assert_eq!(
            tray_items(1)[1],
            TrayItem::Item {
                label: "1 thing waiting on you".into(),
                action: TrayAction::Open
            }
        );
        assert_eq!(labels(3)[1], "3 things waiting on you");
    }

    /// What a bus was asked, by method.
    type Asked = std::rc::Rc<RefCell<Vec<String>>>;

    /// A session bus as gdbus answers it: whether a StatusNotifierWatcher is there, and whether a tray shows what it
    /// holds; with what was asked.
    fn bus(watcher: bool, host: bool) -> (impl Fn(&[&str]) -> Result<String, ()>, Asked) {
        let asked = std::rc::Rc::new(RefCell::new(Vec::new()));
        let seen = asked.clone();
        let ask = move |args: &[&str]| {
            let at = args.iter().position(|a| *a == "--method").unwrap();
            let method = args[at + 1];
            seen.borrow_mut().push(method.to_string());
            if method == "org.freedesktop.DBus.NameHasOwner" {
                return Ok(format!("({watcher},)\n"));
            }
            if !watcher {
                return Err(());
            }
            Ok(format!("(<{host}>,)\n"))
        };
        (ask, asked)
    }

    #[test]
    fn the_tray_reads_gdbuss_yes_from_a_method_and_from_a_property() {
        assert!(said_yes("(true,)\n"));
        assert!(said_yes("(<true>,)"));
        assert!(!said_yes("(false,)"));
        assert!(!said_yes("(<false>,)"));
        assert!(!said_yes(
            "Error: GDBus.Error:org.freedesktop.DBus.Error.ServiceUnknown"
        ));
    }

    /// The watcher a panel's tray stands on.
    #[cfg(target_os = "linux")]
    struct Watcher(bool);

    #[cfg(target_os = "linux")]
    #[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
    impl Watcher {
        #[zbus(property)]
        fn is_status_notifier_host_registered(&self) -> bool {
            self.0
        }
    }

    /// On a session bus of its own, as `dbus-run-session -- cargo test -p althar-shell --lib a_tray -- --ignored` gives it.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "needs a session bus with no desktop on it"]
    fn a_tray_that_comes_or_goes_with_its_panel_is_said() {
        let (say, said) = std::sync::mpsc::channel();
        follow_tray(move |shows| {
            let _ = say.send(shows);
        });
        let hears = |wanted| {
            assert_eq!(said.recv_timeout(Duration::from_secs(10)), Ok(wanted));
        };
        hears(false);
        // As the listening starts, it is asked again and says the same.
        hears(false);
        let panel = zbus::block_on(async {
            zbus::connection::Builder::session()
                .serve_at("/StatusNotifierWatcher", Watcher(true))
                .name(WATCHER)
                .build()
                .await
        })
        .unwrap();
        hears(true);
        drop(panel);
        hears(false);
    }

    #[test]
    fn the_tray_is_always_there_on_a_mac_and_on_windows_without_asking() {
        let (ask, asked) = bus(false, false);
        assert!(find_tray("darwin", &ask));
        assert!(find_tray("win32", &ask));
        assert!(asked.borrow().is_empty());
    }

    #[test]
    fn the_tray_is_there_on_linux_where_the_bus_has_a_watcher_and_a_tray_shows_what_it_holds() {
        assert!(find_tray("linux", bus(true, true).0));
        // A watcher with nothing to show its marks.
        assert!(!find_tray("linux", bus(true, false).0));
    }

    #[test]
    fn the_tray_is_not_there_on_stock_gnome_which_has_no_watcher_and_none_is_started_for_the_asking()
     {
        let (ask, asked) = bus(false, false);
        assert!(!find_tray("linux", ask));
        assert_eq!(*asked.borrow(), ["org.freedesktop.DBus.NameHasOwner"]);
    }

    #[test]
    fn the_tray_is_not_there_where_the_bus_cant_be_asked() {
        assert!(!find_tray("linux", |_| Err(())));
    }
}
