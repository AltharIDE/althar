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
use gpui_kit::{
    AnyElement, App, Hsla, IntoElement, ParentElement as _, RenderOnce, Rgba, Styled as _, Window,
    div, px,
};
use serde::Deserialize;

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

/// A colour's channels in OKLab, from sRGB.
fn oklab(colour: Rgba) -> [f32; 3] {
    let linear = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let (r, g, b) = (linear(colour.r), linear(colour.g), linear(colour.b));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// sRGB from OKLab.
fn from_oklab([l, a, b]: [f32; 3]) -> Rgba {
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let encoded = |c: f32| {
        let c = c.clamp(0., 1.);
        if c <= 0.003_130_8 {
            12.92 * c
        } else {
            1.055 * c.powf(1. / 2.4) - 0.055
        }
    };
    Rgba {
        r: encoded(4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_),
        g: encoded(-1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_4 * s_),
        b: encoded(-0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_),
        a: 1.,
    }
}

/// `color-mix(in oklab, a share, b)`.
fn mix_oklab(a: Hsla, share: f32, b: Rgba) -> Hsla {
    let (from, to) = (oklab(a.to_rgb()), oklab(b));
    from_oklab([
        from[0] * share + to[0] * (1. - share),
        from[1] * share + to[1] * (1. - share),
        from[2] * share + to[2] * (1. - share),
    ])
    .into()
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
                    .child(
                        span("date")
                            .child(El::new().tag("i"))
                            .child(El::new().tag("i")),
                    ),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_goes_to_oklab_and_back() {
        let colour = rgb(0x2f5bea);
        let back = from_oklab(oklab(colour));
        assert!((back.r - colour.r).abs() < 0.002);
        assert!((back.g - colour.g).abs() < 0.002);
        assert!((back.b - colour.b).abs() < 0.002);
    }

    #[test]
    fn a_mix_of_all_of_one_is_that_one() {
        let live: Hsla = rgb(0x2f5bea).into();
        let mixed = mix_oklab(live, 1., rgb(0xffd2b0)).to_rgb();
        assert!((mixed.b - rgb(0x2f5bea).b).abs() < 0.002);
    }
}
