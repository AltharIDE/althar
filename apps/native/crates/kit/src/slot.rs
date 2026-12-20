//! What a part puts on the element it is given, as Radix's `Slot` does for `asChild`: a trigger's ARIA (that it opens
//! a popup, whether that is open, what describes it), the focus handle it takes as its own, and its handlers, merged
//! onto the child itself rather than onto a box of the part's around it.
//!
//! A part that wraps what it is given takes it as a [`Slottable`] and makes it with what it puts on it:
//!
//! ```ignore
//! let (trigger, focusable) = trigger.slotted(Slotted::default().popup(HasPopup::Dialog).expanded(open).focus(&focus));
//! ```
//!
//! A part of the kit that can be put in a slot implements [`Slottable`] by putting what it is given on its own root;
//! the gallery does for the HTML elements a story writes (`<button>`, `<span>`), so a story's own trigger says what
//! the web's does. What can't take it ([`AnyElement`]) is made as it is, and says so: a part that must have its focus
//! handle on something then knows it isn't.
//!
//! An overlay's [`Opening`](crate::primitives::Opening) is a slot's ARIA and focus handle: a [`Slottable`] is
//! put in one with `Slotted::from(&opening)`.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, ClickEvent, Element, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    SharedString, StatefulInteractiveElement, Window,
};

use crate::{
    aria::{Aria, AriaExt as _, HasPopup, WithAria},
    primitives::Opening,
};

/// A handler a slot puts on its element.
pub type SlotHandler<Event> = Rc<dyn Fn(&Event, &mut Window, &mut App)>;

/// What a part puts on the element it is given: each `None` leaves the element's own.
#[derive(Clone, Default)]
pub struct Slotted {
    /// `aria-haspopup`.
    pub popup: Option<HasPopup>,
    /// `aria-expanded`.
    pub expanded: Option<bool>,
    /// `aria-describedby`'s words (a tooltip's).
    pub description: Option<SharedString>,
    /// The focus handle the element takes as its own, which the part moves focus to and back from.
    pub focus: Option<FocusHandle>,
    /// A click (`onClick`), after the element's own.
    pub on_click: Option<SlotHandler<ClickEvent>>,
    /// The main button pressed on it (`onPointerDown`), after the element's own.
    pub on_press: Option<SlotHandler<MouseDownEvent>>,
    /// A key pressed while it has focus (`onKeyDown`), after the element's own.
    pub on_key_down: Option<SlotHandler<KeyDownEvent>>,
    /// The pointer coming onto it (`true`) and leaving it (`false`).
    pub on_hover: Option<SlotHandler<bool>>,
}

impl Slotted {
    pub fn popup(mut self, popup: HasPopup) -> Slotted {
        self.popup = Some(popup);
        self
    }

    pub fn expanded(mut self, expanded: bool) -> Slotted {
        self.expanded = Some(expanded);
        self
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Slotted {
        self.description = Some(description.into());
        self
    }

    pub fn focus(mut self, focus: &FocusHandle) -> Slotted {
        self.focus = Some(focus.clone());
        self
    }

    pub fn on_click(
        mut self,
        on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Slotted {
        self.on_click = Some(Rc::new(on));
        self
    }

    pub fn on_press(
        mut self,
        on: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Slotted {
        self.on_press = Some(Rc::new(on));
        self
    }

    pub fn on_key_down(
        mut self,
        on: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
    ) -> Slotted {
        self.on_key_down = Some(Rc::new(on));
        self
    }

    pub fn on_hover(mut self, on: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Slotted {
        self.on_hover = Some(Rc::new(on));
        self
    }

    /// Puts it on `element`, which must have an id: its ARIA on the element's node, the focus handle tracked, its
    /// handlers heard after the element's own (Radix composes a slot's handlers after its child's). A hover handler
    /// takes the element's place, as GPUI hears one per element.
    pub fn apply<E>(self, element: E) -> WithAria<E>
    where
        E: StatefulInteractiveElement + Element,
    {
        let mut element = element;
        if let Some(focus) = &self.focus {
            element = element.track_focus(focus);
        }
        if let Some(expanded) = self.expanded {
            element = element.aria_expanded(expanded);
        }
        if let Some(description) = self.description {
            element = element.aria_description(description);
        }
        if let Some(on) = self.on_click {
            element = element.on_click(move |event, window, cx| on(event, window, cx));
        }
        if let Some(on) = self.on_press {
            element = element.on_mouse_down(MouseButton::Left, move |event, window, cx| {
                on(event, window, cx)
            });
        }
        if let Some(on) = self.on_key_down {
            element = element.on_key_down(move |event, window, cx| on(event, window, cx));
        }
        if let Some(on) = self.on_hover {
            element = element.on_hover(move |hovered, window, cx| on(hovered, window, cx));
        }
        element.aria(Aria {
            has_popup: self.popup,
            ..Aria::default()
        })
    }
}

impl From<&Opening> for Slotted {
    fn from(opening: &Opening) -> Slotted {
        Slotted {
            popup: opening.popup,
            expanded: opening.expanded,
            description: opening.description.clone(),
            focus: Some(opening.focus.clone()),
            ..Slotted::default()
        }
    }
}

/// What can be given to a part that puts things on it (Radix's `asChild` child).
pub trait Slottable: 'static {
    /// It, made with `slotted` put on it, and whether it took the focus handle: whether focus can go to it.
    fn slotted(self, slotted: Slotted) -> (AnyElement, bool);
}

/// What can't take a slot is made as it is: no box is put around it, and its focus handle isn't taken.
impl Slottable for AnyElement {
    fn slotted(self, _: Slotted) -> (AnyElement, bool) {
        (self, false)
    }
}

/// A [`Slottable`] kept until the part makes it.
pub type MakeSlotted = Box<dyn FnOnce(Slotted) -> (AnyElement, bool)>;

/// `slottable`, to be made later.
pub fn slottable(slottable: impl Slottable) -> MakeSlotted {
    Box::new(move |slotted| slottable.slotted(slotted))
}
