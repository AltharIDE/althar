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
    ActiveTheme,
    control::{eased, eased_number, focus_handle, focus_ring},
    forced::{self, Kind},
    foundations::picture::Picture,
    observe::Observe,
    primitives::{ClickHandler, Pressable},
    theme::{colour, wash},
};
use althar_tokens::{self as tokens, Rgba};
use althar_words::{types::WindowButtonsText, words};
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, Hsla, InteractiveElement, IntoElement,
    ParentElement, Refineable, RenderOnce, StatefulInteractiveElement, StyleRefinement, Styled,
    Window, div, prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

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

/// The dots' colours as they are pointed at or focused: a Mac's red, amber and green (`.lights:hover .close::before`).
const DOT_CLOSE: Rgba = Rgba::hex(0xe0685c);
const DOT_MINIMIZE: Rgba = Rgba::hex(0xdfa53f);
const DOT_MAXIMIZE: Rgba = Rgba::hex(0x62b04f);

/// `color-mix(in srgb, var(--window-close) 88%, white)`: Windows' close, pressed.
fn close_pressed() -> Hsla {
    let red = tokens::WINDOW_CLOSE;
    let mix = |channel: f32| channel * 0.88 + 0.12;
    colour(Rgba::mixed(mix(red.r), mix(red.g), mix(red.b), 1.))
}

/// Whether the pointer is over the dots, kept across frames: `.lights:hover` lights them all at once.
fn group_hovered(id: &ElementId, window: &mut Window, cx: &mut App) -> gpui_kit::Entity<bool> {
    window.use_keyed_state((id.clone(), "hovered"), cx, |_, _| false)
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
        let theme = cx.theme().tokens;

        // Each button's focus, kept with it, and what is forced on it, taken in order as they are made.
        let buttons: Vec<(WindowButtonName, FocusHandle, Option<ClickHandler>, &str)> = shown
            .iter()
            .map(|&name| {
                let (label, on_click) = match name {
                    WindowButtonName::Close => (text.close, self.on_close.clone()),
                    WindowButtonName::Minimize => (text.minimize, self.on_minimize.clone()),
                    WindowButtonName::Maximize => (
                        if props.maximized {
                            text.restore
                        } else {
                            text.maximize
                        },
                        self.on_toggle_maximize.clone(),
                    ),
                };
                let focus = focus_handle(&(id.clone(), name.key()).into(), window, cx);
                (name, focus, on_click, label)
            })
            .collect();
        let forced: Vec<_> = buttons
            .iter()
            .map(|(_, _, _, label)| forced::take(Kind::new("button").attr("aria-label", label)))
            .collect();

        // `.lights:hover`, `.lights:focus-within`: the dots light together.
        let hover_state = group_hovered(&id, window, cx);
        let lit = *hover_state.read(cx)
            || buttons
                .iter()
                .any(|(_, focus, _, _)| focus.is_focused(window))
            || forced.iter().any(|forced| forced.hover || forced.focus);

        let mut parts: Vec<AnyElement> = Vec::new();
        for ((name, focus, on_click, label), forced) in buttons.into_iter().zip(forced) {
            let button_id: ElementId = (id.clone(), name.key()).into();
            let (root, pointer) = Pressable {
                on_click,
                focus: Some(focus),
                ..Pressable::new(button_id.clone(), label.into(), forced)
            }
            .build(window, cx);
            let hovered = pointer.hovered;
            let held = pointer.held;
            let glyph = match (name, props.maximized) {
                (WindowButtonName::Close, _) => Glyph::Close,
                (WindowButtonName::Minimize, _) => Glyph::Minimize,
                (WindowButtonName::Maximize, false) => Glyph::Maximize,
                (WindowButtonName::Maximize, true) => Glyph::Restore,
            };
            let close = name == WindowButtonName::Close;
            let root = root
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .cursor_default();
            let part = match look {
                WindowButtonsLook::Dots => {
                    let dot = match (lit, name) {
                        (false, _) => colour(theme.traffic),
                        (true, WindowButtonName::Close) => colour(DOT_CLOSE),
                        (true, WindowButtonName::Minimize) => colour(DOT_MINIMIZE),
                        (true, WindowButtonName::Maximize) => colour(DOT_MAXIMIZE),
                    };
                    let dot = eased((button_id.clone(), "dot"), dot, window, cx);
                    let shown = lit || pointer.focus_visible;
                    let opacity = eased_number(
                        (button_id.clone(), "glyph"),
                        if shown { 1. } else { 0. },
                        window,
                        cx,
                    );
                    root.size(px(24.))
                        .child(
                            div()
                                .absolute()
                                .top(px(6.))
                                .left(px(6.))
                                .size(px(12.))
                                .rounded_full()
                                .bg(dot),
                        )
                        .child(
                            div()
                                .relative()
                                .size(px(8.))
                                .opacity(opacity)
                                .child(Picture::new(glyph_svg(look, glyph, 8.))),
                        )
                        // Round, close about its dot.
                        .when(pointer.focus_visible, |part| {
                            part.child(focus_ring(12., -4., cx))
                        })
                }
                WindowButtonsLook::Gnome => {
                    let ink = colour(theme.t_1);
                    let yaru =
                        props.tone == Some(WindowButtonsTone::Yaru) && close && (hovered || held);
                    let legacy = props.tone == Some(WindowButtonsTone::Legacy);
                    let disc = match (yaru, held, hovered, legacy) {
                        (true, _, _, _) => colour(tokens::WINDOW_CLOSE_YARU),
                        (false, true, _, false) => wash(ink, 0.26),
                        (false, true, _, true) => wash(ink, 0.22),
                        (false, false, true, false) => wash(ink, 0.16),
                        (false, false, true, true) => wash(ink, 0.12),
                        (false, false, false, false) => wash(ink, 0.10),
                        (false, false, false, true) => colour(tokens::Rgba::TRANSPARENT),
                    };
                    let disc = eased((button_id.clone(), "disc"), disc, window, cx);
                    let ink = if yaru {
                        colour(tokens::ON_WINDOW_CLOSE)
                    } else {
                        ink
                    };
                    root.size(px(24.))
                        .rounded_full()
                        .text_color(ink)
                        .child(div().absolute().inset_0().rounded_full().bg(disc))
                        .child(glyph_part(look, glyph, 16.))
                        .when(pointer.focus_visible, |part| {
                            part.child(focus_ring(12., 1., cx))
                        })
                }
                WindowButtonsLook::Kde => {
                    let ink = match (close && (hovered || held), hovered) {
                        (true, _) => colour(tokens::ON_WINDOW_CLOSE_SOFT),
                        (false, true) => colour(theme.t_1),
                        (false, false) => colour(theme.t_2),
                    };
                    let disc = match (close, held, hovered) {
                        (true, true, _) => colour(tokens::WINDOW_CLOSE_SOFT_PRESSED),
                        (true, false, true) => colour(tokens::WINDOW_CLOSE_SOFT),
                        (false, true, _) => wash(ink, 0.28),
                        (false, false, true) => wash(ink, 0.16),
                        _ => colour(tokens::Rgba::TRANSPARENT),
                    };
                    let disc = eased((button_id.clone(), "disc"), disc, window, cx);
                    root.size(px(22.))
                        .rounded_full()
                        .text_color(ink)
                        .child(div().absolute().inset(px(1.)).rounded_full().bg(disc))
                        .child(glyph_part(look, glyph, 16.))
                        .when(pointer.focus_visible, |part| {
                            part.child(focus_ring(11., 0., cx))
                        })
                }
                WindowButtonsLook::Windows => {
                    let ink = colour(theme.t_1);
                    let (background, ink) = match (close, held, hovered) {
                        (true, true, _) => (close_pressed(), colour(tokens::ON_WINDOW_CLOSE)),
                        (true, false, true) => (
                            colour(tokens::WINDOW_CLOSE),
                            colour(tokens::ON_WINDOW_CLOSE),
                        ),
                        (false, true, _) => (wash(ink, 0.05), ink),
                        (false, false, true) => (wash(ink, 0.08), ink),
                        _ => (colour(tokens::Rgba::TRANSPARENT), ink),
                    };
                    let background =
                        eased((button_id.clone(), "background"), background, window, cx);
                    let ink = eased((button_id.clone(), "color"), ink, window, cx);
                    root.w(px(46.))
                        .h_full()
                        .bg(background)
                        .text_color(ink)
                        .child(glyph_part(look, glyph, 16.))
                        .when(pointer.focus_visible, |part| {
                            part.child(focus_ring(0., -3., cx))
                        })
                }
            };
            parts.push(part.observe().into_any_element());
        }

        let pad = self.bar_pad;
        let mut root = div().id(id.clone()).flex_none().flex().on_hover({
            let hover_state = hover_state.clone();
            move |hovered, window, cx| {
                if *hover_state.read(cx) != *hovered {
                    hover_state.update(cx, |state, _| *state = *hovered);
                    window.refresh();
                }
            }
        });
        root = match look {
            WindowButtonsLook::Dots => root
                .self_center()
                .gap(px(4.))
                .w(px(84.))
                .mr(px(10.))
                .pl(px(4.)),
            WindowButtonsLook::Gnome => root
                .items_center()
                .gap(px(6.))
                .text_color(colour(theme.t_1)),
            WindowButtonsLook::Kde => root
                .items_center()
                .gap(px(4.))
                .text_color(colour(theme.t_2)),
            WindowButtonsLook::Windows => root
                .items_center()
                .self_stretch()
                .text_color(colour(theme.t_1))
                .when(props.side == Some(Side::End), |root| root.mr(px(-pad.1)))
                .when(props.side == Some(Side::Start), |root| root.ml(px(-pad.0))),
        };
        root.style().refine(&self.style);
        root.children(parts)
    }
}

/// A look's glyph in the button's own colour, over its disc: `position: relative`, so it paints over the `::before`.
fn glyph_part(look: WindowButtonsLook, glyph: Glyph, side: f32) -> impl IntoElement {
    div()
        .relative()
        .size(px(side))
        .child(Picture::new(glyph_svg(look, glyph, side)))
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
