//! What the kit's buttons share beneath their looks: a `<button>`'s behaviour. Its role, its focus (a stop for Tab
//! unless disabled, and kept while it's focused as it becomes disabled, so Tab goes on from it), the pointer and Space
//! followed for `:hover` and `:active` ([`Pointer`]), a press by the pointer, Enter or Space, and a disabled button
//! swallowing a press so nothing under it hears it, as a browser's disabled button does; and what a part that wraps it
//! puts on it ([`Slotted`]), merged onto its own root as Radix's `Slot` merges a trigger's props onto its `asChild`.

use std::rc::Rc;

use gpui_kit::{
    App, ClickEvent, Div, ElementId, FocusHandle, InteractiveElement, MouseButton, Role,
    SharedString, Stateful, StatefulInteractiveElement, Styled, Window, accesskit, div,
    prelude::FluentBuilder as _,
};

use crate::{
    control::{Pointer, focus_handle},
    forced::Forced,
    slot::Slotted,
};

pub type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A button's behaviour, before its look.
pub struct Pressable {
    pub id: ElementId,
    /// Its name: its words, or its `aria-label`.
    pub name: SharedString,
    pub disabled: bool,
    /// Pressing does nothing, though it can be focused and shows it gives (a busy button's own call).
    pub ignores_presses: bool,
    pub on_click: Option<ClickHandler>,
    pub focus: Option<FocusHandle>,
    pub tab_index: Option<isize>,
    /// `aria-pressed`.
    pub pressed: Option<bool>,
    /// `aria-expanded`.
    pub expanded: Option<bool>,
    pub description: Option<SharedString>,
    pub forced: Forced,
    /// What a part wrapping it puts on it: its focus handle, `aria-expanded` and description in place of the button's
    /// own, and its handlers heard after the button's. Its `aria-haspopup` is the button's to say, with its own.
    pub slot: Slotted,
}

impl Pressable {
    pub fn new(id: ElementId, name: SharedString, forced: Forced) -> Pressable {
        Pressable {
            id,
            name,
            disabled: false,
            ignores_presses: false,
            on_click: None,
            focus: None,
            tab_index: None,
            pressed: None,
            expanded: None,
            description: None,
            forced,
            slot: Slotted::default(),
        }
    }

    /// The button's root, and where the pointer and the keyboard have it.
    pub fn build(self, window: &mut Window, cx: &mut App) -> (Stateful<Div>, Pointer) {
        let id = self.id;
        let forced = (self.forced)
            .or(crate::forced::on_control(&id))
            .or(crate::css::el::forced_on_drawn_as());
        let disabled = self.disabled || crate::control::fieldset_disabled(cx);
        let slot = self.slot;
        let focus = slot
            .focus
            .or(self.focus)
            .unwrap_or_else(|| focus_handle(&id, window, cx));
        let mut pointer = Pointer::read(&id, &focus, forced, window, cx);
        // Chromium takes focus from a button as it's disabled: it shows no ring, though Tab goes on from it.
        pointer.focus_visible &= !disabled || forced.focus_visible;
        let mut root = div()
            .id(id.clone())
            // A button with `aria-pressed` is a toggle button: AccessKit's button with its toggled state.
            .role(Role::Button)
            .aria_label(self.name)
            .when(!disabled, |root| root.cursor_pointer())
            .when_some(
                slot.description.or(self.description),
                |root, description| root.aria_description(description),
            )
            .when_some(self.pressed, |root, pressed| {
                root.aria_toggled(if pressed {
                    accesskit::Toggled::True
                } else {
                    accesskit::Toggled::False
                })
            })
            .when_some(slot.expanded.or(self.expanded), |root, expanded| {
                root.aria_expanded(expanded)
            });
        if !disabled || focus.is_focused(window) {
            let mut handle = focus.clone().tab_stop(!disabled);
            if let Some(index) = self.tab_index {
                handle = handle.tab_index(index);
            }
            root = root.track_focus(&handle);
        }
        if disabled {
            root = root.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        } else {
            root = Pointer::track_hearing(&id, root, slot.on_hover, window, cx);
            // The slot's click after the button's own, and neither while it ignores presses, as the web's `press`
            // guards the `onClick` Radix composed.
            let (own, slotted) = (self.on_click, slot.on_click);
            if !self.ignores_presses && (own.is_some() || slotted.is_some()) {
                root = root.on_click(move |event, window, cx| {
                    if let Some(own) = &own {
                        own(event, window, cx);
                    }
                    if let Some(slotted) = &slotted {
                        slotted(event, window, cx);
                    }
                });
            }
            if let Some(on) = slot.on_press {
                root = root.on_mouse_down(MouseButton::Left, move |event, window, cx| {
                    on(event, window, cx)
                });
            }
            if let Some(on) = slot.on_key_down {
                root = root.on_key_down(move |event, window, cx| on(event, window, cx));
            }
        }
        (root, pointer)
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use gpui_kit::{
        InteractiveElement as _, IntoElement as _, ParentElement as _,
        StatefulInteractiveElement as _, Styled as _, div,
    };

    use crate::primitives::{
        LinkButton,
        harness::{Count, app, click, inside, open},
    };

    /// A press on a control that is off is nobody's: what holds it, a card pressed anywhere else, isn't pressed by it,
    /// as a browser sends no click of a disabled button's to what is round it.
    #[test]
    fn a_press_on_a_control_that_is_off_does_not_reach_what_holds_it() {
        let presses = Count::default();
        let pressed = presses.clone();
        let mut app = app();
        let cx = open(&mut app, move |_, _| {
            let pressed = pressed.clone();
            div()
                .id("card")
                .size_full()
                .on_click(move |_, _, _| pressed.bump())
                .child(LinkButton::new("off", "Not now").disabled(true))
                .into_any_element()
        });
        click(inside(10., 6.), cx);
        assert_eq!(presses.get(), 0);
        click(inside(10., 60.), cx);
        assert_eq!(presses.get(), 1);
    }
}
