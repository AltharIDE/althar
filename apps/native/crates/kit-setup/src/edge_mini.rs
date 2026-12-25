//! `setup/EdgeMini`: where Althar shows while you work in another app, in small: the top of a screen or the corner
//! of a taskbar, with Althar's mark or island where it would be, drawn in a few strokes for a module that says where
//! it shows. Round a Mac's notch, beside it in the menu bar, in the menu bar of a Mac without one, in Windows' tray
//! beside the clock, in the tray at the end of a Linux desktop's top bar, or nowhere at all on a desktop without a
//! tray. Only a picture: nothing in it says anything or can be pressed.
//!
//! The screen's light (a `radial-gradient`, with a `color-mix(in oklab)` in it) and the tray's caret (a corner
//! turned 45°) are drawn as SVG pictures beside their `El`s: the engine draws neither a radial gradient nor a turn.

use althar_kit::{
    ActiveTheme as _,
    css::{El, Module, el},
    foundations::{
        Logo,
        picture::{Picture, css},
        vocabulary::EdgeSpot,
    },
    theme::colour,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, RenderOnce, Rgba, Styled as _, Window, div,
    px,
};
use serde::Deserialize;

use crate::oklab::mix_oklab;

static STYLES: Module = Module::new("setup/EdgeMini/EdgeMini.module.css");

/// What a story's JSON gives it.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct EdgeMiniProps {
    pub spot: EdgeSpot,
    /// How much larger than a module draws it (58 by 36), for a page that shows it on its own.
    #[serde(default)]
    pub scale: Option<f32>,
}

/// The edge of a screen in small, with Althar where it shows on this system.
#[derive(IntoElement)]
pub struct EdgeMini {
    props: EdgeMiniProps,
}

impl EdgeMini {
    pub fn new(spot: EdgeSpot) -> EdgeMini {
        EdgeMini {
            props: EdgeMiniProps { spot, scale: None },
        }
    }

    pub fn props(mut self, props: EdgeMiniProps) -> EdgeMini {
        self.props = props;
        self
    }

    pub fn scale(mut self, scale: f32) -> EdgeMini {
        self.props.scale = Some(scale);
        self
    }
}

fn rgb(hex: u32) -> Rgba {
    Rgba {
        r: ((hex >> 16) & 0xff) as f32 / 255.,
        g: ((hex >> 8) & 0xff) as f32 / 255.,
        b: (hex & 0xff) as f32 / 255.,
        a: 1.,
    }
}

/// The screen's light, 58 by 36 with its corners round: `.mini`'s gradient, or `.windows`'.
fn light(windows: bool, cx: &App) -> AnyElement {
    let live = colour(cx.theme().tokens.live);
    // `radial-gradient(<rx>% <ry>% at <cx>% <cy>%, stops)`: an ellipse of those shares of the box, round that point.
    let (rx, ry, cx_, cy, stops) = if windows {
        (
            1.1 * 58.,
            1.2 * 36.,
            0.7 * 58.,
            0.,
            vec![
                (0., "#cfd8ff".to_owned()),
                (0.45, "#8ea2f5".to_owned()),
                (1., "#4b5fd8".to_owned()),
            ],
        )
    } else {
        (
            1.2 * 58.,
            1.2 * 36.,
            0.5 * 58.,
            1.3 * 36.,
            vec![
                (0., css(mix_oklab(live, 0.7, rgb(0xffd2b0)))),
                (0.4, css(live)),
                (0.85, "#151a3d".to_owned()),
            ],
        )
    };
    let stops: String = stops
        .iter()
        .map(|(at, colour)| format!(r#"<stop offset="{at}" stop-color="{colour}"/>"#))
        .collect();
    let svg = format!(
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="58" height="36" viewBox="0 0 58 36">"#,
            r#"<defs><radialGradient id="g" gradientUnits="userSpaceOnUse" cx="0" cy="0" r="1" "#,
            r#"gradientTransform="translate({cx} {cy}) scale({rx} {ry})">{stops}</radialGradient></defs>"#,
            r#"<rect width="58" height="36" rx="7" fill="url(#g)"/>"#,
            // `.mini`'s `box-shadow: inset 0 0 0 0.5px`, which the picture would else cover.
            r##"<rect x="0.25" y="0.25" width="57.5" height="35.5" rx="6.75" fill="none" stroke="#14141c" "##,
            r#"stroke-opacity="0.2" stroke-width="0.5"/></svg>"#
        ),
        cx = cx_,
        cy = cy,
        rx = rx,
        ry = ry,
        stops = stops,
    );
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .bottom_0()
        .child(Picture::new(svg))
        .into_any_element()
}

/// The tray's caret: a corner 3 by 3, its top and left edges drawn 1px, turned 45°.
/// The date's two lines. Under a `zoom` Chromium keeps the gap between them, zoomed, to a 64th of a px, rounded down, before it
/// lays anything out: a hair less, by which the second starts a pixel higher.
fn date(scale: Option<f32>) -> El {
    span("date")
        .when_some(scale, |date, scale| {
            let gap = (scale * 64.).floor() / 64. / scale;
            date.style("gap", format!("{gap}px"))
        })
        .child(El::new().tag("i"))
        .child(El::new().tag("i"))
}

fn caret(cx: &App) -> El {
    let ink = match cx.theme().appearance {
        althar_kit::Appearance::Light => "rgba(20,20,28,0.6)",
        althar_kit::Appearance::Dark => "rgba(255,255,255,0.6)",
    };
    // The box is 3 by 3, its borders inside it (`box-sizing: border-box`), turned round its middle; the picture a
    // px larger, so the turned corner isn't cut.
    let svg = format!(
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="5" height="5" viewBox="-1 -1 5 5">"#,
            r#"<g transform="rotate(45 1.5 1.5)"><path d="M0.5 3 V0.5 H3" fill="none" stroke="{ink}" stroke-width="1"/></g></svg>"#
        ),
        ink = ink,
    );
    el(&STYLES, "caret")
        .tag("span")
        .style("border", "0")
        .style("position", "relative")
        .style("width", "3px")
        .style("height", "3px")
        .element(
            div()
                .absolute()
                .left(px(-1.))
                .top(px(-1.))
                .w(px(5.))
                .h(px(5.))
                .child(Picture::new(svg)),
        )
}

/// Althar's mark, in the bar.
fn mark() -> El {
    el(&STYLES, "mark")
        .tag("span")
        .child(El::new().tag("svg").styling(Logo::new().size(8.)))
}

fn span(class: &'static str) -> El {
    el(&STYLES, class).tag("span")
}

impl RenderOnce for EdgeMini {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let EdgeMiniProps { spot, scale } = self.props;
        let frame = match spot {
            EdgeSpot::Island | EdgeSpot::MenuBesideNotch | EdgeSpot::MenuBar => "mini",
            EdgeSpot::WindowsTray => "mini windows",
            EdgeSpot::LinuxTray | EdgeSpot::WindowOnly => "mini linux",
        };
        let drawing = match spot {
            EdgeSpot::Island => span("bar").child(span("apple")).child(span("word")).child(
                span("island")
                    .child(span("wing").child(El::new().tag("svg").styling(Logo::new().size(7.))))
                    .child(span("notch"))
                    .child(span("wing").child(El::new().tag("i"))),
            ),
            EdgeSpot::MenuBesideNotch | EdgeSpot::MenuBar => {
                let bar = span("bar").child(span("apple")).child(span("word"));
                let bar = match spot {
                    EdgeSpot::MenuBesideNotch => {
                        bar.child(span("island notchAlone").child(span("notch")))
                    }
                    _ => bar,
                };
                bar.child(span("end").child(mark()).child(span("clock")))
            }
            EdgeSpot::WindowsTray => span("taskbar").child(
                span("tray")
                    .child(caret(cx))
                    .child(
                        span("mark inkMark")
                            .child(El::new().tag("svg").styling(Logo::new().size(8.))),
                    )
                    .child(span("glyph"))
                    .child(date(scale)),
            ),
            EdgeSpot::LinuxTray | EdgeSpot::WindowOnly => {
                let end = span("end");
                let end = match spot {
                    EdgeSpot::LinuxTray => end.child(mark()),
                    _ => end,
                };
                span("bar")
                    .child(span("word"))
                    .child(match scale {
                        None => span("clockMiddle"),
                        // Its middle by its place, not a transform: under a `zoom` it is on whole pixels, as all of it is.
                        Some(_) => {
                            (span("clockMiddle").style("translate", "none")).style("left", "24.5px")
                        }
                    })
                    .child(end.child(span("glyph light")))
            }
        };
        let mini = el(&STYLES, frame)
            .tag("span")
            .attr("aria-hidden", "true")
            .element(light(spot == EdgeSpot::WindowsTray, cx))
            .child(drawing);
        let Some(scale) = scale else {
            return mini.into_any_element();
        };
        // `zoom`: drawn that much bigger from its corner, in a box of the size it comes to, so what is around it makes that
        // room.
        div()
            .flex_none()
            .w(px(58. * scale))
            .h(px(36. * scale))
            .child(mini.style("zoom", scale.to_string()))
            .into_any_element()
    }
}
