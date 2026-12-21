//! `primitives/Switch`: on or off, for a setting that takes effect at once.

use std::rc::Rc;

use gpui_kit::{
    App, ElementId, FocusHandle, InteractiveElement, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, StyleRefinement, Styled, Window, accesskit, div,
};
use serde::Deserialize;

use crate::{
    aria::{Aria, AriaExt},
    css::{Module, el},
    forced::{self, Forced, Kind},
    observe::{Observe, ObservePart},
    primitives::pressable::Pressable,
};

static STYLES: Module = Module::new("primitives/Switch/Switch.module.css");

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
        let knob = id.clone();
        el(&STYLES, "switch")
            .tag("button")
            .attr("aria-checked", if checked { "true" } else { "false" })
            .id(id)
            .pointer(pointer)
            .disabled(disabled)
            .on(root.role(Role::Switch).aria_toggled(if checked {
                accesskit::Toggled::True
            } else {
                accesskit::Toggled::False
            }))
            .finish(move |switch| {
                switch
                    .aria(Aria {
                        disabled,
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
            })
            .refine(&self.style)
            .child(
                el(&STYLES, "knob")
                    .tag("span")
                    .on(div().id((knob, "knob")))
                    // Named as the web's motion names it, by its class: it slides as the switch turns.
                    .finish(|knob| knob.part("knob").into_any_element()),
            )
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

    /// `.knob` is a part the motion capture names, as the web's samples the knob its slide moves.
    #[test]
    fn the_knob_is_named_to_motion() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Switch::new("awake", true)
                .label("Keep awake")
                .into_any_element()
        });
        let parts = cx.update(|window, _| crate::observe::parts(window));
        assert!(parts.iter().any(|part| part.name == "knob"));
    }
}
