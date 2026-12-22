//! The updates the person put aside in the bar's Updates, each until its next release (`features/updates/hidden.ts`): by
//! what it is (Althar's, the workspace's, its workers'), the release it offered then. This window's own, kept across
//! launches; a newer release than the one put aside shows again.

use serde_json::{Map, Value};

use crate::state::Saved;

const KEY: &str = "althar.updates.hidden";

/// What an update is of.
// kit: chrome/UpdateKind once the kit is a dependency without GPUI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    App,
    Workspace,
    Workers,
}

impl Kind {
    fn key(self) -> &'static str {
        match self {
            Kind::App => "app",
            Kind::Workspace => "workspace",
            Kind::Workers => "workers",
        }
    }
}

/// The release an update was put aside at, where it was.
pub fn hidden_at(saved: &Saved, kind: Kind) -> Option<String> {
    let kept = saved.get_json::<Map<String, Value>>(KEY)?;
    let at = |key: &str| kept.get(key)?.as_str().map(str::to_owned);
    // Put aside before workspaces were called so, the workspace's own update is kept as `home`.
    at(kind.key()).or_else(|| (kind == Kind::Workspace).then(|| at("home")).flatten())
}

/// Puts an update aside until a release newer than `version`, and keeps it.
pub fn hide(saved: &Saved, kind: Kind, version: &str) {
    let mut kept = saved
        .get_json::<Map<String, Value>>(KEY)
        .unwrap_or_default();
    kept.insert(kind.key().to_owned(), version.into());
    saved.set(KEY, Value::Object(kept).to_string());
}
