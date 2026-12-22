//! What agents draw, small and faint: a wall of them where there are none yet, and what a card shows of a kind with no
//! picture of its own.

use althar_kit::{
    css::{El, el},
    foundations::picture::{Picture, css},
    theme::colour,
};
use althar_kit_reads::shell::CanvasKind;
use althar_tokens::Theme as Tokens;
use gpui_kit::Hsla;

use super::STYLES;

#[derive(Clone, Copy)]
pub(super) enum Drawing {
    Mockup,
    Diagram,
    Chart,
    Document,
    Picture,
    Sequence,
}

const DRAWINGS: [Drawing; 6] = [
    Drawing::Mockup,
    Drawing::Diagram,
    Drawing::Chart,
    Drawing::Document,
    Drawing::Picture,
    Drawing::Sequence,
];

/// The colours they are drawn in: the module's `.ink1`, `.ink2`, `.ink3` and `.stroke`.
pub(super) struct Inks {
    one: String,
    two: String,
    three: String,
    stroke: String,
}

impl Inks {
    pub(super) fn of(theme: &Tokens) -> Inks {
        let ink = |ink: Hsla| css(ink);
        Inks {
            one: ink(colour(theme.n_3)),
            two: ink(colour(theme.n_4)),
            // `color-mix(in oklab, var(--t-4) 55%, transparent)`: the colour, that share as opaque.
            three: ink(colour(theme.t_4).opacity(0.55)),
            stroke: ink(colour(theme.n_5)),
        }
    }
}

impl Drawing {
    /// What a card shows of a kind with no picture of its own yet.
    pub(super) fn of(kind: CanvasKind) -> Drawing {
        match kind {
            CanvasKind::Boards | CanvasKind::Html => Drawing::Mockup,
            CanvasKind::Markdown | CanvasKind::File => Drawing::Document,
            CanvasKind::Mermaid => Drawing::Diagram,
            CanvasKind::Svg => Drawing::Chart,
            CanvasKind::Picture => Drawing::Picture,
        }
    }

    pub(super) fn draw(self, inks: &Inks) -> El {
        let Inks {
            one,
            two,
            three,
            stroke,
        } = inks;
        let boxed = |x: f32, y: f32, w: f32, h: f32, rx: f32, ink: &str| {
            format!(r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{rx}" fill="{ink}"/>"#)
        };
        let line = |path: &str| {
            format!(r#"<path d="{path}" fill="none" stroke="{stroke}" stroke-width="1.5"/>"#)
        };
        let shapes = match self {
            Drawing::Mockup => [
                boxed(10., 10., 100., 8., 2., two),
                boxed(10., 26., 46., 48., 3., one),
                boxed(64., 26., 46., 6., 2., two),
                boxed(64., 38., 38., 6., 2., two),
                boxed(64., 60., 28., 12., 3., three),
            ]
            .concat(),
            Drawing::Diagram => [
                boxed(8., 14., 32., 18., 4., one),
                boxed(80., 14., 32., 18., 4., one),
                boxed(44., 54., 32., 18., 4., three),
                line("M40 23 H80 M24 32 L52 54 M96 32 L68 54"),
            ]
            .concat(),
            Drawing::Chart => [
                line("M12 74 H108"),
                boxed(18., 46., 12., 28., 2., one),
                boxed(38., 34., 12., 40., 2., one),
                boxed(58., 50., 12., 24., 2., one),
                boxed(78., 22., 12., 52., 2., three),
                boxed(96., 30., 12., 44., 2., one),
            ]
            .concat(),
            Drawing::Document => [
                boxed(14., 12., 56., 8., 2., three),
                boxed(14., 28., 92., 5., 2., two),
                boxed(14., 38., 84., 5., 2., two),
                boxed(14., 48., 90., 5., 2., two),
                boxed(14., 62., 60., 5., 2., two),
            ]
            .concat(),
            Drawing::Picture => [
                boxed(10., 10., 100., 64., 4., one),
                format!(r#"<circle cx="86" cy="28" r="7" fill="{three}"/>"#),
                format!(r#"<path d="M10 74 L44 40 L66 60 L80 48 L110 74 Z" fill="{two}"/>"#),
            ]
            .concat(),
            Drawing::Sequence => [
                line("M30 12 V72 M90 12 V72"),
                line("M30 26 H88 M90 44 H32 M30 60 H88"),
                boxed(20., 8., 20., 8., 2., three),
                boxed(80., 8., 20., 8., 2., one),
            ]
            .concat(),
        };
        El::new().tag("svg").element(Picture::new(format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 84" width="120" height="84">{shapes}</svg>"#
        )))
    }
}

/// Three rows of six, each row shifted two along, so no column repeats down the wall.
pub(super) fn wall(inks: &Inks) -> El {
    let tiles = (0..18).map(|i| {
        let drawing = DRAWINGS[(i * 5 + i / 6 * 2) % DRAWINGS.len()];
        el(&STYLES, "tile").tag("span").child(drawing.draw(inks))
    });
    el(&STYLES, "wall")
        .attr("aria-hidden", "true")
        .children(tiles)
}
