//! What the kit's buttons share beneath their looks: a `<button>`'s behaviour. Its role, its focus (a stop for Tab
//! unless disabled, and kept while it's focused as it becomes disabled, so Tab goes on from it), the pointer and Space
//! followed for `:hover` and `:active` ([`Pointer`]), a press by the pointer, Enter or Space, and a disabled button
//! swallowing a press so nothing under it hears it, as a browser's disabled button does.

use std::rc::Rc;

use gpui_kit::{
    App, ClickEvent, Div, ElementId, FocusHandle, InteractiveElement, MouseButton, Role,
    SharedString, Stateful, StatefulInteractiveElement, Styled, Window, accesskit, div,
    prelude::FluentBuilder as _,
};

use crate::{
    control::{Pointer, focus_handle},
    forced::Forced,
};

pub type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A button's behaviour, before its look: for a part of an area that is a button with a look of its own.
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
        }
    }

    /// The button's root, and where the pointer and the keyboard have it.
    pub fn build(self, window: &mut Window, cx: &mut App) -> (Stateful<Div>, Pointer) {
        let id = self.id;
        let disabled = self.disabled;
        let focus = self.focus.unwrap_or_else(|| focus_handle(&id, window, cx));
        let pointer = Pointer::read(&id, &focus, self.forced, window, cx);
        let mut root = div()
            .id(id.clone())
            // A button with `aria-pressed` is a toggle button: AccessKit's button with its toggled state.
            .role(Role::Button)
            .aria_label(self.name)
            .when(!disabled, |root| root.cursor_pointer())
            .when_some(self.description, |root, description| {
                root.aria_description(description)
            })
            .when_some(self.pressed, |root, pressed| {
                root.aria_toggled(if pressed {
                    accesskit::Toggled::True
                } else {
                    accesskit::Toggled::False
                })
            })
            .when_some(self.expanded, |root, expanded| root.aria_expanded(expanded));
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
            root = Pointer::track(&id, root, window, cx);
            if let Some(on_click) = self.on_click.filter(|_| !self.ignores_presses) {
                root = root.on_click(move |event, window, cx| on_click(event, window, cx));
            }
        }
        (root, pointer)
    }
}
