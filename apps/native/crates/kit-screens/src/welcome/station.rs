//! Where a tour page's scene is drawn (`Welcome/Station.tsx`), and the script it plays: moments since it came that change
//! its state the way Althar would.
//!
//! On the web every box and line of the scene is first traced in pencil, and the scene uncovered over the sketch. GPUI
//! gives no walk over what a tree draws to trace it from: the scene is uncovered top to bottom as on the web, without
//! its sketch. The uncovering is worked out here (the engine draws no rounded `inset()`, and the sheet's frames have
//! one), without its wash of colour, which `saturate` gives and the engine doesn't draw.

use std::time::{Duration, Instant};

use althar_kit::{
    css::{El, Module, el},
    motion::{self, Timing},
};
use althar_tokens as tokens;
use gpui_kit::{App, ElementId, Task, Window};

static STYLES: Module = Module::new("screens/Welcome/Station.module.css");

/// How long a page's scene waits to be uncovered (`animation: uncover 900ms var(--ease-fold) 620ms both`), and how long
/// the sweep down it takes: its frames have it whole at 99%.
const WAITS: Duration = Duration::from_millis(620);
const UNCOVERS: Timing = Timing {
    duration: Duration::from_millis(891),
    easing: tokens::EASE_FOLD,
};

/// The station round a scene, at its real size. `id` is the page's own, so that each page is uncovered as it arrives;
/// `instant`, it arrives uncovered.
pub fn station(
    id: impl Into<ElementId>,
    scene: El,
    instant: bool,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let now = motion::now(cx);
    let since = window.use_keyed_state(id.into(), cx, |_, _| now);
    let elapsed = now.saturating_duration_since(*since.read(cx));
    let mut content = el(&STYLES, "content")
        .attr("aria-hidden", "true")
        .style("animation", "none")
        .child(scene);
    if !instant && elapsed < WAITS + UNCOVERS.duration {
        let shown = UNCOVERS.after(WAITS, elapsed);
        content = content.style(
            "clip-path",
            format!("inset(0 0 {}% 0)", (1. - shown) * 100.),
        );
        window.request_animation_frame();
    }
    el(&STYLES, "station").attr("data-stop", "").child(content)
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

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use althar_kit::css::El;
    use gpui_kit::{Context, IntoElement, Render, TestAppContext, VisualTestContext, Window};

    use super::station;

    struct Page(bool);

    impl Render for Page {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let scene = El::new()
                .style("width", "100px")
                .style("height", "100px")
                .style("background", "#ff0000");
            station("page", scene, self.0, window, cx)
        }
    }

    /// How much of the scene's ground is painted, down it.
    fn uncovered(cx: &mut VisualTestContext) -> f32 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let red = Some(gpui_kit::rgb(0xff0000).into());
        cx.update(|window, _| {
            (window.painted_quads().iter())
                .filter(|quad| quad.background.as_solid() == red)
                .map(|quad| {
                    quad.bounds
                        .intersect(&quad.content_mask.bounds)
                        .size
                        .height
                        .0
                })
                .fold(0., f32::max)
        })
    }

    #[gpui_kit::test]
    fn a_scene_is_uncovered_from_the_top_and_at_once_with_less_motion(app: &mut TestAppContext) {
        app.update(althar_kit::init);
        for instant in [false, true] {
            let (_, cx) = app.add_window_view(|_, _| Page(instant));
            let first = uncovered(cx);
            cx.executor().advance_clock(Duration::from_millis(1000));
            let midway = uncovered(cx);
            cx.executor().advance_clock(Duration::from_millis(1000));
            let whole = uncovered(cx);
            assert!(whole > 0.);
            if instant {
                assert_eq!(first, whole);
            } else {
                assert_eq!(first, 0.);
                assert!(midway > 0. && midway < whole, "{midway} of {whole}");
            }
        }
    }
}
