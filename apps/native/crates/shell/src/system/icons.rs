//! The icons the person can give Althar (apps/desktop/src/main/system/appIcons.ts, appIcon.ts, system.ts): each a
//! picture in apps/desktop/resources/icons. Cobalt is the one Althar starts with, and what any choice it can't show
//! falls back to, a season's once it is over among them. The choice is kept in desktop.json as `icon`.
//!
//! Only a Mac has a Dock to show it on: elsewhere Settings offers none (`chosen` is none), as Electron's main answers
//! none where `app.dock` isn't there. Putting it on the Dock (`NSApplication.applicationIconImage`) isn't done yet: the
//! choice is kept and read, and the Dock keeps the app's own icon. Unverified: no Mac runner.

use std::path::Path;

use jiff::Timestamp;
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::Value;

use crate::preferences::file::{self, Json};

pub const APP_ICONS: [&str; 12] = [
    "cobalt",
    "cobalt-dark",
    "paper",
    "ink",
    "solid",
    "solid-dark",
    "first-snow",
    "silent-night",
    "jumper",
    "fireside",
    "cranberry",
    "spruce",
];
pub const DEFAULT_APP_ICON: &str = "cobalt";
const CHRISTMAS: [&str; 6] = [
    "first-snow",
    "silent-night",
    "jumper",
    "fireside",
    "cranberry",
    "spruce",
];

/// Christmas 2026's icons leave on 15 January 2027, at the start of that day where the person is.
pub fn christmas_ends() -> Timestamp {
    TimeZone::system()
        .to_timestamp(date(2027, 1, 15).at(0, 0, 0, 0))
        .unwrap_or(Timestamp::MAX)
}

pub fn is_app_icon(value: &str) -> bool {
    APP_ICONS.contains(&value)
}

/// When a season's icon stops being offered; none for one offered always.
pub fn end_of(icon: &str) -> Option<Timestamp> {
    CHRISTMAS.contains(&icon).then(christmas_ends)
}

/// An icon Althar offers and shows at `now`: any of them but a season's that is over.
pub fn is_offered(icon: &str, now: Timestamp) -> bool {
    end_of(icon).is_none_or(|ends| now < ends)
}

/// What the Dock shows for what is kept: the icon where it is offered now, and Cobalt for anything else.
pub fn shown_icon(value: &Value, now: Timestamp) -> &'static str {
    value
        .as_str()
        .and_then(|icon| APP_ICONS.iter().find(|one| **one == icon))
        .filter(|icon| is_offered(icon, now))
        .copied()
        .unwrap_or(DEFAULT_APP_ICON)
}

/// The icon kept, or Cobalt where what is kept isn't an icon, or is a season's that is over.
pub fn read_app_icon(profile: &Path, now: Timestamp) -> &'static str {
    shown_icon(&file::read(profile).value("icon"), now)
}

/// Whether there is a Dock to show the icon on.
pub fn has_dock() -> bool {
    cfg!(target_os = "macos")
}

/// The icon chosen, for Settings; none where there is no Dock to show one on.
pub fn chosen(profile: &Path) -> Option<&'static str> {
    has_dock().then(|| read_app_icon(profile, Timestamp::now()))
}

/// Why an icon wasn't taken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IconRefused {
    /// Althar has no such icon, or no longer offers it.
    NoSuchIcon(String),
    NotKept(String),
}

/// Keeps a new icon, and whatever else the file holds; refused for one Althar doesn't offer now.
pub fn set_app_icon(profile: &Path, icon: &str, now: Timestamp) -> Result<(), IconRefused> {
    if !is_app_icon(icon) || !is_offered(icon, now) {
        return Err(IconRefused::NoSuchIcon(icon.to_owned()));
    }
    file::write(profile, "icon", Json::String(icon.to_owned()))
        .map_err(|error| IconRefused::NotKept(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_cobalt_until_one_is_chosen_or_when_what_is_kept_is_not_an_icon() {
        let dir = tempfile::tempdir().unwrap();
        let now = Timestamp::now();
        assert_eq!(read_app_icon(dir.path(), now), "cobalt");
        std::fs::write(
            dir.path().join("desktop.json"),
            r#"{"icon":"gingerbread","other":1}"#,
        )
        .unwrap();
        assert_eq!(read_app_icon(dir.path(), now), "cobalt");
        set_app_icon(dir.path(), "solid-dark", now).unwrap();
        assert_eq!(read_app_icon(dir.path(), now), "solid-dark");
        assert_eq!(
            serde_json::from_str::<Value>(
                &std::fs::read_to_string(dir.path().join("desktop.json")).unwrap()
            )
            .unwrap(),
            serde_json::json!({ "icon": "solid-dark", "other": 1 })
        );
        assert_eq!(
            set_app_icon(dir.path(), "cocoa", now),
            Err(IconRefused::NoSuchIcon("cocoa".into()))
        );
    }

    #[test]
    fn keeps_a_christmas_icon_until_15_january_2027_and_is_cobalt_for_it_from_then() {
        let ends = christmas_ends();
        let before = ends - jiff::SignedDuration::from_millis(1);
        let early = TimeZone::system()
            .to_timestamp(date(2026, 12, 1).at(0, 0, 0, 0))
            .unwrap();
        assert_eq!(shown_icon(&Value::from("cranberry"), early), "cranberry");
        assert_eq!(shown_icon(&Value::from("cranberry"), before), "cranberry");
        assert_eq!(shown_icon(&Value::from("cranberry"), ends), "cobalt");
        let offered: Vec<_> = APP_ICONS
            .iter()
            .filter(|icon| is_offered(icon, ends))
            .copied()
            .collect();
        assert_eq!(
            offered,
            [
                "cobalt",
                "cobalt-dark",
                "paper",
                "ink",
                "solid",
                "solid-dark"
            ]
        );
        assert!(APP_ICONS.iter().all(|icon| is_offered(icon, before)));
        assert_eq!(end_of("cobalt"), None);
        assert!(set_app_icon(tempfile::tempdir().unwrap().path(), "spruce", ends).is_err());
    }

    #[test]
    fn each_has_a_picture() {
        let icons = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../desktop/resources/icons");
        for icon in APP_ICONS {
            assert!(icons.join(format!("{icon}.png")).exists(), "{icon}");
        }
    }
}
