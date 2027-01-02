//! Rings and arcs as the web kit draws them with a border or an SVG circle's stroke: the spinner's ring, a progress
//! ring round an icon button's glyph, a countdown's. Drawn as filled polygons fine enough to read as round, where the
//! paint scale puts them: GPUI doesn't scale a path itself (apps/native/vendor/README.md, "What the patches don't do
//! yet"), so a ring in a pressed button is scaled with it here.

use std::f32::consts::{PI, TAU};

use gpui_kit::{Bounds, Hsla, PathBuilder, Pixels, Point, Window, point, px};

/// Points along a full turn: enough that a ring of a few pixels reads as a circle at any scale the kit draws at.
const STEPS: f32 = 96.;

fn at(centre: Point<Pixels>, radius: f32, angle: f32) -> Point<Pixels> {
    point(
        centre.x + px(radius * angle.cos()),
        centre.y + px(radius * angle.sin()),
    )
}

/// A sector of a ring centred at `centre`, between radii `inner` and `outer`, from angle `from` to `to`: radians,
/// clockwise from the right, as the screen's y runs down.
pub(crate) fn sector(
    centre: Point<Pixels>,
    inner: f32,
    outer: f32,
    from: f32,
    to: f32,
) -> Vec<Point<Pixels>> {
    let steps = ((to - from).abs() / TAU * STEPS).ceil().max(2.) as usize;
    let along = |step: usize| from + (to - from) * step as f32 / steps as f32;
    (0..=steps)
        .map(|step| at(centre, outer, along(step)))
        .chain((0..=steps).rev().map(|step| at(centre, inner, along(step))))
        .collect()
}

/// A disc: the round end of a stroke.
pub(crate) fn disc(centre: Point<Pixels>, radius: f32) -> Vec<Point<Pixels>> {
    (0..STEPS as usize)
        .map(|step| at(centre, radius, step as f32 / STEPS * TAU))
        .collect()
}

/// Fills `points` in `ink`, where the paint scale puts them.
pub(crate) fn fill(points: &[Point<Pixels>], ink: Hsla, window: &mut Window) {
    let scale = window.paint_scale();
    let mapped: Vec<Point<Pixels>> = points.iter().map(|at| scale.map_point(*at)).collect();
    let mut path = PathBuilder::fill();
    path.add_polygon(&mapped, true);
    if let Ok(path) = path.build() {
        window.paint_path(path, ink);
    }
}

/// A whole ring, between radii `inner` and `outer`: one path of two contours wound opposite ways, so it has no seam.
pub fn annulus(centre: Point<Pixels>, inner: f32, outer: f32, ink: Hsla, window: &mut Window) {
    let scale = window.paint_scale();
    let mut path = PathBuilder::fill();
    for (radius, way) in [(outer, 1.), (inner, -1.)] {
        for step in 0..STEPS as usize {
            let angle = way * step as f32 / STEPS * TAU;
            let point = scale.map_point(at(centre, radius, angle));
            match step {
                0 => path.move_to(point),
                _ => path.line_to(point),
            }
        }
        path.close();
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, ink);
    }
}

/// The middle of an SVG laid out in `bounds`, which Chromium draws from a whole pixel however its box lies.
pub fn middle(bounds: Bounds<Pixels>, window: &Window) -> Point<Pixels> {
    window.pixel_snap_bounds(bounds).center()
}

/// An SVG circle's stroke, `width` wide on the circle of `radius`, from the top round clockwise for `share` of a turn
/// (a circle turned `rotate(-90deg)` and dashed to that length), its ends round (`stroke-linecap: round`) or cut. A
/// share of 1 or more is the whole circle.
pub fn arc(
    centre: Point<Pixels>,
    radius: f32,
    width: f32,
    share: f32,
    round: bool,
    ink: Hsla,
    window: &mut Window,
) {
    let (inner, outer) = (radius - width / 2., radius + width / 2.);
    let from = -PI / 2.;
    if share >= 1. {
        annulus(centre, inner, outer, ink, window);
        return;
    }
    if share <= 0. {
        // A dash of no length draws nothing, its caps neither, as Chromium draws it.
        return;
    }
    let to = from + share * TAU;
    fill(&sector(centre, inner, outer, from, to), ink, window);
    if round {
        fill(&disc(at(centre, radius, from), width / 2.), ink, window);
        fill(&disc(at(centre, radius, to), width / 2.), ink, window);
    }
}
