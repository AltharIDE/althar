//! `thread/Canvas/ArtifactDrawing`: an artifact while its chat draws the first version, and nothing is published yet
//! (ADR-104): boards printed in the halftone of Althar's mark, and rings going out from its cobalt point across them,
//! the boards glinting as each passes. Its room's canvas shows it large, with what it is under the boards; the thread
//! that started it shows it small in its picture.
//!
//! It lays itself out again whenever its place changes size, and carries on from where it was: a row of boards where
//! the place is wide, two by two where it is tall, its dots scaled to the boards, the words under them. With motion
//! reduced it is still: the boards, a ring half way out. Decoration, but for its words.
//!
//! Not yet as the web's:
//! - the web draws to a `<canvas>`, at most thirty times a second, the boards from a picture of their own; here every
//!   dot is a round quad drawn each frame the window draws, which comes to the same picture: a dot a ring passes over
//!   is drawn over the one the boards' picture has, as there;
//! - while the gallery holds loops at their start to capture, it shows its still (the boards set, a ring half way
//!   out), where the web's capture shows whatever frame its script had reached: at its own start nothing is drawn
//!   but the point;
//! - its place is measured as it is drawn, so its words come with the frame after the first, as the web's come with
//!   its first effect; their width (`min(420px, calc(100% - 40px))`) is worked out here, from that measure;
//! - the web's `text` override is not carried.

use std::{cell::RefCell, rc::Rc};

use althar_kit::{
    ActiveTheme as _,
    css::{El, Module, el},
    foundations::loops,
    theme::colour,
};
use althar_words::words;
use gpui_kit::{
    App, Bounds, ElementId, Hsla, IntoElement, Pixels, RenderOnce, SharedString, Styled as _,
    Window, canvas, fill, point, prelude::FluentBuilder as _, px, size,
};
use serde::Deserialize;

static STYLES: Module = Module::new("thread/Canvas/ArtifactDrawing.module.css");

/// Large in the artifact's room, with its words; small in a thread's picture, without.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ArtifactDrawingScale {
    #[default]
    Room,
    Card,
}

/// What a story's JSON gives a drawing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ArtifactDrawingProps {
    pub scale: ArtifactDrawingScale,
    /// In the room: what it is.
    pub title: Option<SharedString>,
    /// In the room: what is over its title, where the consumer says it its own way.
    pub kicker: Option<SharedString>,
    /// Still whatever the system says, as a screenshot wants it.
    pub still: bool,
}

/// A box of the place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// A dot of a screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    pub x: f64,
    pub y: f64,
    pub r: f64,
    /// How far from the point, 0 to 1 of the furthest.
    pub d: f64,
}

/// The cobalt point the rings go out from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Centre {
    pub x: f64,
    pub y: f64,
    pub r: f64,
}

/// Where everything goes in a place of a size, worked out again only as it changes.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawingPlan {
    pub width: f64,
    pub height: f64,
    pub scale: ArtifactDrawingScale,
    pub boards: Vec<Rect>,
    pub pitch: f64,
    pub point: Centre,
    /// The boards' dots, set; and the field's around them, shown only as a ring passes.
    pub dots: Vec<Dot>,
    pub field: Vec<Dot>,
    /// Where the words go under the boards; and whether the place is small.
    pub words_top: f64,
    pub small: bool,
}

/// Boards in units: portrait frames and one landscape, as a set of directions often is.
const P: (f64, f64) = (0.46, 1.);
const L: (f64, f64) = (1.25, 0.78);
const GAP: f64 = 0.12;

/// The boards in a box: a row of four where that lets them be larger, two by two where that does.
pub fn arrange(art: Rect, most: f64) -> Vec<Rect> {
    let row_w = P.0 * 3. + L.0 + GAP * 3.;
    let row_u = (art.w / row_w).min(art.h / P.1).min(most);
    let grid_w = P.0 + L.0 + GAP;
    let grid_h = P.1 * 2. + GAP;
    let grid_u = (art.w / grid_w).min(art.h / grid_h).min(most);
    if row_u >= grid_u * 0.92 {
        let mut x = art.x + (art.w - row_w * row_u) / 2.;
        let middle = art.y + art.h / 2.;
        return [P, P, L, P]
            .into_iter()
            .map(|one| {
                let rect = Rect {
                    x,
                    y: middle - (one.1 * row_u) / 2.,
                    w: one.0 * row_u,
                    h: one.1 * row_u,
                };
                x += (one.0 + GAP) * row_u;
                rect
            })
            .collect();
    }
    let left = art.x + (art.w - grid_w * grid_u) / 2.;
    let top = art.y + (art.h - grid_h * grid_u) / 2.;
    let row = |y: f64, first: (f64, f64), second: (f64, f64)| {
        [
            Rect {
                x: left,
                y: y + ((P.1 - first.1) * grid_u) / 2.,
                w: first.0 * grid_u,
                h: first.1 * grid_u,
            },
            Rect {
                x: left + (first.0 + GAP) * grid_u,
                y: y + ((P.1 - second.1) * grid_u) / 2.,
                w: second.0 * grid_u,
                h: second.1 * grid_u,
            },
        ]
    };
    let mut boards = row(top, P, L).to_vec();
    boards.extend(row(top + (P.1 + GAP) * grid_u, L, P));
    boards
}

/// How dark a board is at a point of it: its headline and a button darkest, a block, the rest pale; darker toward
/// the foot.
fn tone_at(board: &Rect, x: f64, y: f64) -> f64 {
    let down = (y - board.y) / board.h;
    let across = (x - board.x) / board.w;
    if down > 0.07 && down < 0.17 && across > 0.1 && across < 0.8 {
        return 0.85;
    }
    if down > 0.8 && down < 0.88 && across > 0.12 && across < 0.5 {
        return 0.7;
    }
    if down > 0.26 && down < 0.76 && across > 0.1 && across < 0.9 {
        return 0.38 + down * 0.3;
    }
    0.1 + down * 0.1
}

/// A screen of dots over a box, turned 15° as the mark's halftone is, keeping those `tone` gives a tone.
fn screen(
    rect: Rect,
    pitch: f64,
    centre: (f64, f64),
    far: f64,
    tone: impl Fn(f64, f64) -> Option<f64>,
) -> Vec<Dot> {
    let a = 15f64.to_radians();
    let reach = (rect.w.hypot(rect.h) / pitch / 2.
        + (rect.x + rect.w / 2. - centre.0).hypot(rect.y + rect.h / 2. - centre.1) / pitch)
        .ceil() as i64
        + 2;
    let mut out = Vec::new();
    for i in -reach..=reach {
        for k in -reach..=reach {
            let (i, k) = (i as f64, k as f64);
            let x = centre.0 + (i * a.cos() - k * a.sin()) * pitch;
            let y = centre.1 + (i * a.sin() + k * a.cos()) * pitch;
            if x < rect.x - pitch
                || x > rect.x + rect.w + pitch
                || y < rect.y - pitch
                || y > rect.y + rect.h + pitch
            {
                continue;
            }
            let Some(kept) = tone(x, y) else { continue };
            out.push(Dot {
                x,
                y,
                r: (pitch / 2.) * kept.sqrt() * 0.95,
                d: ((x - centre.0).hypot(y - centre.1) / far).min(1.),
            });
        }
    }
    out
}

fn least(of: impl Iterator<Item = f64>) -> f64 {
    of.fold(f64::INFINITY, f64::min)
}

fn most(of: impl Iterator<Item = f64>) -> f64 {
    of.fold(f64::NEG_INFINITY, f64::max)
}

/// Where everything goes in a place `width` by `height`.
pub fn plan_of(width: f64, height: f64, scale: ArtifactDrawingScale) -> DrawingPlan {
    let card = scale == ArtifactDrawingScale::Card;
    let small = card || height < 360. || width < 440.;
    let pad = if card {
        16.
    } else {
        (width.min(height) * 0.08).max(20.)
    };
    let (words, between) = match (card, small) {
        (true, _) => (0., 0.),
        (false, true) => (46., 14.),
        (false, false) => (76., 30.),
    };
    let room = Rect {
        x: pad,
        y: pad,
        w: (width - pad * 2.).max(40.),
        h: (height - pad * 2. - words - between).max(40.),
    };
    // Never so large they shout: a board is at most this tall, a share of the place's own.
    let placed = arrange(
        room,
        if card {
            200.
        } else {
            (height * 0.42).min(300.)
        },
    );
    let top = least(placed.iter().map(|one| one.y));
    let bottom = most(placed.iter().map(|one| one.y + one.h));
    // The boards and the words under them, as one group, in the middle of the place.
    let shift = ((height - (bottom - top + between + words)) / 2.).max(pad) - top;
    let boards: Vec<Rect> = placed
        .iter()
        .map(|one| Rect {
            y: one.y + shift,
            ..*one
        })
        .collect();
    let left = least(boards.iter().map(|one| one.x));
    let art = Rect {
        x: left,
        y: top + shift,
        w: most(boards.iter().map(|one| one.x + one.w)) - left,
        h: bottom - top,
    };
    let unit = most(boards.iter().map(|one| one.h));
    let pitch = if card {
        (unit * 0.034).clamp(2.4, 4.4)
    } else {
        (unit * 0.031).clamp(3.4, 9.)
    };
    let centre = (art.x + art.w / 2., art.y + art.h / 2.);
    let far = art.w.hypot(art.h) / 2.;
    let on = |x: f64, y: f64| {
        boards
            .iter()
            .find(|one| x > one.x && x < one.x + one.w && y > one.y && y < one.y + one.h)
    };
    let dots = screen(art, pitch, centre, far, |x, y| {
        on(x, y).map(|board| tone_at(board, x, y))
    });
    // The field: the place around the boards, clear of the words under them.
    let field = screen(
        Rect {
            x: 0.,
            y: 0.,
            w: width,
            h: if card {
                height
            } else {
                art.y + art.h + between - 6.
            },
        },
        pitch,
        centre,
        far,
        |x, y| on(x, y).is_none().then_some(0.02),
    );
    DrawingPlan {
        width,
        height,
        scale,
        pitch,
        point: Centre {
            x: centre.0,
            y: centre.1,
            r: (unit * 0.022).clamp(2., 6.),
        },
        dots,
        field,
        words_top: art.y + art.h + between,
        small,
        boards,
    }
}

/// Rings go out from the point every `EVERY` ms, crossing the boards in `CROSSING`; the boards come in over `INTRO`.
pub mod ripple {
    pub const EVERY: f64 = 1800.;
    pub const CROSSING: f64 = 3200.;
    pub const INTRO: f64 = 1500.;
}

/// Its still: the boards set, a ring half way out.
pub const STILL_AT: f64 = ripple::INTRO + 900.;

fn ease(x: f64) -> f64 {
    1. - (1. - x.clamp(0., 1.)).powi(3)
}

/// How far out each ring is at `t`, 0 at the point to 1 past the furthest board.
pub fn rings_at(t: f64) -> Vec<f64> {
    let mut out = Vec::new();
    let mut n = (t / ripple::EVERY).floor();
    while n >= 0. && t - n * ripple::EVERY < ripple::CROSSING {
        out.push((t - n * ripple::EVERY) / ripple::CROSSING);
        n -= 1.;
    }
    out
}

const WIDTH: f64 = 0.08;

/// How strongly the rings at `t` lift a dot `d` from the point: 0 where none passes.
pub fn wave_at(rings: &[f64], d: f64) -> f64 {
    rings
        .iter()
        .map(|r| (-((d - r * 1.25) / WIDTH).powi(2)).exp() * (1. - r))
        .sum::<f64>()
        .min(1.)
}

/// One dot as drawn: where, how large, in which ink and how strongly.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Drawn {
    x: f64,
    y: f64,
    r: f64,
    alpha: f64,
    live: bool,
}

/// One frame at `t` ms: the boards as they come in, the dots a ring is passing over lifted, the field where it
/// passes, the point. In the order they are drawn; a dot too small to see is left out.
fn frame(plan: &DrawingPlan, t: f64) -> Vec<Drawn> {
    let shown = ease(t / ripple::INTRO);
    let rings = rings_at(t);
    let set = shown >= 1.;
    let mut out = Vec::new();
    let mut dot = |x: f64, y: f64, r: f64, alpha: f64, live: bool| {
        if r >= 0.25 {
            out.push(Drawn {
                x,
                y,
                r,
                alpha,
                live,
            });
        }
    };
    // Set: the boards' picture, as a ring leaves them.
    if set {
        for one in &plan.dots {
            dot(one.x, one.y, one.r * 0.72, 0.45, false);
        }
    }
    for one in &plan.dots {
        let w = wave_at(&rings, one.d);
        // Set, and no ring on it: the picture has it already.
        if set && w < 0.03 {
            continue;
        }
        dot(
            one.x,
            one.y,
            one.r * shown * (0.72 + 0.4 * w),
            0.45 + 0.35 * w,
            false,
        );
    }
    for one in &plan.field {
        let w = wave_at(&rings, one.d);
        if w >= 0.03 {
            dot(
                one.x,
                one.y,
                (plan.pitch / 2.) * (0.2 * w).sqrt(),
                0.3,
                false,
            );
        }
    }
    dot(
        plan.point.x,
        plan.point.y,
        plan.point.r * (1. + 0.6 * (-(t % ripple::EVERY) / 260.).exp()),
        1.,
        true,
    );
    out
}

/// The radius, in device pixels, of the quad whose smoothed edge covers as much as a canvas's dot of radius `r`
/// does. A quad's pixel is covered by `0.5 - distance` to its edge, which over a circle of radius `q` sums to
/// `π(q² + 1/12)` from half a pixel up, and to `π(q + 0.5)³ / 3` below it, not to `πq²`: on dots a pixel across,
/// a tenth to half as much ink again.
fn quad_radius(r: f64) -> f64 {
    if r * r >= 1. / 3. {
        (r * r - 1. / 12.).sqrt()
    } else {
        (3. * r * r).cbrt() - 0.5
    }
}

fn paint(
    plan: &DrawingPlan,
    t: f64,
    bounds: Bounds<Pixels>,
    ink: Hsla,
    live: Hsla,
    window: &mut Window,
) {
    // Painted twice as large at half the scale: a box drawn as it is stands on whole pixels, where a canvas's dots are
    // where they fall, their edges smoothed.
    let device = f64::from(window.scale_factor());
    window.with_paint_scale(0.5, bounds.origin, |window| {
        for one in frame(plan, t) {
            let colour = match one.live {
                true => live,
                false => ink,
            };
            let r = (quad_radius(one.r * device) / device) as f32;
            let (x, y, r) = (one.x as f32 * 2., one.y as f32 * 2., r * 2.);
            let round = Bounds {
                origin: bounds.origin + point(px(x - r), px(y - r)),
                size: size(px(r * 2.), px(r * 2.)),
            };
            let colour = colour.opacity(one.alpha as f32);
            window.paint_quad(fill(round, colour).corner_radii(px(r)));
        }
    });
}

/// An artifact's first minutes: its boards in halftone, rings going out across them.
#[derive(IntoElement)]
pub struct ArtifactDrawing {
    id: ElementId,
    props: ArtifactDrawingProps,
    class: Option<(&'static Module, &'static str)>,
}

impl ArtifactDrawing {
    pub fn new(id: impl Into<ElementId>, scale: ArtifactDrawingScale) -> ArtifactDrawing {
        ArtifactDrawing {
            id: id.into(),
            props: ArtifactDrawingProps {
                scale,
                ..ArtifactDrawingProps::default()
            },
            class: None,
        }
    }

    pub fn props(mut self, props: ArtifactDrawingProps) -> ArtifactDrawing {
        self.props = props;
        self
    }

    pub fn title(mut self, title: impl Into<SharedString>) -> ArtifactDrawing {
        self.props.title = Some(title.into());
        self
    }

    pub fn kicker(mut self, kicker: impl Into<SharedString>) -> ArtifactDrawing {
        self.props.kicker = Some(kicker.into());
        self
    }

    pub fn still(mut self, still: bool) -> ArtifactDrawing {
        self.props.still = still;
        self
    }

    /// A class of the consumer's module on its root, as its `className`.
    pub fn class(mut self, module: &'static Module, class: &'static str) -> ArtifactDrawing {
        self.class = Some((module, class));
        self
    }
}

type Laid = Rc<RefCell<Option<Rc<DrawingPlan>>>>;

/// How far on what is drawn is, `run` ms after it was put up: it starts counting at the frame after, as the web's
/// first `requestAnimationFrame` does.
fn drawn_at(run: f64) -> f64 {
    (run - 1000. / 60.).max(0.)
}

impl RenderOnce for ArtifactDrawing {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let ArtifactDrawing { id, props, class } = self;
        let text = words().kit.thread.artifact_drawing;
        let theme = cx.theme().tokens;
        let (ink, live) = (colour(theme.ink_fill), colour(theme.live));
        // Still where asked, with motion reduced, and while loops are held at their start.
        let moving = !props.still && !cx.reduce_motion() && !loops::held();
        let t = match moving {
            true => drawn_at(loops::running(id.clone(), window, cx).as_secs_f64() * 1000.),
            false => STILL_AT,
        };
        let laid: Laid = window
            .use_keyed_state((id, "laid"), cx, |_, _| Laid::default())
            .read(cx)
            .clone();
        let under = laid.borrow().clone();
        let scale = props.scale;
        let drawn = canvas(
            move |bounds, window, _| {
                let (width, height) = (
                    f64::from(f32::from(bounds.size.width)),
                    f64::from(f32::from(bounds.size.height)),
                );
                if width < 1. || height < 1. {
                    return None;
                }
                let mut laid = laid.borrow_mut();
                // Laid out again whenever its place changes size, carrying on from where it was.
                Some(match &*laid {
                    Some(plan)
                        if plan.width == width && plan.height == height && plan.scale == scale =>
                    {
                        plan.clone()
                    }
                    _ => {
                        let plan = Rc::new(plan_of(width, height, scale));
                        *laid = Some(plan.clone());
                        // its words go where it was laid, from the next frame
                        window.request_animation_frame();
                        plan
                    }
                })
            },
            move |bounds, plan, window, _| {
                if let Some(plan) = plan {
                    paint(&plan, t, bounds, ink, live, window);
                }
            },
        )
        .size_full();
        let mut drawing = el(&STYLES, "drawing")
            .attr(
                "data-scale",
                match scale {
                    ArtifactDrawingScale::Room => "room",
                    ArtifactDrawingScale::Card => "card",
                },
            )
            .attr("aria-busy", "true")
            .child(
                el(&STYLES, "canvas")
                    .tag("canvas")
                    .attr("aria-hidden", "true")
                    .element(drawn),
            );
        if let Some((module, class)) = class {
            drawing = drawing.class(module, class);
        }
        let under = under.filter(|plan| scale == ArtifactDrawingScale::Room && plan.scale == scale);
        drawing.when_some(under, |drawing, plan| {
            drawing.child(
                el(&STYLES, "words")
                    .when(plan.small, |words| words.attr("data-small", "true"))
                    .style("top", format!("{}px", plan.words_top))
                    .style("width", format!("{}px", words_width(plan.width)))
                    .child(
                        el(&STYLES, "kicker")
                            .tag("span")
                            .text(props.kicker.clone().unwrap_or(text.kicker.into())),
                    )
                    .when_some(props.title.clone(), |words: El, title| {
                        words.child(el(&STYLES, "title").tag("span").text(title))
                    }),
            )
        })
    }
}

/// `.words`' width: `min(420px, calc(100% - 40px))` of its place.
fn words_width(place: f64) -> f64 {
    (place - 40.).clamp(0., 420.)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn middles(boards: &[Rect]) -> usize {
        boards
            .iter()
            .map(|one| (one.y + one.h / 2.).round() as i64)
            .collect::<BTreeSet<_>>()
            .len()
    }

    #[test]
    fn draws_a_dot_as_a_quad_that_covers_what_the_canvas_does() {
        // What the quad's smoothed edge covers, summed out from its middle.
        let covered = |q: f64| {
            let step = 1e-4;
            (0..40_000)
                .map(|at| (f64::from(at) + 0.5) * step)
                .map(|d| (0.5 - (d - q)).clamp(0., 1.) * std::f64::consts::TAU * d * step)
                .sum::<f64>()
        };
        for r in [0.25, 0.4, 0.577, 0.8, 1.2, 2.4] {
            let area = std::f64::consts::PI * r * r;
            assert!((covered(quad_radius(r)) - area).abs() < 1e-3, "r {r}");
        }
    }

    #[test]
    fn lays_its_boards_in_a_row_where_the_place_is_wide_two_by_two_where_it_is_tall() {
        let place = |w, h| Rect { x: 0., y: 0., w, h };
        assert_eq!(middles(&arrange(place(900., 300.), 300.)), 1);
        assert_eq!(middles(&arrange(place(320., 600.), 300.)), 2);
    }

    #[test]
    fn keeps_its_boards_within_the_place_and_its_words_under_them_at_every_size() {
        for (width, height) in [(1540., 1100.), (900., 670.), (500., 670.), (700., 320.)] {
            let plan = plan_of(width, height, ArtifactDrawingScale::Room);
            for board in &plan.boards {
                assert!(board.x >= 0.);
                assert!(board.x + board.w <= width);
                assert!(board.y + board.h <= plan.words_top);
            }
            assert!(plan.words_top < height);
            assert_eq!(plan.small, height < 360. || width < 440.);
            assert!(!plan.dots.is_empty());
        }
        // Small, in a thread's picture: no words, nothing round the boards but its padding.
        let card = plan_of(626., 209., ArtifactDrawingScale::Card);
        assert!(card.small);
        assert!(least(card.boards.iter().map(|one| one.x)) >= 16.);
    }

    #[test]
    fn sends_a_ring_out_from_its_point_every_so_often_each_lifting_the_dots_it_passes() {
        assert_eq!(rings_at(0.), vec![0.]);
        assert_eq!(rings_at(ripple::EVERY + 100.).len(), 2);
        let ring = rings_at(ripple::CROSSING / 2.)[0];
        assert!(wave_at(&[ring], ring * 1.25) > 0.4);
        assert!(wave_at(&[ring], 0.) < 0.01);
    }

    #[test]
    fn puts_its_words_where_the_web_lays_them() {
        // What Chromium laid out for the room's stories: the kicker's top is the words' own.
        let room = plan_of(900., 660., ArtifactDrawingScale::Room);
        assert!((room.words_top - 439.58).abs() < 0.5, "{}", room.words_top);
        assert!(!room.small);
        let short = plan_of(700., 320., ArtifactDrawingScale::Room);
        assert!(short.small);
        assert_eq!(words_width(900.), 420.);
        assert_eq!(words_width(300.), 260.);
    }

    #[test]
    fn draws_its_boards_as_they_come_in_then_only_lifts_what_a_ring_passes() {
        let plan = plan_of(900., 660., ArtifactDrawingScale::Room);
        // At its start: nothing but the point, at its largest.
        let first = frame(&plan, 0.);
        assert_eq!(first.len(), 1);
        assert!(first[0].live && (first[0].r - plan.point.r * 1.6).abs() < 1e-9);
        // Coming in: each board's dot once, growing, and whatever of the field the ring is on.
        let coming = frame(&plan, 400.);
        assert!(
            coming.iter().filter(|one| !one.live).count() <= plan.dots.len() + plan.field.len()
        );
        assert!(coming.len() > 1);
        // Set, a ring half way out: the boards as their picture has them, the ring's dots over those, the point last.
        let still = frame(&plan, STILL_AT);
        let set = plan.dots.iter().filter(|one| one.r * 0.72 >= 0.25).count();
        assert!(still.len() > set + 1);
        assert!(
            still[..set]
                .iter()
                .all(|one| one.alpha == 0.45 && !one.live)
        );
        assert!(still.last().is_some_and(|one| one.live && one.alpha == 1.));
        assert!(still.iter().all(|one| one.r >= 0.25));
    }

    /// Each dot is painted where it falls, not on the pixels nearest it.
    #[test]
    fn paints_each_dot_where_it_falls() {
        let mut cx = gpui_kit::TestAppContext::single();
        let cx = cx.add_empty_window();
        let plan = plan_of(626., 209., ArtifactDrawingScale::Card);
        let dots = frame(&plan, STILL_AT);
        cx.draw(
            point(px(10.), px(20.)),
            size(px(626.), px(209.)).map(gpui_kit::AvailableSpace::Definite),
            move |_, _| {
                let paints = move |bounds, (), window: &mut Window, _: &mut App| {
                    let (ink, live) = (gpui_kit::black(), gpui_kit::white());
                    paint(&plan, STILL_AT, bounds, ink, live, window);
                };
                canvas(|_, _, _| (), paints).size_full()
            },
        );
        let (quads, scale) = cx.update(|window, _| (window.painted_quads(), window.scale_factor()));
        let last = dots.last().expect("the point");
        // Drawn over the pixels it touches, and cut to where it falls.
        let at = quads.last().expect("the point's").rounding.bounds;
        assert!((at.origin.x.as_f32() / scale - (10. + last.x - last.r) as f32).abs() < 0.01);
        assert!((at.size.width.as_f32() / scale - (last.r * 2.) as f32).abs() < 0.01);
        assert!((quads.iter()).any(|quad| quad.rounding.bounds.origin.x.as_f32().fract() != 0.));
    }

    #[test]
    fn draws_small_in_a_threads_picture() {
        let plan = plan_of(626., 209., ArtifactDrawingScale::Card);
        assert!(plan.pitch >= 2.4 && plan.pitch <= 4.4);
        assert!(frame(&plan, STILL_AT).len() > 1);
    }

    #[test]
    fn reads_its_props_as_a_story_gives_them() {
        let props: ArtifactDrawingProps =
            serde_json::from_str(r#"{ "scale": "card", "still": true }"#).unwrap();
        assert_eq!(props.scale, ArtifactDrawingScale::Card);
        assert!(props.still && props.title.is_none());
    }
}
