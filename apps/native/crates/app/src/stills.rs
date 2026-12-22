//! A picture of each version of a canvas as drawn, for its card (apps/desktop/src/main/canvases/views.ts's `keepStill`):
//! taken once, a moment after its page has drawn, and kept in the profile by its manifest. The window is told which there
//! are and draws them by their address ([`althar_window::shared::items::images::still_url`]), served with its pictures.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

use althar_web::web::Web;
use althar_web_view::CanvasPage;
use althar_window::shared::items::images::keep_still;
use base64::Engine as _;
use gpui_kit::{App, WeakEntity};
use serde_json::{Value, json};

/// How long after a version's page has drawn its picture is taken, so its boards have fitted.
const AFTER: Duration = Duration::from_millis(1_800);
/// How wide a card's picture is kept.
const WIDTH: f64 = 640.;
/// How long the page has to answer.
const ASKED: Duration = Duration::from_secs(10);

struct Stills {
    dir: PathBuf,
    /// The manifests kept, or being taken.
    taken: Mutex<HashSet<String>>,
}

static STILLS: OnceLock<Stills> = OnceLock::new();

fn is_manifest(name: &str) -> bool {
    name.len() == 64
        && name
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn at(dir: &Path, manifest: &str) -> PathBuf {
    dir.join(format!("{manifest}.jpg"))
}

/// Keeps them under the profile from now on, and tells the window of those kept before, read off this thread.
pub fn serve(profile: &Path) {
    let dir = profile.join("stills");
    let stills = STILLS.get_or_init(|| Stills {
        dir,
        taken: Mutex::default(),
    });
    std::thread::spawn(move || {
        for entry in std::fs::read_dir(&stills.dir)
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = entry.file_name();
            let Some(manifest) = name.to_str().and_then(|name| name.strip_suffix(".jpg")) else {
                continue;
            };
            if is_manifest(manifest) {
                lock(stills).insert(manifest.to_owned());
                keep_still(manifest);
            }
        }
    });
}

fn lock(stills: &Stills) -> std::sync::MutexGuard<'_, HashSet<String>> {
    stills.taken.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The kept picture of a version's bytes, by its manifest; none where none was kept.
pub fn read(manifest: &str) -> Option<Vec<u8>> {
    let stills = STILLS.get()?;
    is_manifest(manifest).then(|| std::fs::read(at(&stills.dir, manifest)).ok())?
}

/// Takes a picture of a version as its page shows, a moment from now, once a version.
pub fn take(page: WeakEntity<CanvasPage>, web: Web, manifest: String, cx: &mut App) {
    let Some(stills) = STILLS.get() else { return };
    if !is_manifest(&manifest) || !lock(stills).insert(manifest.clone()) {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(AFTER).await;
        let devtools = page
            .read_with(cx, |page, _| page.id())
            .ok()
            .flatten()
            .and_then(|id| web.devtools(id));
        let kept = match devtools {
            Some(devtools) => {
                let into = at(&stills.dir, &manifest);
                cx.background_executor()
                    .spawn(async move {
                        let size = devtools.call(
                            "Runtime.evaluate",
                            json!({ "expression": "[innerWidth, innerHeight, devicePixelRatio]", "returnByValue": true }),
                            ASKED,
                        )?;
                        let clip = clip_of(&size["result"]["value"]).ok_or("the page has no size")?;
                        let shot = devtools.call(
                            "Page.captureScreenshot",
                            json!({ "format": "jpeg", "quality": 80, "clip": clip }),
                            ASKED,
                        )?;
                        let bytes = base64::engine::general_purpose::STANDARD
                            .decode(shot["data"].as_str().unwrap_or_default())
                            .ok()
                            .filter(|bytes| !bytes.is_empty())
                            .ok_or("nothing was drawn")?;
                        std::fs::create_dir_all(into.parent().ok_or("nowhere to keep it")?)
                            .and_then(|()| std::fs::write(&into, bytes))
                            .map_err(|why| why.to_string())
                    })
                    .await
                    .is_ok()
            }
            None => false,
        };
        // One not taken is taken the next time the version is drawn.
        if kept {
            keep_still(&manifest);
        } else {
            lock(stills).remove(&manifest);
        }
    })
    .detach();
}

/// The whole of a view of this size, as wide as a card's picture at most.
fn clip_of(size: &Value) -> Option<Value> {
    let side = |at: usize| size[at].as_f64().filter(|side| *side > 0.);
    let (width, height, ratio) = (side(0)?, side(1)?, side(2)?);
    let scale = (WIDTH / (width * ratio)).min(1.);
    Some(json!({ "x": 0, "y": 0, "width": width, "height": height, "scale": scale }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_no_wider_than_a_cards_and_of_a_view_with_a_size_alone() {
        let clip = clip_of(&json!([1280, 800, 2])).unwrap();
        assert_eq!(clip["scale"], 0.25);
        assert_eq!(clip_of(&json!([320, 200, 1])).unwrap()["scale"], 1.0);
        assert_eq!(clip_of(&json!([0, 800, 1])), None);
        assert!(is_manifest(&"a".repeat(64)));
        assert!(!is_manifest("../secrets"));
    }
}
