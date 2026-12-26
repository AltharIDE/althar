//! `chrome/MoveTask`: moving a task where its lead's model isn't offered (ADR-103), from its menu's Runs on. It says
//! so, and the person picks one of the lead's agent's models that is, in the picker the consumer gives. The task moves
//! once they say Move; Cancel leaves it where it runs.

use std::rc::Rc;

use althar_kit::{
    css::{Module, el},
    primitives::{Button, ButtonVariant, Dialog},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement as _, RenderOnce, SharedString, Window,
};

static STYLES: Module = Module::new("chrome/TaskMenu/MoveTask.module.css");

type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// `<MoveTaskDialog place model picker canMove onMove onClose />`.
#[derive(IntoElement)]
pub struct MoveTaskDialog {
    id: ElementId,
    place: SharedString,
    model: SharedString,
    picker: AnyElement,
    can_move: bool,
    on_move: Option<Act>,
    on_close: Act,
}

impl MoveTaskDialog {
    /// `place`, where it moves, and `model`, the lead's it can't run there, each by name; `picker` is the model
    /// picker, kept to what the place offers.
    pub fn new(
        id: impl Into<ElementId>,
        place: impl Into<SharedString>,
        model: impl Into<SharedString>,
        picker: impl IntoElement,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> MoveTaskDialog {
        MoveTaskDialog {
            id: id.into(),
            place: place.into(),
            model: model.into(),
            picker: picker.into_any_element(),
            can_move: false,
            on_move: None,
            on_close: Rc::new(on_close),
        }
    }

    /// A model it offers is picked.
    pub fn can_move(mut self, can_move: bool) -> MoveTaskDialog {
        self.can_move = can_move;
        self
    }

    pub fn on_move(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> MoveTaskDialog {
        self.on_move = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for MoveTaskDialog {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = &words().kit.chrome.move_task;
        let close = self.on_close.clone();
        let close_dialog = self.on_close.clone();
        let on_move = self.on_move.clone();
        let cancel = Button::new((self.id.clone(), "cancel"), t.cancel)
            .on_click(move |_, window, cx| close(window, cx))
            .into_any_element();
        let mut go = Button::new((self.id.clone(), "move"), t.r#move)
            .variant(ButtonVariant::Signal)
            .disabled(!self.can_move);
        if let Some(on_move) = on_move {
            go = go.on_click(move |_, window, cx| on_move(window, cx));
        }
        Dialog::new(self.id.clone(), t.title(&self.place), move |window, cx| {
            close_dialog(window, cx)
        })
        .width(420.)
        .actions([cancel, go.into_any_element()])
        .child(
            el(&STYLES, "pick")
                .child(
                    el(&STYLES, "says")
                        .tag("p")
                        .text(t.says(&self.place, &self.model)),
                )
                .element(self.picker),
        )
    }
}
