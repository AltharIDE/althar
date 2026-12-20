//! `primitives/Switch`: on or off, for a setting that takes effect at once.

use std::rc::Rc;

use althar_tokens as tokens;
use gpui_kit::{
    App, BoxShadow, ElementId, FocusHandle, IntoElement, ParentElement, Refineable, RenderOnce,
    Role, SharedString, StatefulInteractiveElement, StyleRefinement, Styled, Window, accesskit,
    div, point, prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::{
    ActiveTheme,
    aria::{Aria, AriaExt},
    control::{FOCUS_OFFSET, eased_number, eased_number_over, eased_over, focus_ring},
    forced::{self, Forced, Kind},
    observe::Observe,
    primitives::{button::DISABLED_OPACITY, pressable::Pressable},
    theme::colour,
};

/// `.switch`: 30 × 18, round.
const WIDTH: f32 = 30.;
const HEIGHT: f32 = 18.;
/// `.knob`: 14 px, 2 px in from the edge; 16 px wide while held.
const KNOB: f32 = 14.;
const KNOB_HELD: f32 = 16.;
const INSET: f32 = 2.;
/// `.knob`'s `box-shadow: 0 1px 2px rgba(20, 20, 28, 0.22)`, the module's own and in neither theme's tokens.
const KNOB_SHADOW: tokens::Rgba = tokens::Rgba::new(20. / 255., 20. / 255., 28. / 255., 0.22);

/// What a story's JSON gives a switch, beside its handler.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SwitchProps {
    pub checked: bool,
    /// Its name, when nothing on screen names it.
    pub label: Option<SharedString>,
    /// The line under its name.
    pub described_by: Option<SharedString>,
    pub disabled: bool,
}

type ChangeHandler = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// On or off, for a setting that takes effect at once: ink when on, a well when off. A press, or Space with focus on
/// it, turns it over; its knob slides across on the same spring as a selection and can turn back mid-way, and widens
/// while it's held. With less motion it moves at once.
#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    props: SwitchProps,
    on_change: Option<ChangeHandler>,
    focus: Option<FocusHandle>,
    forced: Forced,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl Switch {
    pub fn new(id: impl Into<ElementId>, checked: bool) -> Switch {
        Switch {
            id: id.into(),
            props: SwitchProps {
                checked,
                ..SwitchProps::default()
            },
            on_change: None,
            focus: None,
            forced: forced::take(Kind::new("button").role("switch")),
            style: StyleRefinement::default(),
        }
    }

    /// Everything a story's JSON gives it at once.
    pub fn props(mut self, props: SwitchProps) -> Switch {
        self.props = props;
        self
    }

    /// Its name, when nothing on screen names it; where words on screen do, the same words.
    pub fn label(mut self, label: impl Into<SharedString>) -> Switch {
        self.props.label = Some(label.into());
        self
    }

    /// The line under its name, read as its description.
    pub fn described_by(mut self, description: impl Into<SharedString>) -> Switch {
        self.props.described_by = Some(description.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Switch {
        self.props.disabled = disabled;
        self
    }

    pub fn track_focus(mut self, focus: &FocusHandle) -> Switch {
        self.focus = Some(focus.clone());
        self
    }

    /// Turned over: given what it's turned to.
    pub fn on_change(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Switch {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl Styled for Switch {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let SwitchProps {
            checked,
            label,
            described_by,
            disabled,
        } = self.props;
        let on_change = self.on_change.clone();
        let (root, pointer) = Pressable {
            disabled,
            on_click: on_change.map(|on_change| {
                Rc::new(
                    move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                        on_change(!checked, window, cx)
                    },
                ) as _
            }),
            focus: self.focus,
            description: described_by,
            ..Pressable::new(id.clone(), label.unwrap_or_default(), self.forced)
        }
        .build(window, cx);
        let theme = cx.theme().tokens;
        let hovered = pointer.hovered && !disabled;
        let held = pointer.held && !disabled;
        // Off, a hover greys it; on, a hover keeps it dark, since the off hover's grey would read as off.
        let track = match (checked, hovered) {
            (true, true) => theme.t_2,
            (true, false) => theme.ink_fill,
            (false, true) => theme.line_3,
            (false, false) => theme.line_2,
        };
        let track = eased_over(
            (id.clone(), "track"),
            colour(track),
            tokens::BASE,
            tokens::EASE,
            window,
            cx,
        );
        // On, the knob is the ink's own words on its fill: white on paper, dark on dark. It changes at once.
        let knob = colour(if checked {
            theme.on_ink
        } else {
            theme.knob_off
        });
        let slid = match (checked, held) {
            (true, true) => 10.,
            (true, false) => 12.,
            (false, _) => 0.,
        };
        let slid = eased_number_over(
            (id.clone(), "slide"),
            slid,
            tokens::SLIDE,
            tokens::EASE_SLIDE,
            window,
            cx,
        );
        let opacity = eased_number(
            (id.clone(), "opacity"),
            if disabled { DISABLED_OPACITY } else { 1. },
            window,
            cx,
        );

        let mut switch = root
            .role(Role::Switch)
            .aria_toggled(if checked {
                accesskit::Toggled::True
            } else {
                accesskit::Toggled::False
            })
            .relative()
            .flex_none()
            .w(px(WIDTH))
            .h(px(HEIGHT))
            .rounded(px(HEIGHT / 2.))
            .bg(track)
            .opacity(opacity);
        switch.style().refine(&self.style);
        switch
            .child(
                div()
                    .absolute()
                    .top(px(INSET))
                    .left(px(INSET + slid))
                    .w(px(if held { KNOB_HELD } else { KNOB }))
                    .h(px(KNOB))
                    .rounded(px(KNOB / 2.))
                    .bg(knob)
                    .shadow(vec![BoxShadow {
                        color: colour(KNOB_SHADOW),
                        offset: point(px(0.), px(1.)),
                        // `2px` of blur, as GPUI takes it: its deviation.
                        blur_radius: px(1.),
                        spread_radius: px(0.),
                        inset: false,
                    }]),
            )
            .when(pointer.focus_visible, |switch| {
                switch.child(focus_ring(HEIGHT / 2., FOCUS_OFFSET, cx))
            })
            .aria(Aria {
                disabled,
                ..Aria::default()
            })
            .observe()
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use gpui_kit::{IntoElement, accesskit};

    use super::Switch;
    use crate::primitives::harness::{app, click, keys, nodes, open};

    /// The story's play: on, a press turns it off and says so; Space turns it back on.
    #[test]
    fn a_press_and_space_turn_it() {
        let (on, heard) = (Rc::new(Cell::new(true)), Rc::new(Cell::new(None)));
        let mut app = app();
        let (state, said) = (on.clone(), heard.clone());
        let cx = open(&mut app, move |_, _| {
            let (state, said) = (state.clone(), said.clone());
            Switch::new("awake", state.get())
                .label("Keep awake")
                .on_change(move |next, _, _| {
                    state.set(next);
                    said.set(Some(next));
                })
                .into_any_element()
        });
        let switch = |cx: &mut gpui_kit::VisualTestContext| {
            nodes(cx)
                .into_iter()
                .find(|node| node.node.role() == accesskit::Role::Switch)
                .expect("a switch")
        };
        assert_eq!(switch(cx).node.toggled(), Some(accesskit::Toggled::True));
        click(switch(cx).bounds.center(), cx);
        assert_eq!((on.get(), heard.get()), (false, Some(false)));
        assert_eq!(switch(cx).node.toggled(), Some(accesskit::Toggled::False));
        keys("space", cx);
        assert!(on.get());
        assert_eq!(switch(cx).node.toggled(), Some(accesskit::Toggled::True));
    }
}
