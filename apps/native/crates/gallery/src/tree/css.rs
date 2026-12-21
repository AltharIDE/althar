//! An element's CSS as the kit's engine reads it (`althar_kit::css`): the declarations of the browser's own sheet for
//! the tag, of each CSS-module class registered for it, and of its inline `style`, each over the last. What is the
//! gallery's own is here: an inline `style` as React writes one (camelCase, a number in px), read from a story's
//! data.

pub use althar_kit::css::value::*;

use crate::data::Value;

/// A React style object, read as the declarations it comes to.
pub trait ReadStyle {
    /// Reads a React style object over what's read already.
    fn read_style(&mut self, style: &Value, reading: &Reading);
}

impl ReadStyle for Css {
    fn read_style(&mut self, style: &Value, reading: &Reading) {
        let Some(entries) = style.entries() else {
            return;
        };
        for (key, value) in entries.iter() {
            let name = kebab(key);
            let text = match value {
                Value::String(text) => text.to_string(),
                Value::Number(number) if unitless(&name) || name.starts_with("--") => {
                    number.to_string()
                }
                Value::Number(number) => format!("{number}px"),
                _ => continue,
            };
            self.declare(&name, &text, reading);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use althar_kit::{text::Case, theme::colour};
    use althar_tokens as tokens;
    use gpui_kit::{Overflow, Position};

    use super::{Css, Display, Len, LineHeight, Paint, ReadStyle as _, Reading, Track, kebab};
    use crate::data::Value;

    fn read(style: &str, var: &dyn Fn(&str) -> Option<Rc<str>>) -> Css {
        let reading = Reading {
            theme: &tokens::Theme::LIGHT,
            var,
            viewport: (900., 900.),
        };
        let mut css = Css::default();
        let style: Value = serde_json::from_str(style).unwrap();
        css.read_style(&style, &reading);
        css
    }

    fn none(_: &str) -> Option<Rc<str>> {
        None
    }

    #[test]
    fn names_react_keys_as_css_does() {
        assert_eq!(kebab("paddingTop"), "padding-top");
        assert_eq!(kebab("WebkitLineClamp"), "-webkit-line-clamp");
        assert_eq!(kebab("--lane-min"), "--lane-min");
        assert_eq!(kebab("width"), "width");
    }

    #[test]
    fn reads_numbers_as_px_and_lengths_in_their_units() {
        let css = read(
            r#"{ "width": 340, "maxWidth": "min(560px, 100%)", "height": "100vh", "minHeight": "calc(100vw - 32px)",
                 "padding": "18px 22px", "paddingTop": 60, "margin": "0 auto", "flex": 1, "opacity": 0.85,
                 "zoom": 0.62, "scale": "0.8", "letterSpacing": "0.06em" }"#,
            &none,
        );
        assert_eq!(css.width, Some(Len::Px(340.)));
        assert_eq!(css.max_width, Some(Len::AtMost(560., 1.)));
        assert_eq!(css.height, Some(Len::Px(900.)));
        assert_eq!(css.min_height, Some(Len::Px(868.)));
        assert_eq!(
            css.padding,
            [
                Some(Len::Px(60.)),
                Some(Len::Px(22.)),
                Some(Len::Px(18.)),
                Some(Len::Px(22.))
            ]
        );
        assert_eq!(css.margin[1], Some(Len::Auto));
        assert_eq!(
            (css.grow, css.shrink, css.basis),
            (Some(1.), Some(1.), Some(Len::Percent(0.)))
        );
        assert_eq!(css.opacity, Some(0.85));
        assert_eq!((css.zoom, css.scale), (Some(0.62), Some(0.8)));
        assert_eq!(css.letter_spacing, Some(Len::Em(0.06)));
        assert!(css.unread.is_empty(), "{:?}", css.unread);
    }

    #[test]
    fn reads_tokens_through_the_theme() {
        let theme = &tokens::Theme::LIGHT;
        let css = read(
            r#"{ "background": "var(--n-1)", "color": "var(--t-3)", "borderRadius": "var(--r)",
                 "boxShadow": "0 0 0 1px var(--line-2), var(--lift-card)", "border": "1px solid var(--line)",
                 "font": "500 10.5px/1 var(--font-label)" }"#,
            &none,
        );
        assert_eq!(css.background, Some(Paint::Colour(colour(theme.n_1))));
        assert_eq!(css.colour, Some(colour(theme.t_3)));
        assert_eq!(css.radius[0], Some(Len::Px(tokens::R)));
        let shadows = css.shadows.unwrap();
        assert_eq!(shadows.len(), 1 + theme.lift_card.len());
        assert_eq!(shadows[0].color, colour(theme.line_2));
        assert_eq!(f32::from(shadows[0].spread_radius), 1.);
        assert_eq!(css.border, [Some(1.); 4]);
        assert_eq!(css.border_colour, Some(colour(theme.line)));
        assert_eq!(css.weight, Some(500.));
        assert_eq!(css.font_size, Some(Len::Px(10.5)));
        assert_eq!(css.line_height, Some(LineHeight::Times(1.)));
        assert_eq!(css.fonts.unwrap()[0], tokens::FONT_LABEL[0]);
    }

    #[test]
    fn reads_a_custom_property_set_above() {
        let var = |name: &str| (name == "--measure").then(|| Rc::from("640px"));
        let css = read(
            r#"{ "maxWidth": "var(--measure)", "--lane-min": "186px" }"#,
            &var,
        );
        assert_eq!(css.max_width, Some(Len::Px(640.)));
        assert_eq!(css.vars, vec![(Rc::from("--lane-min"), Rc::from("186px"))]);
        let unset = read(r#"{ "width": "var(--nothing)" }"#, &none);
        assert_eq!(unset.width, None);
        assert_eq!(unset.unread.len(), 1);
        let fallback = read(r#"{ "width": "var(--nothing, 12px)" }"#, &none);
        assert_eq!(fallback.width, Some(Len::Px(12.)));
    }

    #[test]
    fn reads_layout_and_text() {
        let css = read(
            r#"{ "display": "grid", "gridTemplateColumns": "1fr 640px", "placeItems": "center", "gap": "6px 10px",
                 "position": "absolute", "right": 16, "overflow": "hidden", "whiteSpace": "nowrap",
                 "textOverflow": "ellipsis", "textTransform": "uppercase", "fontVariantNumeric": "tabular-nums",
                 "display2": 1 }"#,
            &none,
        );
        assert_eq!(css.display, Some(Display::Grid));
        assert_eq!(
            css.columns,
            Some(vec![
                Track::Fr {
                    share: 1.,
                    min_zero: false
                },
                Track::Fixed(Len::Px(640.))
            ])
        );
        assert_eq!(css.row_gap, Some(Len::Px(6.)));
        assert_eq!(css.column_gap, Some(Len::Px(10.)));
        assert_eq!(css.position, Some(Position::Absolute));
        assert_eq!(css.inset[1], Some(Len::Px(16.)));
        assert_eq!(css.overflow, Some((Overflow::Hidden, Overflow::Hidden)));
        assert_eq!(css.nowrap, Some(true));
        assert_eq!(css.ellipsis, Some(true));
        assert_eq!(css.case, Some(Some(Case::Upper)));
        assert_eq!(css.tabular, Some(true));
        assert_eq!(css.unread, vec!["display2: 1px".to_string()]);
        let grid = read(
            r#"{ "gridTemplateColumns": "repeat(2, minmax(0, 560px))" }"#,
            &none,
        );
        assert_eq!(grid.columns, Some(vec![Track::UpTo(560.); 2]));
    }

    #[test]
    fn reads_colours_as_css_writes_them() {
        let css = read(
            r##"{ "color": "rgba(244, 241, 234, 0.68)", "background": "#2b3bff" }"##,
            &none,
        );
        let rgba = gpui_kit::Rgba::from(css.colour.unwrap());
        assert!((rgba.r - 244. / 255.).abs() < 1e-3 && (rgba.a - 0.68).abs() < 1e-3);
        assert_eq!(
            css.background,
            Some(Paint::Colour(colour(tokens::Rgba::hex(0x2b3bff))))
        );
        let short = read(r##"{ "color": "#fff" }"##, &none);
        assert_eq!(short.colour, Some(colour(tokens::Rgba::hex(0xffffff))));
    }

    #[test]
    fn reads_css_text_as_a_module_writes_it() {
        let reading = Reading {
            theme: &tokens::Theme::LIGHT,
            var: &none,
            viewport: (900., 900.),
        };
        let mut css = Css::default();
        css.read_text(
            "display: flex; flex-direction: column; gap: 10px; padding: 12px;",
            &reading,
        );
        assert_eq!(css.display, Some(Display::Flex));
        assert_eq!(css.row_gap, Some(Len::Px(10.)));
        assert_eq!(css.padding[0], Some(Len::Px(12.)));
    }
}
