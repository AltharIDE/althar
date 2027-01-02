//! Where a tour page's scene is drawn (`Welcome/Station.tsx`), and the script it plays: moments since it came that change
//! its state the way Althar would.
//!
//! Every box and line of the scene is first traced in pencil, top to bottom, and the scene uncovered over the sketch.
//! The web measures its elements for it; here they are what the scene paints ([`Window::start_trace`]), clipped out of
//! sight or not. The uncovering is worked out here (the engine draws no rounded `inset()`, and the sheet's frames have
//! one), without its wash of colour, which `saturate` gives and the engine doesn't draw.

use std::time::{Duration, Instant};

use althar_kit::{
    ActiveTheme as _,
    css::{El, Module, el},
    motion::{self, Timing},
    theme::colour,
};
use althar_tokens as tokens;
use gpui_kit::{
    App, Bounds, ContentMask, ElementId, Hsla, PathBuilder, Pixels, Styled as _, Task, Traced,
    Window, canvas, fill, point, px, size,
};

static STYLES: Module = Module::new("screens/Welcome/Station.module.css");

/// How long a page's scene waits to be uncovered (`animation: uncover 900ms var(--ease-fold) 620ms both`), and how long
/// the sweep down it takes: its frames have it whole at 99%.
const WAITS: Duration = Duration::from_millis(620);
const UNCOVERS: Timing = Timing {
    duration: Duration::from_millis(891),
    easing: tokens::EASE_FOLD,
};

/// The pencil's strokes (`animation: pencil 520ms var(--ease) var(--d) forwards`), and how far down and along the
/// sheet each starts (`--d`).
const DRAWS: Timing = Timing {
    duration: Duration::from_millis(520),
    easing: tokens::EASE,
};
const DOWN_MS: f32 = 620.;
const ALONG_MS: f32 = 120.;
/// No more is traced than this, and nothing smaller.
const MAX_SHAPES: usize = 180;
const LEAST_BOX: f32 = 8.;
const LEAST_LINE: f32 = 4.;
/// How far past the sheet its strokes still show (`inset(-40px)`), and how thick a line of words is drawn.
const REACH: f32 = 40.;
const WORDS: f32 = 2.5;

/// What the sketch traces of what was painted, from `origin`: its boxes, each once, and then its lines.
fn shapes(traced: Vec<Traced>, origin: gpui_kit::Point<Pixels>) -> Vec<Traced> {
    let mut shapes: Vec<Traced> = Vec::new();
    for text in [false, true] {
        for one in traced.iter().filter(|one| one.text == text) {
            let (width, height) = (
                f32::from(one.bounds.size.width),
                f32::from(one.bounds.size.height),
            );
            let too_small = match text {
                true => width < LEAST_LINE,
                false => width < LEAST_BOX || height < LEAST_BOX,
            };
            let again = shapes.iter().any(|had| {
                had.text == text
                    && had.bounds.origin == one.bounds.origin - origin
                    && had.bounds.size == one.bounds.size
            });
            if !too_small && !again && shapes.len() < MAX_SHAPES {
                shapes.push(Traced {
                    bounds: Bounds::new(one.bounds.origin - origin, one.bounds.size),
                    radius: one.radius.min(px(14.)),
                    text,
                });
            }
        }
    }
    shapes
}

/// The outline of a box as an SVG `<rect rx>` draws it, clockwise from after its first corner.
fn outline(bounds: Bounds<Pixels>, radius: f32) -> Vec<(f32, f32)> {
    let (x, y) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let r = radius.min(w / 2.).min(h / 2.).max(0.);
    let mut points = vec![(x + r, y)];
    // Each corner's centre, and the quarter turn it starts at.
    let corners = [
        (x + w - r, y + r, 3),
        (x + w - r, y + h - r, 0),
        (x + r, y + h - r, 1),
        (x + r, y + r, 2),
    ];
    for (cx, cy, quarter) in corners {
        for step in 0..=6 {
            let angle = (quarter as f32 + step as f32 / 6.) * std::f32::consts::FRAC_PI_2;
            points.push((cx + r * angle.cos(), cy + r * angle.sin()));
        }
    }
    points.push((x + r, y));
    points
}

/// The first `share` of a line through `points`, by its length.
fn so_far(points: &[(f32, f32)], share: f32) -> Vec<(f32, f32)> {
    let long = |a: (f32, f32), b: (f32, f32)| (b.0 - a.0).hypot(b.1 - a.1);
    let mut left = share
        * points
            .windows(2)
            .map(|pair| long(pair[0], pair[1]))
            .sum::<f32>();
    let mut drawn = vec![points[0]];
    for pair in points.windows(2) {
        let length = long(pair[0], pair[1]);
        if length >= left {
            let part = if length > 0. { left / length } else { 0. };
            let (a, b) = (pair[0], pair[1]);
            drawn.push((a.0 + (b.0 - a.0) * part, a.1 + (b.1 - a.1) * part));
            break;
        }
        left -= length;
        drawn.push(pair[1]);
    }
    drawn
}

/// Draws the sketch of `shapes`, `sheet` being the scene's box, as far as the pencil has got and as far as the sweep
/// that uncovers the scene has left it.
fn sketch(
    shapes: &[Traced],
    sheet: Bounds<Pixels>,
    elapsed: Duration,
    window: &mut Window,
    cx: &mut App,
) {
    let theme = cx.theme().tokens;
    let (edge, words): (Hsla, Hsla) = (colour(theme.t_2), colour(theme.t_3));
    let words = words.opacity(0.55);
    let (wide, tall) = (f32::from(sheet.size.width), f32::from(sheet.size.height));
    let wiped = -REACH + (tall + REACH) * UNCOVERS.after(WAITS, elapsed);
    let left = Bounds::new(
        sheet.origin + point(px(-REACH), px(wiped)),
        size(px(wide + 2. * REACH), px((tall + REACH - wiped).max(0.))),
    );
    window.with_content_mask(Some(ContentMask { bounds: left }), |window| {
        for shape in shapes {
            let (x, y) = (
                f32::from(shape.bounds.origin.x),
                f32::from(shape.bounds.origin.y),
            );
            let after = y / tall.max(1.) * DOWN_MS + x / wide.max(1.) * ALONG_MS;
            let drawn = DRAWS.after(Duration::from_secs_f32(after.max(0.) / 1000.), elapsed);
            if drawn <= 0. {
                continue;
            }
            let bounds = Bounds::new(sheet.origin + shape.bounds.origin, shape.bounds.size);
            if shape.text {
                // A line along the words, its ends round.
                let width = f32::from(bounds.size.width) * drawn;
                let at = bounds.origin
                    + point(px(-WORDS / 2.), bounds.size.height * 0.62 - px(WORDS / 2.));
                let line = Bounds::new(at, size(px(width + WORDS), px(WORDS)));
                window.paint_quad(fill(line, words).corner_radii(px(WORDS / 2.)));
                continue;
            }
            let inner = Bounds::new(
                bounds.origin + point(px(0.5), px(0.5)),
                size(bounds.size.width - px(1.), bounds.size.height - px(1.)),
            );
            let points = so_far(&outline(inner, f32::from(shape.radius)), drawn);
            let mut path = PathBuilder::stroke(px(1.));
            path.move_to(point(px(points[0].0), px(points[0].1)));
            for (x, y) in &points[1..] {
                path.line_to(point(px(*x), px(*y)));
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, edge);
            }
        }
    });
}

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
        .scripted("content", 0)
        .attr("aria-hidden", "true")
        .style("animation", "none")
        .child(scene);
    let station = el(&STYLES, "station").attr("data-stop", "");
    if instant || elapsed >= WAITS + UNCOVERS.duration {
        return station.child(content);
    }
    let shown = UNCOVERS.after(WAITS, elapsed);
    content = content.style(
        "clip-path",
        format!("inset(0 0 {}% 0)", (1. - shown) * 100.),
    );
    window.request_animation_frame();
    let trace = canvas(|_, _, _| {}, |_, _, window, _| window.start_trace()).absolute();
    // Over the scene's own box, which the station is as large as.
    let pencil = canvas(
        |_, _, _| {},
        move |sheet, _, window, cx| {
            let traced = window.end_trace();
            sketch(&shapes(traced, sheet.origin), sheet, elapsed, window, cx);
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();
    station.element(trace).child(content).element(pencil)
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

    use gpui_kit::{Bounds, Traced, point, px, size};

    use super::{shapes, so_far, station};

    struct Page(bool);

    impl Render for Page {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let scene = El::new()
                .style("width", "100px")
                .style("height", "100px")
                .style("background", "#ff0000")
                .child(El::new().text("words"));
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

    #[test]
    fn the_sketch_traces_each_box_once_then_the_lines_and_nothing_too_small() {
        let one = |x: f32, w: f32, h: f32, text| Traced {
            bounds: Bounds::new(point(px(x), px(10.)), size(px(w), px(h))),
            radius: px(20.),
            text,
        };
        let traced = vec![
            one(30., 40., 12., true),
            one(10., 100., 40., false),
            one(10., 100., 40., false),
            one(10., 6., 40., false),
            one(10., 2., 12., true),
        ];
        let drawn = shapes(traced, point(px(10.), px(10.)));
        assert_eq!(
            drawn
                .iter()
                .map(|one| (one.text, f32::from(one.bounds.origin.x)))
                .collect::<Vec<_>>(),
            [(false, 0.), (true, 20.)]
        );
        assert_eq!(drawn[0].radius, px(14.));
    }

    #[test]
    fn a_stroke_is_drawn_along_its_length() {
        let corner = [(0., 0.), (10., 0.), (10., 10.)];
        assert_eq!(so_far(&corner, 0.25), [(0., 0.), (5., 0.)]);
        assert_eq!(so_far(&corner, 0.75), [(0., 0.), (10., 0.), (10., 5.)]);
        assert_eq!(so_far(&corner, 1.), corner);
    }

    /// The strokes of the sketch, and the lines of words it draws, at the last frame.
    fn pencilled(cx: &mut VisualTestContext) -> (usize, usize) {
        cx.update(|window, _| {
            let words = (window.painted_quads().iter())
                .filter(|quad| quad.bounds.size.height.0 == super::WORDS * window.scale_factor())
                .filter(|quad| !quad.bounds.intersect(&quad.content_mask.bounds).is_empty())
                .count();
            (window.painted_paths(), words)
        })
    }

    #[gpui_kit::test]
    fn a_scene_is_sketched_in_pencil_before_it_is_uncovered(app: &mut TestAppContext) {
        app.update(althar_kit::init);
        let (_, cx) = app.add_window_view(|_, _| Page(false));
        uncovered(cx);
        assert_eq!(pencilled(cx).0, 0);
        cx.executor().advance_clock(Duration::from_millis(500));
        uncovered(cx);
        let (boxes, words) = pencilled(cx);
        assert_eq!((boxes, words > 0), (1, true));
        cx.executor().advance_clock(Duration::from_millis(1100));
        uncovered(cx);
        assert_eq!(pencilled(cx).0, 0);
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
