//! `primitives/Spinner`: work in motion, in cobalt.

use std::{f32::consts::TAU, time::Duration};

use gpui_kit::{
    App, Bounds, ElementId, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels,
    Refineable, RenderOnce, Role, SharedString, StatefulInteractiveElement, StyleRefinement,
    Styled, Window, canvas_again, div, px,
};
use serde::Deserialize;

use crate::{
    ActiveTheme,
    aria::{Aria, AriaExt, Live},
    css::El,
    foundations::{
        Flipped, loops,
        picture::{Picture, css},
    },
    observe::{Looped, Observe, ObservePart},
    primitives::{
        VisuallyHidden,
        looping::looping,
        ring::{fill, sector},
    },
    theme::{colour, wash},
};

/// `animation: spin 0.8s linear infinite`.
const TURN: Duration = Duration::from_millis(800);
/// `border: 1.5px solid`.
const RING: f32 = 1.5;
/// `.onFill`'s `color-mix(in srgb, currentColor 30%, transparent)`.
const ON_FILL_TRACK: f32 = 0.3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SpinnerSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl SpinnerSize {
    /// Its width and height, its border inside them.
    fn side(self) -> f32 {
        match self {
            SpinnerSize::Small => 9.,
            SpinnerSize::Medium => 11.,
            SpinnerSize::Large => 13.,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SpinnerTone {
    /// Cobalt, on paper.
    #[default]
    Live,
    /// In the words' own colour, on a violet or ink surface.
    OnFill,
}

/// What a story's JSON gives a spinner.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SpinnerProps {
    pub size: SpinnerSize,
    pub tone: SpinnerTone,
    /// Says what is in progress when nothing next to the spinner does. Without it the spinner is decoration.
    pub label: Option<SharedString>,
}

/// Work in motion, in cobalt: a ring three-quarters dim, its bright quarter turning once every 0.8s. With less motion
/// it stands still and still reads as busy. With a label it is a status, and the label is its text; without one it is
/// decoration, and nothing of it reaches a screen reader.
#[derive(IntoElement)]
pub struct Spinner {
    id: ElementId,
    props: SpinnerProps,
    /// What the consumer sets on the wheel, as a `className` does.
    style: StyleRefinement,
}

impl Spinner {
    pub fn new(id: impl Into<ElementId>) -> Spinner {
        Spinner {
            id: id.into(),
            props: SpinnerProps::default(),
            style: StyleRefinement::default(),
        }
    }

    /// Everything a story's JSON gives it at once.
    pub fn props(mut self, props: SpinnerProps) -> Spinner {
        self.props = props;
        self
    }

    pub fn size(mut self, size: SpinnerSize) -> Spinner {
        self.props.size = size;
        self
    }

    pub fn tone(mut self, tone: SpinnerTone) -> Spinner {
        self.props.tone = tone;
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Spinner {
        self.props.label = Some(label.into());
        self
    }
}

impl Styled for Spinner {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// The ring, its bright quarter where the border's top is, turned `turn` of the way round: a circle's top border runs
/// between its diagonals, from 225° to 315°.
fn wheel(
    bounds: Bounds<Pixels>,
    ring: f32,
    track: Hsla,
    head: Hsla,
    turn: f32,
    window: &mut Window,
) {
    let side = f32::from(bounds.size.width.min(bounds.size.height));
    let outer = side / 2.;
    let inner = (outer - ring).max(0.);
    let centre = bounds.center();
    let start = 1.25 * std::f32::consts::PI + turn * TAU;
    let quarter = TAU / 4.;
    fill(
        &sector(centre, inner, outer, start, start + quarter),
        head,
        window,
    );
    fill(
        &sector(centre, inner, outer, start + quarter, start + TAU),
        track,
        window,
    );
}

/// How many places it is drawn at on its way round, which the scene shows in turn: 60 a second.
const TURNS: usize = 48;

/// The wheel `turn` of the way round, `side` px across, as a picture.
fn drawn(side: f32, ring: f32, track: Hsla, head: Hsla, turn: f32) -> Picture {
    let (middle, radius) = (side / 2., (side - ring) / 2.);
    let quarter = radius * TAU / 4.;
    let arc = |ink: Hsla, from: f32, length: f32| {
        format!(
            r#"<circle cx="{middle}" cy="{middle}" r="{radius}" fill="none" stroke="{}" stroke-width="{ring}" stroke-dasharray="{length} {}" transform="rotate({} {middle} {middle})"/>"#,
            css(ink),
            quarter * 4. - length,
            from + turn * 360.,
        )
    };
    Picture::new(format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {side} {side}" width="{side}" height="{side}">{}{}</svg>"#,
        arc(head, 225., quarter),
        arc(track, 315., quarter * 3.),
    ))
}

/// Inter's content area and its ascent, in ems, as Chromium sets a line of it: where a line's baseline is.
const CONTENT: f32 = 1.2102;
const ASCENT: f32 = 0.9574;

impl RenderOnce for Spinner {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let (track, head) = match self.props.tone {
            SpinnerTone::Live => (colour(theme.live_dim), colour(theme.live)),
            // `color-mix(in srgb, currentColor 30%, transparent)` and `currentColor`.
            SpinnerTone::OnFill => {
                let current = window.text_style().color;
                (wash(current, ON_FILL_TRACK), current)
            }
        };
        // With less motion it stands still, and still reads as busy: three-quarters dim.
        let side = self.props.size.side();
        // As a browser draws a border: down to whole device pixels, 1 at a scale of 1 and 3 at 2.
        let ring = crate::css::el::snapped(RING, window.scale_factor());
        // The scene shows it going round, but while the gallery captures.
        let by_scene = !cx.reduce_motion() && !loops::held() && !loops::sampled();
        let turn = match by_scene {
            true => 0.,
            false => looping(&self.id, TURN, window, cx).unwrap_or(0.),
        };
        let wheel = match by_scene {
            true => {
                let turns = (0..TURNS).map(|at| at as f32 / TURNS as f32);
                let turns = turns
                    .map(|turn| drawn(side, ring, track, head, turn))
                    .collect();
                Flipped::new(self.id.clone(), turns, TURN, window, cx).into_any_element()
            }
            false => canvas_again(
                |_, _, _| {},
                move |bounds, _, window, _| wheel(bounds, ring, track, head, turn, window),
            )
            .size_full()
            .into_any_element(),
        };
        let side = px(side);
        let mut spin = div().flex_none().size(side);
        spin.style().refine(&self.style);
        // `.spin`, which the motion capture samples turning.
        let spin = spin.child(wheel).looping_part(
            "spin",
            Looped {
                rotate: Some(turn * 360.),
                // Its own transform turns it and no more, as a pressed button round it scales it.
                scale: Some(1.),
                ..Looped::default()
            },
        );
        let Some(label) = self.props.label else {
            return spin.into_any_element();
        };
        // `<span role="status">`: Chromium names a status by nothing but an aria-label, so its words are read as what
        // it holds, not as its name.
        // Its box is the line the wheel sits in, as tall as the line height where it stands, the wheel on its
        // baseline: an item of a flex or a grid, as it is wherever the kit puts one, is a block of that one line.
        let style = window.text_style();
        let font = f32::from(style.font_size.to_pixels(window.rem_size()));
        let line = f32::from(style.line_height_in_pixels(window.rem_size()));
        let baseline = (line - CONTENT * font) / 2. + ASCENT * font;
        El::new()
            .tag("span")
            .attr("role", "status")
            .on(div().id(self.id).role(Role::Status))
            .style("display", "flex")
            .style("flex", "none")
            .style("box-sizing", "border-box")
            .style("height", format!("{line}px"))
            .style(
                "padding-top",
                format!("{}px", (baseline - self.props.size.side()).max(0.)),
            )
            .finish(|status| {
                status
                    .aria(Aria {
                        live: Some(Live::Polite),
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
            })
            .element(spin)
            .element(VisuallyHidden::new(label))
            .into_any_element()
    }
}
