//! `foundations/ProjectMark`: a project's mark, a small composition generated from a seed, in the project's ink
//! ([`drawing`]). It is how a project is known at a glance wherever it appears: in the list of projects, beside its name
//! in a row of work, in its window's bar. Like the other marks it is decoration (`aria-hidden`), and the name beside it
//! is what reads.
//!
//! In a list of projects it can also carry where the project stands. A cobalt arc goes round it while work runs, a
//! violet dot sits on its corner while something waits on you, and a quiet project's mark steps back. These repeat for
//! the eye what the words beside it say; they are never the only place it is said.

mod drawing;

use std::{f64::consts::PI, time::Duration};

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, BoxShadow, Hsla, IntoElement, ParentElement, Refineable, RenderOnce, Rgba,
    SharedString, StyleRefinement, Styled, Window, div, point, px,
};

pub use drawing::{CellFill, CellShape, MarkCell, ProjectInk, composition, project_ink};

use super::{
    looped::Flipped,
    loops,
    picture::{Picture, css},
};
use crate::{
    motion::Moved,
    observe::{Moves, READS, styled_part},
    theme::{ActiveTheme, colour},
};

/// What a story gives a mark, as `ProjectMarkProps` names it.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMarkProps {
    pub seed: SharedString,
    pub ink: ProjectInk,
    #[serde(default = "ProjectMark::default_size")]
    pub size: f32,
    #[serde(default)]
    pub running: bool,
    #[serde(default)]
    pub yours: bool,
    #[serde(default)]
    pub quiet: bool,
}

/// A project's mark, `size` px square (40 unless given: 15 beside a name, 18 in a bar, 40 in a list of projects).
#[derive(IntoElement)]
pub struct ProjectMark {
    seed: SharedString,
    ink: ProjectInk,
    size: f32,
    running: bool,
    yours: bool,
    quiet: bool,
    ground: Option<Hsla>,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl ProjectMark {
    /// `seed` is what the drawing comes from: what stays when the project is renamed, such as its id. `ink` is the
    /// project's, as stored with it ([`project_ink`] chooses one when the project is made).
    pub fn new(seed: impl Into<SharedString>, ink: ProjectInk) -> ProjectMark {
        ProjectMark {
            seed: seed.into(),
            ink,
            size: ProjectMark::default_size(),
            running: false,
            yours: false,
            quiet: false,
            ground: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn from_props(props: ProjectMarkProps) -> ProjectMark {
        ProjectMark::new(props.seed, props.ink)
            .size(props.size)
            .running(props.running)
            .yours(props.yours)
            .quiet(props.quiet)
    }

    fn default_size() -> f32 {
        40.
    }

    /// Its width and height, in px.
    pub fn size(mut self, size: f32) -> ProjectMark {
        self.size = size;
        self
    }

    /// Work runs in the project.
    pub fn running(mut self, running: bool) -> ProjectMark {
        self.running = running;
        self
    }

    /// Something in the project waits on you.
    pub fn yours(mut self, yours: bool) -> ProjectMark {
        self.yours = yours;
        self
    }

    /// Nothing is going on in the project.
    pub fn quiet(mut self, quiet: bool) -> ProjectMark {
        self.quiet = quiet;
        self
    }

    /// What the mark sits on, which rings the dot (`--project-mark-ground`): the page unless told.
    pub fn ground(mut self, ground: Hsla) -> ProjectMark {
        self.ground = Some(ground);
        self
    }
}

impl Styled for ProjectMark {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// The corner's radius on the 40 grid: rounder when small, so a mark beside a name reads as a tile.
pub fn corner_of(size: f32) -> f32 {
    if size >= 32. {
        10.
    } else if size >= 20. {
        8.5
    } else {
        7.5
    }
}

/// How wide the picture of a mark tilted is, for a mark `size` px square: room for its corners at any angle.
pub fn tilted_width(size: f32) -> f32 {
    ((size + 2. * CARD) * 1.5).ceil()
}

/// The ring round a mark on a card of its own, as wide as it is all round.
const CARD: f32 = 3.;

/// A mark on a card, `size` px square, ringed in what it lies on (`ground`) and turned by `degrees` about its middle: one
/// picture, [`tilted_width`] square, as nothing drawn is turned but by quarters.
pub fn tilted(seed: &str, ink: ProjectInk, size: f32, degrees: f32, cx: &App) -> Picture {
    let theme = cx.theme().tokens;
    let tile = tile_svg(seed, ink, size, corner_of(size), false, colour(theme.line));
    let (whole, ground) = (tilted_width(size), css(colour(theme.n_1)));
    let (at, middle) = ((whole - size) / 2., whole / 2.);
    let tile = tile.replacen("<svg ", &format!(r#"<svg x="{at}" y="{at}" "#), 1);
    let (card, wide) = (at - CARD, size + 2. * CARD);
    let svg = format!(
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {whole} {whole}" width="{whole}" height="{whole}">"#,
            r#"<g transform="rotate({degrees} {middle} {middle})">"#,
            r#"<rect x="{card}" y="{card}" width="{wide}" height="{wide}" rx="15" fill="{ground}"/>{tile}</g></svg>"#,
        ),
        whole = whole,
        degrees = degrees,
        middle = middle,
        card = card,
        wide = wide,
        ground = ground,
        tile = tile,
    );
    Picture::new(svg)
}

/// How long the arc takes to go round once.
const ROUND: Duration = Duration::from_millis(2800);

/// How many places it is drawn at on its way, which the scene shows in turn: 30 a second, a pixel or so apart.
const TURNS: usize = 84;

impl RenderOnce for ProjectMark {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let size = self.size;
        let corner = corner_of(size);
        let tile = tile_svg(
            &self.seed,
            self.ink,
            size,
            corner,
            self.quiet,
            colour(theme.line),
        );

        // Nothing going on: the mark steps back.
        let tile = div()
            .size_full()
            .opacity(if self.quiet { 0.45 } else { 1. })
            .child(Picture::new(tile));
        let mut mark = div()
            .relative()
            .flex_none()
            .size(px(size))
            .rounded(px(corner))
            .child(tile);
        mark.style().refine(&self.style);

        // Work runs: an arc goes round, on a faint track, a little way out from its edge. The arc goes round from where
        // it was first drawn; with less motion it is the whole ring, still.
        if self.running {
            let gap = (size / 10.).round().max(3.);
            let width = size + gap * 2.;
            let live = colour(theme.live);
            let still = |turned| Picture::new(ring_svg(size, corner, gap, live, turned));
            let ring = match cx.reduce_motion() {
                true => still(None).into_any_element(),
                false if !loops::held() && !loops::sampled() => {
                    let id = SharedString::from(format!("project-mark-run-{}", self.seed));
                    let turns = (0..TURNS).map(|at| still(Some(at as f32 / TURNS as f32)));
                    Flipped::new(id, turns.collect(), ROUND, window, cx).into_any_element()
                }
                false => {
                    let id = SharedString::from(format!("project-mark-run-{}", self.seed));
                    let turned = loops::phase(id, ROUND, window, cx);
                    let svg = ring_svg(size, corner, gap, live, Some(turned));
                    // Held at its start, it is one picture; going round, a new one each frame.
                    match turned == 0. {
                        true => Picture::new(svg),
                        false => Picture::moving(svg),
                    }
                    .into_any_element()
                }
            };
            // `translate(-50%, -50%)` from the mark's middle, which Chromium puts on a whole pixel before it moves it.
            let scale = window.scale_factor();
            let ring = Moved::new(ring, point(px(0.), px(0.)), 1.).placed(move |laid| {
                laid.center().map(|middle| {
                    let middle = f32::from(middle) * scale;
                    px(((middle + 0.5).floor() - middle) / scale)
                })
            });
            mark = mark.child(
                div()
                    .absolute()
                    .left(px(-gap - 1.))
                    .top(px(-gap - 1.))
                    .size(px(width + 2.))
                    .child(ring)
                    .children(READS.then(|| arc_said(width, window))),
            );
        }

        // Something waits on you: a violet dot on the corner, ringed in whatever the mark sits on.
        if self.yours {
            let ground = self.ground.unwrap_or_else(|| colour(theme.n_2));
            mark = mark.child(
                div()
                    .absolute()
                    .top(px(-0.12 * size))
                    .right(px(-0.12 * size))
                    .size(px((0.3 * size).max(8.)))
                    .rounded(px(99.))
                    .bg(colour(theme.signal))
                    .shadow(vec![BoxShadow {
                        color: ground,
                        offset: point(px(0.), px(0.)),
                        blur_radius: px(0.),
                        spread_radius: px(2.5),
                        inset: false,
                    }]),
            );
        }
        mark
    }
}

/// The arc for the motion capture (`.arc`), which paints nothing: its box, and the ink it inherits, which the web's lists
/// where that eases round it, as its own animation runs.
fn arc_said(width: f32, window: &Window) -> AnyElement {
    let arc = div()
        .absolute()
        .left(px(1.75))
        .top(px(1.75))
        .size(px(width - 1.5))
        .into_any_element();
    let moves = Moves {
        ran: true,
        ..Moves::default()
    };
    let ink = window.text_style().color;
    styled_part(arc, "arc", None, None, Some(ink), None, moves)
}

/// `color-mix(in srgb, a <share>, b)`, both opaque.
fn mixed(a: tokens::Rgba, share: f32, b: tokens::Rgba) -> tokens::Rgba {
    let at = |x: f32, y: f32| x * share + y * (1. - share);
    tokens::Rgba::new(at(a.r, b.r), at(a.g, b.g), at(a.b, b.b), 1.)
}

/// CSS's `saturate(0.6)`, as Chromium applies a filter function: its matrix, on the colour's sRGB channels.
fn desaturated(colour: Hsla) -> Hsla {
    let s = 0.6;
    let Rgba { r, g, b, a } = colour.to_rgb();
    Rgba {
        r: (0.213 + 0.787 * s) * r + (0.715 - 0.715 * s) * g + (0.072 - 0.072 * s) * b,
        g: (0.213 - 0.213 * s) * r + (0.715 + 0.285 * s) * g + (0.072 - 0.072 * s) * b,
        b: (0.213 - 0.213 * s) * r + (0.715 - 0.715 * s) * g + (0.072 + 0.928 * s) * b,
        a,
    }
    .into()
}

/// The tile: the composition on a tint of its ink, clipped to its corner, with an edge. A project's mark is its picture,
/// as an app's icon is: drawn in its own colours on its own paper in every theme, so it is the same mark on a dark page,
/// on the island's black, and on paper; only its edge is the theme's line.
fn tile_svg(
    seed: &str,
    ink: ProjectInk,
    size: f32,
    corner: f32,
    quiet: bool,
    line: Hsla,
) -> String {
    let fill = |rgba: tokens::Rgba| {
        let hsla = colour(rgba);
        css(if quiet { desaturated(hsla) } else { hsla })
    };
    let mark = ink.mark();
    let ground = fill(mixed(mark, 0.22, tokens::Rgba::hex(0xffffff)));
    let cells: String = composition(seed)
        .iter()
        .enumerate()
        .map(|(i, cell)| {
            let paint = match cell.fill {
                CellFill::Ink => fill(mark),
                CellFill::Deep => fill(mixed(mark, 0.62, tokens::Rgba::hex(0x141417))),
                CellFill::Paper => fill(tokens::Rgba::hex(0xfcfbf8)),
            };
            let shape = match cell.shape.path() {
                Some(d) => format!(r#"<path d="{d}"/>"#),
                None => r#"<circle cx="10" cy="10" r="6.5"/>"#.to_string(),
            };
            format!(
                r#"<g fill="{paint}" transform="translate({} {}) rotate({} 10 10)">{shape}</g>"#,
                (i % 2) * 20,
                (i / 2) * 20,
                u32::from(cell.turn) * 90
            )
        })
        .collect();
    let line = css(if quiet { desaturated(line) } else { line });
    format!(
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 40" width="{size}" height="{size}">"#,
            r#"<defs><clipPath id="clip"><rect width="40" height="40" rx="{corner}"/></clipPath></defs>"#,
            r#"<g clip-path="url(#clip)"><rect width="40" height="40" fill="{ground}"/>{cells}</g>"#,
            r#"<rect x="0.5" y="0.5" width="39" height="39" rx="{edge}" fill="none" stroke="{line}"/>"#,
            "</svg>"
        ),
        size = size,
        corner = corner,
        ground = ground,
        cells = cells,
        edge = corner - 0.5,
        line = line,
    )
}

/// The arc round a mark while work runs, `turned` of the way round from where it starts (`stroke-dashoffset` from 0 to
/// -100 of the ring's `pathLength`), or the whole ring, still, with less motion. Drawn a pixel out on each side, as the
/// web's `overflow: visible` lets the arc's stroke past its box.
fn ring_svg(size: f32, corner: f32, gap: f32, live: Hsla, turned: Option<f32>) -> String {
    let width = size + gap * 2.;
    let side = f64::from(width - 1.5);
    let rx = f64::from(corner * size / 40. + gap - 0.75);
    let r = rx.min(side / 2.);
    let length = 4. * (side - 2. * r) + 2. * PI * r;
    let ring = format!(r#"x="0.75" y="0.75" width="{side}" height="{side}" rx="{rx}" fill="none""#);
    let dash = match turned {
        Some(turned) => format!(
            r#" stroke-dasharray="{} {}" stroke-dashoffset="{}""#,
            length * 0.16,
            length * 0.84,
            -length * f64::from(turned)
        ),
        None => String::new(),
    };
    format!(
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-1 -1 {box} {box}" width="{box}" height="{box}">"#,
            r#"<rect {ring} stroke="{track}" stroke-width="1.5"/>"#,
            r#"<rect {ring} stroke="{live}" stroke-width="2" stroke-linecap="round"{dash}/>"#,
            "</svg>"
        ),
        box = width + 2.,
        ring = ring,
        track = css(live.opacity(0.16)),
        live = css(live),
        dash = dash,
    )
}

#[cfg(test)]
mod tests {
    use gpui_kit::hsla;

    use super::{ProjectInk, ProjectMarkProps, corner_of, ring_svg, tile_svg};

    /// ProjectMark.test.tsx: rounder corners when small.
    #[test]
    fn rounds_its_corners_more_when_it_is_small() {
        assert_eq!(corner_of(40.), 10.);
        assert_eq!(corner_of(24.), 8.5);
        assert_eq!(corner_of(15.), 7.5);
        assert!(
            tile_svg(
                "x",
                ProjectInk::Slate,
                15.,
                7.5,
                false,
                hsla(0., 0., 0., 0.07)
            )
            .contains(r#"rx="7.5""#)
        );
    }

    #[test]
    fn draws_its_four_cells_in_its_own_inks() {
        let tile = tile_svg(
            "kestrel",
            ProjectInk::Teal,
            18.,
            7.5,
            false,
            hsla(0., 0., 0., 0.07),
        );
        assert_eq!(tile.matches("<g fill=").count(), 4);
        assert!(tile.contains(r#"width="18" height="18""#));
        // --mark-teal, #2f6f7a, and its tint: 22% of it in white.
        assert!(tile.contains("rgba(47,111,122,1)"));
        assert!(tile.contains("rgba(209,223,226,1)"));
    }

    #[test]
    fn the_arc_is_a_sixth_of_the_ring_and_the_whole_ring_with_less_motion() {
        let still = ring_svg(40., 10., 4., hsla(0.6, 1., 0.5, 1.), None);
        assert!(!still.contains("dasharray"));
        let going = ring_svg(40., 10., 4., hsla(0.6, 1., 0.5, 1.), Some(0.));
        assert!(going.contains("stroke-dasharray"));
    }

    #[test]
    fn reads_a_story_s_props() {
        let props: ProjectMarkProps =
            serde_json::from_str(r#"{"seed":"kestrel","ink":"teal","running":true}"#).unwrap();
        assert_eq!(props.size, 40.);
        assert_eq!(props.ink, ProjectInk::Teal);
        assert!(props.running && !props.yours && !props.quiet);
    }
}
