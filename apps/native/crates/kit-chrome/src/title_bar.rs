//! `chrome/TitleBar`: the window's own bar. On macOS the system draws the traffic lights over it, so the bar keeps
//! their space clear; `lights: Drawn` draws the window's own buttons, wired to the window through [`TitleBarWindow`],
//! in the manner, the order and at the end `controls` says (the desktop's, ADR-098; Althar's dots at the start where
//! it says nothing); without a window (in stories and prototypes) they stand in, inert. What the bar holds is the
//! consumer's: the project, the rooms, the work's status, the panels. Its empty stretches drag the window.
//!
//! Drawn from `TitleBar.module.css`, its `-webkit-app-region` done by [`crate::window_drag`].

use std::rc::Rc;

use althar_kit::css::{El, Module, el};
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
};
use serde::Deserialize;

use crate::window_buttons::{Side, WindowButtons, WindowButtonsLook, WindowControls, dot_controls};

static STYLES: Module = Module::new("chrome/TitleBar/TitleBar.module.css");

/// What the bar keeps clear at its start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Lights {
    /// Room for the system's lights.
    #[default]
    Space,
    /// The window's own buttons.
    Drawn,
    /// No room.
    None,
}

/// What a story's JSON gives a bar, beside its content.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TitleBarProps {
    pub lights: Lights,
    /// Which buttons, whose manner, at which end; Althar's dots where it says nothing.
    pub controls: Option<WindowControls>,
}

pub type OnWindow = Rc<dyn Fn(&mut Window, &mut App)>;

/// The window, as the bar works it.
#[derive(Clone)]
pub struct TitleBarWindow {
    pub on_close: OnWindow,
    pub on_minimize: OnWindow,
    pub on_toggle_maximize: OnWindow,
    /// The window is maximized: the third button restores it.
    pub maximized: Option<bool>,
}

/// The window's own bar: `TitleBar::new("bar", props).child(…).end(…)`.
#[derive(IntoElement)]
pub struct TitleBar {
    id: ElementId,
    props: TitleBarProps,
    children: Vec<AnyElement>,
    end: Vec<AnyElement>,
    window: Option<TitleBarWindow>,
    style: StyleRefinement,
}

impl TitleBar {
    pub fn new(id: impl Into<ElementId>, props: TitleBarProps) -> TitleBar {
        TitleBar {
            id: id.into(),
            props,
            children: Vec::new(),
            end: Vec::new(),
            window: None,
            style: StyleRefinement::default(),
        }
    }

    /// From the left, after the lights.
    pub fn child(mut self, child: impl IntoElement) -> TitleBar {
        self.children.push(child.into_any_element());
        self
    }

    /// At the right end.
    pub fn end(mut self, end: impl IntoElement) -> TitleBar {
        self.end.push(end.into_any_element());
        self
    }

    /// With `lights: Drawn`: the window's own buttons, wired to the window; without it, inert placeholders.
    pub fn window(mut self, window: TitleBarWindow) -> TitleBar {
        self.window = Some(window);
        self
    }
}

impl Styled for TitleBar {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for TitleBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let controls = self.props.controls.clone().unwrap_or_else(dot_controls);
        let drawn = self.props.lights == Lights::Drawn;
        // Althar's dots with no window to work keep their old placeholder: the dots alone, coloured as the bar is
        // pointed at.
        let placeholder =
            drawn && self.window.is_none() && controls.look == WindowButtonsLook::Dots;
        let id = self.id.clone();
        let window_does = self.window.clone();
        let buttons = move |side: Side| -> Option<WindowButtons> {
            let names = match side {
                Side::Start => &controls.start,
                Side::End => &controls.end,
            };
            if !drawn || placeholder || names.is_empty() {
                return None;
            }
            let mut buttons = WindowButtons::new((
                id.clone(),
                SharedString::from(match side {
                    Side::Start => "buttons-start",
                    Side::End => "buttons-end",
                }),
            ))
            .look(controls.look)
            .tone(controls.tone)
            .buttons(names.clone())
            .side(side)
            .bar_pad(12., 14.);
            if let Some(window) = &window_does {
                let (close, minimize, toggle) = (
                    window.on_close.clone(),
                    window.on_minimize.clone(),
                    window.on_toggle_maximize.clone(),
                );
                buttons = buttons
                    .on_close(move |_: &ClickEvent, window, cx| close(window, cx))
                    .on_minimize(move |_: &ClickEvent, window, cx| minimize(window, cx))
                    .on_toggle_maximize(move |_: &ClickEvent, window, cx| toggle(window, cx));
                if let Some(maximized) = window.maximized {
                    buttons = buttons.maximized(maximized);
                }
            }
            Some(buttons)
        };
        let end_buttons = buttons(Side::End);
        let mut bar = el(&STYLES, "bar")
            .tag("header")
            .on(crate::window_drag::drags(
                div().id(self.id.clone()).role(Role::Banner),
                &self.id,
                window,
                cx,
            ))
            .observed()
            .attr("data-drag", "")
            .refine(&self.style);
        // The web reads `s[`end-${look}`]`, which `localsConvention: 'camelCaseOnly'` leaves undefined: a desktop's
        // buttons at the end never get the closer padding `.end-gnome` and `.end-kde` mean to give them, so neither
        // do they here, as drawn.
        if self.props.lights == Lights::Space || placeholder {
            let mut lights = el(&STYLES, "lights")
                .tag("span")
                .attr("aria-hidden", "true");
            if placeholder {
                lights = lights.class(&STYLES, "drawn");
            }
            bar = bar.child(
                lights
                    .child(El::new().tag("i"))
                    .child(El::new().tag("i"))
                    .child(El::new().tag("i")),
            );
        } else if let Some(start) = buttons(Side::Start) {
            bar = bar.element(start);
        }
        // Over what is at the end where the bar is too narrow for both: CSS paints what is positioned, as the tabs in it
        // are, after what comes later and isn't, where the engine paints in the tree's order.
        let start = self
            .children
            .into_iter()
            .fold(el(&STYLES, "start").tag("div"), |start, child| {
                start.element(child)
            })
            .style("z-index", "1");
        bar = bar.child(start);
        if !self.end.is_empty() {
            let end = self
                .end
                .into_iter()
                .fold(el(&STYLES, "end").tag("div"), |end, child| {
                    end.element(child)
                });
            bar = bar.child(end);
        }
        if let Some(end) = end_buttons {
            bar = bar.element(end);
        }
        bar
    }
}

/// A thin rule between groups in the bar.
#[derive(IntoElement)]
pub struct TitleBarRule;

impl RenderOnce for TitleBarRule {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let rule: El = el(&STYLES, "rule").tag("span").attr("aria-hidden", "true");
        rule
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use althar_kit::observe::Observe as _;
    use gpui_kit::{ParentElement as _, Pixels, px};

    use super::*;
    use crate::offline::harness;

    fn kestrel() -> impl IntoElement {
        div()
            .id("kestrel")
            .role(Role::Button)
            .aria_label("Kestrel")
            .child("Kestrel")
            .observe()
    }

    fn gnome() -> TitleBarProps {
        TitleBarProps {
            lights: Lights::Drawn,
            controls: Some(WindowControls {
                look: WindowButtonsLook::Gnome,
                tone: None,
                start: Vec::new(),
                end: crate::window_buttons::default_buttons(WindowButtonsLook::Gnome),
            }),
        }
    }

    /// Draws the window's own buttons where asked, wired to the window.
    #[test]
    fn draws_the_windows_own_buttons_wired_to_the_window() {
        let (closed, toggled) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let mut app = harness::app();
        let (c, t) = (closed.clone(), toggled.clone());
        let cx = harness::open(&mut app, move |_, _| {
            let (c, t) = (c.clone(), t.clone());
            TitleBar::new("bar", gnome())
                .window(TitleBarWindow {
                    on_close: Rc::new(move |_, _| c.set(c.get() + 1)),
                    on_minimize: Rc::new(|_, _| {}),
                    on_toggle_maximize: Rc::new(move |_, _| t.set(t.get() + 1)),
                    maximized: Some(true),
                })
                .child(kestrel())
                .end(div().child("Status"))
                .into_any_element()
        });
        let close = harness::node(cx, Role::Button, "Close the window");
        harness::click(harness::middle(&close), cx);
        let restore = harness::node(cx, Role::Button, "Restore the window");
        harness::click(harness::middle(&restore), cx);
        assert_eq!((closed.get(), toggled.get()), (1, 1));
        assert!(harness::texts(cx).iter().any(|t| t == "Status"));
    }

    /// Where asked to draw Althar's dots with no window to wire it draws inert ones; the system's lights keep their
    /// room, and none keeps none.
    #[test]
    fn keeps_the_systems_room_or_none_and_draws_inert_dots() {
        let left = |lights: Lights| -> Pixels {
            let mut app = harness::app();
            let cx = harness::open(&mut app, move |_, _| {
                TitleBar::new(
                    "bar",
                    TitleBarProps {
                        lights,
                        controls: None,
                    },
                )
                .child(kestrel())
                .into_any_element()
            });
            let button = harness::node(cx, Role::Button, "Kestrel");
            assert!(
                harness::nodes(cx)
                    .iter()
                    .all(|n| n.node.role() != Role::Button || n.bounds == button.bounds),
                "no window button"
            );
            button.bounds.origin.x
        };
        // As wide as macOS draws its lights (62px, 6px of margin), and the bar's gap after them.
        assert_eq!(left(Lights::Space) - left(Lights::None), px(62. + 6. + 14.));
        assert_eq!(left(Lights::Drawn), left(Lights::Space));
    }
    /// The window's buttons in the order they were drawn, by name.
    fn buttons(cx: &mut gpui_kit::VisualTestContext) -> Vec<String> {
        harness::nodes(cx)
            .into_iter()
            .filter(|n| n.node.role() == Role::Button)
            .map(|n| n.node.label().unwrap_or_default().to_string())
            .collect()
    }

    /// Puts them at its end, after what the bar holds, where the desktop does.
    #[test]
    fn puts_them_at_its_end_after_what_the_bar_holds_where_the_desktop_does() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, |_, _| {
            let mut props = gnome();
            if let Some(controls) = props.controls.as_mut() {
                controls.end = vec![
                    crate::window_buttons::WindowButtonName::Minimize,
                    crate::window_buttons::WindowButtonName::Close,
                ];
            }
            TitleBar::new("bar", props)
                .child(
                    div()
                        .id("project")
                        .role(Role::Button)
                        .aria_label("Project")
                        .child("Project")
                        .observe(),
                )
                .end(
                    div()
                        .id("panel")
                        .role(Role::Button)
                        .aria_label("Panel")
                        .child("Panel")
                        .observe(),
                )
                .into_any_element()
        });
        assert_eq!(
            buttons(cx),
            [
                "Project",
                "Panel",
                "Minimize the window",
                "Close the window"
            ]
        );
    }

    /// Draws none where the window manager draws the frame.
    #[test]
    fn draws_none_where_the_window_manager_draws_the_frame() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, |_, _| {
            TitleBar::new(
                "bar",
                TitleBarProps {
                    lights: Lights::None,
                    controls: None,
                },
            )
            .child(div().child("Project"))
            .into_any_element()
        });
        assert!(buttons(cx).is_empty());
    }
}
