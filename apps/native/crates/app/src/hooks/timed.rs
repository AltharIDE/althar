//! How long a press takes to show (`timed <label>`, `took`): from the last press before a part shows otherwise than it
//! did, to the frame that shows it so. A press is counted from as its button is let go, before anything hears it, as in the
//! Electron app's driver, and the change read as the frame after it is about to be drawn, so what is said is never shorter
//! than what the person waits.

use std::sync::Mutex;
use std::time::Instant;

use gpui_kit::Window;
use gpui_kit::test::TestQueryExt as _;
use serde_json::{Value, json};

struct Timed {
    label: String,
    was: Option<String>,
    pressed: Option<Instant>,
    took: Option<f64>,
}

static TIMED: Mutex<Option<Timed>> = Mutex::new(None);

/// What the part by `label` holds, and whether it is pressed, as the last frame drew it.
fn holds(label: &str, window: &Window) -> Option<String> {
    let elements = window.elements();
    let part = (elements.iter())
        .find(|part| part.visible() && part.label().is_some_and(|said| *said == *label))?;
    Some(format!(
        "{:?} {:?} {:?}",
        part.value(),
        part.checked(),
        part.selected()
    ))
}

/// Times the next change of the part by `label`.
pub fn start(label: String, window: &mut Window) {
    let was = holds(&label, window);
    if let Ok(mut timed) = TIMED.lock() {
        *timed = Some(Timed {
            label,
            was,
            pressed: None,
            took: None,
        });
    }
    look(window);
}

/// Looks at each frame drawn from now on, until the part has changed after a press.
fn look(window: &mut Window) {
    window.on_next_frame(|window, _| {
        let Ok(mut held) = TIMED.lock() else {
            return;
        };
        let Some(timed) = held.as_mut().filter(|timed| timed.took.is_none()) else {
            return;
        };
        let now = holds(&timed.label, window);
        if let Some(pressed) = timed.pressed
            && now.is_some()
            && now != timed.was
        {
            timed.took = Some(pressed.elapsed().as_secs_f64() * 1000.);
            return;
        }
        drop(held);
        look(window);
    });
}

/// A button is about to be let go, on anything.
pub fn pressed() {
    if let Ok(mut timed) = TIMED.lock()
        && let Some(timed) = timed.as_mut().filter(|timed| timed.took.is_none())
    {
        timed.pressed = Some(Instant::now());
    }
}

/// How long it took, once it has changed.
pub fn took() -> Value {
    let took = (TIMED.lock().ok()).and_then(|timed| timed.as_ref().and_then(|timed| timed.took));
    json!({ "ms": took })
}
