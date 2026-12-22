//! The pictures the app keeps of the pages and boards of artifacts as it last drew them, a version's by its manifest: what
//! an artifact's card, its place in a thread and its tile on the board show. One not drawn yet has none, and shows the
//! drawing of its kind. A picture is its own.

use std::collections::HashSet;
use std::sync::{Mutex, MutexGuard, PoisonError};

use althar_contract::{CanvasKind, CanvasVersionFacts};
use gpui_kit::SharedString;

use super::images::{PICTURE_SCHEME, picture_url};

/// The versions a picture is kept of, by their manifests.
static KEPT: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn kept() -> MutexGuard<'static, Option<HashSet<String>>> {
    KEPT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Says a picture is kept of each of these versions from now on.
pub fn keeps(manifests: impl IntoIterator<Item = String>) {
    kept().get_or_insert_default().extend(manifests);
}

/// Whether one is kept of a version.
pub fn is_kept(manifest: &str) -> bool {
    kept().as_ref().is_some_and(|all| all.contains(manifest))
}

/// The address of the picture an artifact's latest version is shown by; none where there is none.
pub fn picture_of(latest: &CanvasVersionFacts) -> Option<SharedString> {
    match latest.kind {
        CanvasKind::Picture => Some(picture_url(&latest.entry_sha256, true).into()),
        CanvasKind::Html | CanvasKind::Boards if is_kept(&latest.manifest) => {
            Some(format!("{PICTURE_SCHEME}://still/{}", latest.manifest).into())
        }
        _ => None,
    }
}
