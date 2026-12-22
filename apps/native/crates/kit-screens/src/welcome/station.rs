//! Where a tour page's scene is drawn (`Welcome/Station.tsx`), and the script it plays: moments since it came that change
//! its state the way Althar would.
//!
//! On the web every box and line of the scene is first traced in pencil, and the scene uncovered over the sketch. GPUI
//! gives no walk over what a tree draws to trace it from, and no clip in motion: the scene is there as its page arrives,
//! without its sketch.

use std::time::{Duration, Instant};

use althar_kit::{
    css::{El, Module, el},
    motion,
};
use gpui_kit::{App, ElementId, Task, Window};

static STYLES: Module = Module::new("screens/Welcome/Station.module.css");

/// The station round a scene, at its real size. It arrives uncovered.
pub fn station(scene: El) -> El {
    el(&STYLES, "station")
        .class(&STYLES, "instant")
        .attr("data-stop", "")
        .child(
            el(&STYLES, "content")
                .attr("aria-hidden", "true")
                .child(scene),
        )
}

struct Played {
    since: Instant,
    wake: Option<Task<()>>,
}

/// How many moments of a scene's script have passed (`useScene`): each comes its `waits` ms after the one before, once.
/// Instant, all of them have, as leaving the scene early or arriving with no motion shows how it ends.
pub fn played(
    id: impl Into<ElementId>,
    waits: &[u64],
    instant: bool,
    window: &mut Window,
    cx: &mut App,
) -> usize {
    let now = motion::now(cx);
    let state = window.use_keyed_state(id.into(), cx, |_, _| Played {
        since: now,
        wake: None,
    });
    if instant {
        return waits.len();
    }
    let elapsed = now.saturating_duration_since(state.read(cx).since);
    let mut at = Duration::ZERO;
    let mut passed = 0;
    for wait in waits {
        at += Duration::from_millis(*wait);
        if at > elapsed {
            break;
        }
        passed += 1;
    }
    let wake = (passed < waits.len()).then(|| {
        let timer = cx.background_executor().timer(at - elapsed);
        window.spawn(cx, async move |cx| {
            timer.await;
            cx.update(|window, _| window.refresh()).ok();
        })
    });
    state.update(cx, |played, _| played.wake = wake);
    passed
}
