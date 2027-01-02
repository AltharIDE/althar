//! A store the runtime can't serve, as it says it (apps/desktop/src/main/runtimeProcess/storeFailure.ts): an update that
//! couldn't move it (what stopped, a migration or the copy before it, and where the copy from before the update is), or
//! a profile another runtime has open; and what was said. Every window shows it instead of opening, with the copy where
//! the person knows the place; showing it in the file manager goes through here, so a screen never holds the path.

use std::path::{MAIN_SEPARATOR, Path};

use serde::Serialize;

use crate::runtime::FromRuntime;

/// What stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Stopped {
    Moving,
    Copying,
    /// A newer Althar moved it on.
    Newer,
    /// Another Althar, or the command line, has the profile open.
    Held,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreFailure {
    pub stopped: Stopped,
    /// The copy's path; none where none was made.
    pub backup: Option<String>,
    pub reason: String,
    /// With `Newer`, the version that opened it last, where one said.
    pub version: Option<String>,
}

/// What a window shows of it: the copy where the person knows it, from ~.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ShownFailure {
    pub stopped: Stopped,
    pub backup: Option<String>,
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// The runtime's message as a failure; none for anything else, or a stop the app doesn't know.
pub fn store_failure_of(said: &FromRuntime) -> Option<StoreFailure> {
    match said {
        FromRuntime::ProfileInUse { reason } => Some(StoreFailure {
            stopped: Stopped::Held,
            backup: None,
            reason: reason.clone(),
            version: None,
        }),
        FromRuntime::StoreFailed {
            stopped,
            backup,
            reason,
            version,
        } => Some(StoreFailure {
            stopped: match stopped.as_str() {
                "moving" => Stopped::Moving,
                "copying" => Stopped::Copying,
                "newer" => Stopped::Newer,
                _ => return None,
            },
            backup: backup.clone(),
            reason: reason.clone(),
            version: version.clone(),
        }),
        _ => None,
    }
}

/// A path as the person knows the place: from ~ under their home (the runtime's `shownAt`).
pub fn shown_at(path: &str, home: &Path) -> String {
    let home = home.to_string_lossy();
    if path == home {
        return "~".to_owned();
    }
    match path.strip_prefix(&format!("{home}{MAIN_SEPARATOR}")) {
        Some(rest) => format!("~{MAIN_SEPARATOR}{rest}"),
        None => path.to_owned(),
    }
}

pub fn failure_for_window(failure: &StoreFailure, home: &Path) -> ShownFailure {
    ShownFailure {
        stopped: failure.stopped,
        backup: match failure.stopped {
            Stopped::Held | Stopped::Newer => None,
            _ => failure
                .backup
                .as_deref()
                .map(|backup| shown_at(backup, home)),
        },
        reason: failure.reason.clone(),
        version: failure.version.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_runtime_said_and_shows_the_copy_from_home() {
        let held = store_failure_of(&FromRuntime::ProfileInUse {
            reason: "open elsewhere".into(),
        })
        .unwrap();
        assert_eq!(held.stopped, Stopped::Held);
        // Paths as this computer writes them, its separator between their parts.
        let at = |path: &str| path.replace('/', std::path::MAIN_SEPARATOR_STR);
        let home = at("/home/ana");
        let home = Path::new(&home);
        let moving = store_failure_of(&FromRuntime::StoreFailed {
            stopped: "moving".into(),
            backup: Some(at("/home/ana/.local/share/althar/backup/store.db")),
            reason: "migration 18 failed".into(),
            version: None,
        })
        .unwrap();
        let shown = failure_for_window(&moving, home);
        let from_home = at("~/.local/share/althar/backup/store.db");
        assert_eq!(shown.backup.as_deref(), Some(from_home.as_str()));
        assert_eq!(
            serde_json::to_value(&shown).unwrap(),
            serde_json::json!({ "stopped": "moving", "backup": from_home, "reason": "migration 18 failed" })
        );
        assert_eq!(shown_at(&at("/home/anabel/x"), home), at("/home/anabel/x"));
        assert_eq!(shown_at(&at("/home/ana"), home), "~");
        assert!(
            store_failure_of(&FromRuntime::StoreFailed {
                stopped: "else".into(),
                backup: None,
                reason: "r".into(),
                version: None,
            })
            .is_none()
        );
        assert!(store_failure_of(&FromRuntime::RuntimeReady).is_none());
        let newer = store_failure_of(&FromRuntime::StoreFailed {
            stopped: "newer".into(),
            backup: None,
            reason: "at migration 131".into(),
            version: Some("0.15.0".into()),
        })
        .unwrap();
        let shown = failure_for_window(&newer, home);
        assert_eq!(shown.stopped, Stopped::Newer);
        assert_eq!(shown.version.as_deref(), Some("0.15.0"));
    }
}
