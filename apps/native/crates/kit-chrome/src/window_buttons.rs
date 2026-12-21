//! `chrome/WindowButtons`: the window's own buttons, where the system draws none: close, minimize, and maximize or
//! restore, in the manner of the desktop the window sits on (ADR-098). Each look follows its desktop's conventions,
//! its shapes, sizes and hover, with glyphs of Althar's own, never the desktop's artwork:
//!
//! - dots: Althar's own, the grey dots a Mac shows; the glyph and the colour come on hover and on focus.
//! - gnome: round, flat buttons with a faint disc that deepens on hover, as GNOME's header bars have.
//! - kde: thin glyphs, a chevron down to minimize and up to maximize, a disc on hover, a soft red disc with a dark
//!   glyph under close, as KDE's Breeze has.
//! - windows: rectangular caption buttons the bar's full height, red under close on hover, as Windows has.
//!
//! Every look's glyphs show at rest but the dots', which show on hover and on focus; none says what it does by colour
//! alone (WCAG 1.4.1), each is a real button with its name, and a keyboard reaches each.

use std::rc::Rc;

use althar_kit::{
    control::{Pointer, focus_handle},
    css::{Module, State, el},
    forced::{self, Kind},
    foundations::picture::Picture,
    primitives::{ClickHandler, Pressable},
};
use althar_words::{types::WindowButtonsText, words};
use gpui_kit::{
    App, ClickEvent, ElementId, InteractiveElement, IntoElement, RenderOnce, StyleRefinement,
    Styled, Window, div,
};
use serde::Deserialize;

static STYLES: Module = Module::new("chrome/WindowButtons/WindowButtons.module.css");

/// Whose manner the buttons are drawn in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WindowButtonsLook {
    #[default]
    Dots,
    Gnome,
    Kde,
    Windows,
}

/// A window button by what it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WindowButtonName {
    Close,
    Minimize,
    Maximize,
}

impl WindowButtonName {
    fn key(self) -> &'static str {
        match self {
            WindowButtonName::Close => "close",
            WindowButtonName::Minimize => "minimize",
            WindowButtonName::Maximize => "maximize",
        }
    }
}

/// A tuning of the GNOME look for a theme: adwaita (libadwaita's faint discs at rest), legacy (GTK 3's: a disc only as
/// one is pointed at; an unknown desktop's too), yaru (Ubuntu's: an orange close).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WindowButtonsTone {
    Adwaita,
    Legacy,
    Yaru,
}

/// Which end of a bar the buttons are at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Side {
    Start,
    End,
}

/// Which buttons a bar draws, whose manner, and at which end: as the desktop says (ADR-098).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowControls {
    pub look: WindowButtonsLook,
    #[serde(default)]
    pub tone: Option<WindowButtonsTone>,
    /// At the bar's start, left to right.
    pub start: Vec<WindowButtonName>,
    /// At the bar's end, left to right.
    pub end: Vec<WindowButtonName>,
}

/// Althar's own: the dots, at the start, as a Mac has them; what a bar draws where it isn't told.
pub fn dot_controls() -> WindowControls {
    WindowControls {
        look: WindowButtonsLook::Dots,
        tone: None,
        start: default_buttons(WindowButtonsLook::Dots),
        end: Vec::new(),
    }
}

/// Which buttons each look shows where it isn't told: a Mac's order for the dots, close last for the others.
pub fn default_buttons(look: WindowButtonsLook) -> Vec<WindowButtonName> {
    use WindowButtonName::*;
    match look {
        WindowButtonsLook::Dots => vec![Close, Minimize, Maximize],
        _ => vec![Minimize, Maximize, Close],
    }
}

/// The buttons' words.
pub fn window_buttons_text() -> &'static WindowButtonsText {
    &words().kit.chrome.window_buttons
}

/// What a story's JSON gives the buttons, beside their handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WindowButtonsProps {
    /// The window is maximized: the maximize button restores it.
    pub maximized: bool,
    /// Whose manner they're drawn in.
    pub look: WindowButtonsLook,
    /// With the GNOME look, the theme's tuning.
    pub tone: Option<WindowButtonsTone>,
    /// Which show, in order; the look's own three where not given.
    pub buttons: Option<Vec<WindowButtonName>>,
    /// Which end of the bar they're at: a look the bar's full height reaches its edge.
    pub side: Option<Side>,
}

/// The window's own buttons: `WindowButtons::new("window").look(WindowButtonsLook::Gnome)`.
#[derive(IntoElement)]
pub struct WindowButtons {
    id: ElementId,
    props: WindowButtonsProps,
    on_close: Option<ClickHandler>,
    on_minimize: Option<ClickHandler>,
    on_toggle_maximize: Option<ClickHandler>,
    /// The bar's own padding at its ends (`--bar-pad-start`, `--bar-pad-end`), which the Windows look reaches past.
    bar_pad: (f32, f32),
    /// Words in place of the buttons' own.
    text: Option<WindowButtonsText>,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl WindowButtons {
    pub fn new(id: impl Into<ElementId>) -> WindowButtons {
        WindowButtons::from_props(id, WindowButtonsProps::default())
    }

    pub fn from_props(id: impl Into<ElementId>, props: WindowButtonsProps) -> WindowButtons {
        WindowButtons {
            id: id.into(),
            props,
            on_close: None,
            on_minimize: None,
            on_toggle_maximize: None,
            bar_pad: (12., 12.),
            text: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn maximized(mut self, maximized: bool) -> WindowButtons {
        self.props.maximized = maximized;
        self
    }

    pub fn look(mut self, look: WindowButtonsLook) -> WindowButtons {
        self.props.look = look;
        self
    }

    pub fn tone(mut self, tone: Option<WindowButtonsTone>) -> WindowButtons {
        self.props.tone = tone;
        self
    }

    pub fn buttons(mut self, buttons: Vec<WindowButtonName>) -> WindowButtons {
        self.props.buttons = Some(buttons);
        self
    }

    pub fn side(mut self, side: Side) -> WindowButtons {
        self.props.side = Some(side);
        self
    }

    /// The bar's padding at its start and end, which the Windows look's buttons reach past to the window's edge.
    pub fn bar_pad(mut self, start: f32, end: f32) -> WindowButtons {
        self.bar_pad = (start, end);
        self
    }

    pub fn text(mut self, text: WindowButtonsText) -> WindowButtons {
        self.text = Some(text);
        self
    }

    pub fn on_close(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> WindowButtons {
        self.on_close = Some(Rc::new(handler));
        self
    }

    pub fn on_minimize(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> WindowButtons {
        self.on_minimize = Some(Rc::new(handler));
        self
    }

    pub fn on_toggle_maximize(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> WindowButtons {
        self.on_toggle_maximize = Some(Rc::new(handler));
        self
    }
}

impl Styled for WindowButtons {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// What a look's glyph is: its own drawing on a 16-unit grid, by hand, strokes only.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Glyph {
    Close,
    Minimize,
    Maximize,
    Restore,
}

/// Each look's glyphs, as the web's `GLYPHS` draws them.
fn drawing(look: WindowButtonsLook, glyph: Glyph) -> &'static str {
    use Glyph::*;
    use WindowButtonsLook::*;
    match (look, glyph) {
        (Dots, Close) => r#"<path d="m4 4 8 8M12 4l-8 8"/>"#,
        (Dots, Minimize) => r#"<path d="M3 8h10"/>"#,
        (Dots, Maximize) => r#"<rect x="3.5" y="3.5" width="9" height="9" rx="0.7"/>"#,
        (Dots, Restore) => r#"<path d="M5 3h8v8M3 5v8h8"/>"#,
        (Gnome, Close) => r#"<path d="m5 5 6 6m0-6-6 6"/>"#,
        (Gnome, Minimize) => r#"<path d="M5 10.5h6"/>"#,
        (Gnome, Maximize) => r#"<rect x="4.75" y="4.75" width="6.5" height="6.5" rx="1.25"/>"#,
        (Gnome, Restore) => {
            r#"<path d="M6.5 4.25h4a1.25 1.25 0 0 1 1.25 1.25v4"/><rect x="4.25" y="6.5" width="5.25" height="5.25" rx="1.25"/>"#
        }
        (Kde, Close) => r#"<path d="m5 5 6 6m0-6-6 6"/>"#,
        (Kde, Minimize) => r#"<path d="m4.5 6.25 3.5 3.5 3.5-3.5"/>"#,
        (Kde, Maximize) => r#"<path d="m4.5 9.75 3.5-3.5 3.5 3.5"/>"#,
        (Kde, Restore) => r#"<path d="M8 4.25 11.75 8 8 11.75 4.25 8Z"/>"#,
        (Windows, Close) => r#"<path d="m3 3 10 10M13 3 3 13"/>"#,
        (Windows, Minimize) => r#"<path d="M3 8.5h10"/>"#,
        (Windows, Maximize) => r#"<rect x="3.5" y="3.5" width="9" height="9" rx="0.5"/>"#,
        (Windows, Restore) => {
            r#"<path d="M5.5 3.5h7v7"/><rect x="3.5" y="5.5" width="7" height="7" rx="0.5"/>"#
        }
    }
}

/// `.glyph`: a 16-unit drawing at `side` px, its strokes in `stroke` (`currentColor` for every look but the dots'),
/// as each look's rules set them.
fn glyph_svg(look: WindowButtonsLook, glyph: Glyph, side: f32) -> String {
    let (stroke, width, cap, join) = match look {
        // `.glyph`: the dots' own dark ink, whatever the theme.
        WindowButtonsLook::Dots => ("#4a3b33", 1.7, "round", "round"),
        WindowButtonsLook::Gnome => ("currentColor", 1.5, "round", "round"),
        WindowButtonsLook::Kde => ("currentColor", 1.25, "round", "round"),
        WindowButtonsLook::Windows => ("currentColor", 1., "butt", "miter"),
    };
    format!(
        r#"<svg width="{side}" height="{side}" viewBox="0 0 16 16" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="{stroke}" stroke-width="{width}" stroke-linecap="{cap}" stroke-linejoin="{join}">{}</svg>"#,
        drawing(look, glyph)
    )
}

impl RenderOnce for WindowButtons {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let props = self.props;
        let look = props.look;
        let text = self.text.unwrap_or(*window_buttons_text());
        let shown = props
            .buttons
            .clone()
            .unwrap_or_else(|| default_buttons(look));

        // What is forced on each button, taken in order as they are made.
        let buttons: Vec<(WindowButtonName, Option<ClickHandler>, &str)> = shown
            .iter()
            .map(|&name| match name {
                WindowButtonName::Close => (name, self.on_close.clone(), text.close),
                WindowButtonName::Minimize => (name, self.on_minimize.clone(), text.minimize),
                WindowButtonName::Maximize => (
                    name,
                    self.on_toggle_maximize.clone(),
                    if props.maximized {
                        text.restore
                    } else {
                        text.maximize
                    },
                ),
            })
            .collect();
        let forced: Vec<_> = buttons
            .iter()
            .map(|(_, _, label)| forced::take(Kind::new("button").attr("aria-label", label)))
            .collect();
        // A `States` cell that forces one of the dots lights them together: `.lights:hover`, `.lights:focus-within`.
        let (forced_hover, forced_focus) = (
            forced.iter().any(|forced| forced.hover),
            forced.iter().any(|forced| forced.focus),
        );

        // `<span className={look === 'dots' ? s.lights : s[look]} data-side data-tone>`
        let mut root = el(
            &STYLES,
            match look {
                WindowButtonsLook::Dots => "lights",
                WindowButtonsLook::Gnome => "gnome",
                WindowButtonsLook::Kde => "kde",
                WindowButtonsLook::Windows => "windows",
            },
        )
        .tag("span")
        .id(id.clone())
        .on(div().id(id.clone()))
        .refine(&self.style);
        if let Some(side) = props.side {
            // `margin: calc(-1 * var(--bar-pad-…, 12px))`: out to the window's edge, over the bar's own padding.
            let (pad, edge, said) = match side {
                Side::Start => (self.bar_pad.0, "margin-left", "start"),
                Side::End => (self.bar_pad.1, "margin-right", "end"),
            };
            root = root.attr("data-side", said);
            if look == WindowButtonsLook::Windows {
                root = root.style(edge, format!("{}px", -pad));
            }
        }
        if let Some(tone) = props.tone {
            root = root.attr(
                "data-tone",
                match tone {
                    WindowButtonsTone::Yaru => "yaru",
                    WindowButtonsTone::Legacy => "legacy",
                    WindowButtonsTone::Adwaita => "adwaita",
                },
            );
        }
        if look == WindowButtonsLook::Dots && forced_hover {
            root = root.pointer(Pointer {
                hovered: true,
                ..Pointer::default()
            });
        }
        if look == WindowButtonsLook::Dots && forced_focus {
            root = root.state(State::FocusWithin, true);
        }

        for ((name, on_click, label), forced) in buttons.into_iter().zip(forced) {
            let button_id: ElementId = (id.clone(), name.key()).into();
            let focus = focus_handle(&button_id, window, cx);
            let (host, pointer) = Pressable {
                on_click,
                focus: Some(focus),
                ..Pressable::new(button_id.clone(), label.into(), forced)
            }
            .build(window, cx);
            let glyph = match (name, props.maximized) {
                (WindowButtonName::Close, _) => Glyph::Close,
                (WindowButtonName::Minimize, _) => Glyph::Minimize,
                (WindowButtonName::Maximize, false) => Glyph::Maximize,
                (WindowButtonName::Maximize, true) => Glyph::Restore,
            };
            let side = if look == WindowButtonsLook::Dots {
                8.
            } else {
                16.
            };
            // `<button className={s[name]}>` with its `<svg className={s.glyph}>`: the disc under it is the
            // button's `::before`, and the glyph's strokes take the button's ink.
            root = root.child(
                el(&STYLES, name.key())
                    .tag("button")
                    .id((button_id.clone(), "button"))
                    .pointer(pointer)
                    .on(host.cursor_default())
                    .observed()
                    .child(
                        el(&STYLES, "glyph")
                            .tag("svg")
                            .element(Picture::new(glyph_svg(look, glyph, side))),
                    ),
            );
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{IntoElement, ParentElement, Role, Styled};

    use super::{WindowButtonName, WindowButtons, WindowButtonsLook};
    use crate::chrome_button::harness::*;

    fn names(cx: &mut gpui_kit::VisualTestContext) -> Vec<String> {
        nodes(cx)
            .into_iter()
            .filter(|node| node.node.role() == Role::Button)
            .map(|node| node.node.label().unwrap_or_default().to_string())
            .collect()
    }

    /// In each manner, they are named buttons that act.
    #[test]
    fn in_each_manner_they_are_named_buttons_that_act() {
        use WindowButtonsLook::*;
        for look in [Dots, Gnome, Kde, Windows] {
            let (close, minimize, maximize) =
                (Count::default(), Count::default(), Count::default());
            let mut app = app();
            let counts = (close.clone(), minimize.clone(), maximize.clone());
            let cx = open(&mut app, move |_, _| {
                let (close, minimize, maximize) = counts.clone();
                gpui_kit::div()
                    .flex()
                    .h(gpui_kit::px(32.))
                    .child(
                        WindowButtons::new("window")
                            .look(look)
                            .on_close(move |_, _, _| close.bump())
                            .on_minimize(move |_, _, _| minimize.bump())
                            .on_toggle_maximize(move |_, _, _| maximize.bump()),
                    )
                    .into_any_element()
            });
            for name in [
                "Close the window",
                "Minimize the window",
                "Maximize the window",
            ] {
                let button = node(cx, Role::Button, name);
                click(middle(&button), cx);
            }
            assert_eq!(
                [close.get(), minimize.get(), maximize.get()],
                [1, 1, 1],
                "{look:?}"
            );
        }
    }

    /// They show only the buttons asked for, in their order, and say restore once maximized.
    #[test]
    fn show_only_the_buttons_asked_for_and_say_restore_once_maximized() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            WindowButtons::new("window")
                .look(WindowButtonsLook::Gnome)
                .buttons(vec![WindowButtonName::Close])
                .into_any_element()
        });
        assert_eq!(names(cx), ["Close the window"]);
        let mut app = super::super::chrome_button::harness::app();
        let cx = open(&mut app, |_, _| {
            WindowButtons::new("window")
                .look(WindowButtonsLook::Kde)
                .buttons(vec![WindowButtonName::Maximize, WindowButtonName::Close])
                .maximized(true)
                .into_any_element()
        });
        assert_eq!(names(cx), ["Restore the window", "Close the window"]);
    }

    /// Each look's own three, where it isn't told: a Mac's order for the dots, close last for the others.
    #[test]
    fn each_look_has_its_own_order() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            WindowButtons::new("window").into_any_element()
        });
        assert_eq!(
            names(cx),
            [
                "Close the window",
                "Minimize the window",
                "Maximize the window"
            ]
        );
        let mut app = super::super::chrome_button::harness::app();
        let cx = open(&mut app, |_, _| {
            WindowButtons::new("window")
                .look(WindowButtonsLook::Windows)
                .into_any_element()
        });
        assert_eq!(
            names(cx),
            [
                "Minimize the window",
                "Maximize the window",
                "Close the window"
            ]
        );
    }
}
