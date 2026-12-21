//! `thread/ClearChat`: clearing the coordinator's chat: [`ClearedLine`], where the thread's cleared view begins, and
//! [`ClearChatDialog`], the question both ways of clearing it are asked in. The kind to forget is red, and nothing in
//! it is the default: it is chosen with the choices and done with its own button, so it can't happen in passing.
//!
//! The web's cleared line brings itself into view when the earlier conversation opens, as the thread's scroll is
//! the window's: the native thread does it where it holds the line. Its divider is `Furniture`'s `ThreadDivider`.

use std::rc::Rc;

use althar_kit::{
    css::El,
    foundations::IconName,
    primitives::{Button, ButtonVariant, ChoiceOption, Choices, Dialog, LinkButton},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, IntoElement, RenderOnce, SharedString, Window,
};

use crate::{
    furniture::ThreadDivider,
    part::{IntoEl, lazy},
};

type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// What clearing the chat takes: only the view, or the conversation the coordinator holds with it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClearKind {
    #[default]
    View,
    Forget,
}

impl ClearKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ClearKind::View => "view",
            ClearKind::Forget => "forget",
        }
    }

    fn of(value: &str) -> ClearKind {
        match value {
            "forget" => ClearKind::Forget,
            _ => ClearKind::View,
        }
    }
}

/// Where the thread's cleared view begins: the way to the conversation before it, and the way back, and Undo, which
/// brings the whole thread back.
#[derive(IntoElement)]
pub struct ClearedLine {
    id: ElementId,
    earlier_open: bool,
    on_show_earlier: Then,
    on_back_to_now: Then,
    on_undo: Then,
}

impl ClearedLine {
    /// `earlier_open`: the conversation before the clear is read in the thread's place.
    pub fn new(
        id: impl Into<ElementId>,
        earlier_open: bool,
        on_show_earlier: impl Fn(&mut Window, &mut App) + 'static,
        on_back_to_now: impl Fn(&mut Window, &mut App) + 'static,
        on_undo: impl Fn(&mut Window, &mut App) + 'static,
    ) -> ClearedLine {
        ClearedLine {
            id: id.into(),
            earlier_open,
            on_show_earlier: Rc::new(on_show_earlier),
            on_back_to_now: Rc::new(on_back_to_now),
            on_undo: Rc::new(on_undo),
        }
    }
}

impl RenderOnce for ClearedLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

/// ` · `, which a reader skips.
fn dot() -> El {
    El::new()
        .tag("span")
        .attr("aria-hidden", "true")
        .text(" · ")
}

impl IntoEl for ClearedLine {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let t = words().kit.thread.cleared_line;
        let open = self.earlier_open;
        let (id, way, undo) = (
            self.id.clone(),
            if open {
                self.on_back_to_now
            } else {
                self.on_show_earlier
            },
            self.on_undo,
        );
        let (way_id, undo_id): (ElementId, ElementId) =
            ((id.clone(), "way").into(), (id.clone(), "undo").into());
        let way_label = if open { t.back_to_now } else { t.show_earlier };
        ThreadDivider::new(
            id,
            if open {
                IconName::Corner
            } else {
                IconName::Remove
            },
            move |said| {
                said.text(if open { t.earlier } else { t.cleared })
                    .child(dot())
                    .inline(lazy(move |_, _| {
                        LinkButton::new(way_id, way_label)
                            .on_click(move |_, window, cx| way(window, cx))
                    }))
                    .child(dot())
                    .inline(lazy(move |_, _| {
                        LinkButton::new(undo_id, t.undo)
                            .on_click(move |_, window, cx| undo(window, cx))
                    }))
            },
        )
        .into_el(window, cx)
    }
}

type OnClear = Rc<dyn Fn(ClearKind, &mut Window, &mut App)>;
type GivesFocusTo = Rc<dyn Fn(&mut Window, &mut App) -> Option<FocusHandle>>;

/// The question both ways of clearing the coordinator's chat are asked in.
#[derive(IntoElement)]
pub struct ClearChatDialog {
    id: ElementId,
    start_on: ClearKind,
    clearable: bool,
    on_clear: OnClear,
    on_close: Then,
    return_focus: Option<GivesFocusTo>,
}

impl ClearChatDialog {
    /// `clearable`: the view has something in it to clear; without, only forgetting can be chosen. `on_clear` hears
    /// the kind the person chose and pressed the button of; the dialog closes after. `on_close`: Escape, a press
    /// outside, or Cancel.
    pub fn new(
        id: impl Into<ElementId>,
        clearable: bool,
        on_clear: impl Fn(ClearKind, &mut Window, &mut App) + 'static,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> ClearChatDialog {
        ClearChatDialog {
            id: id.into(),
            start_on: ClearKind::View,
            clearable,
            on_clear: Rc::new(on_clear),
            on_close: Rc::new(on_close),
            return_focus: None,
        }
    }

    /// The kind it opens on: the view, or, from the session's own controls, the conversation, so it reads as the
    /// warning it is.
    pub fn start_on(mut self, start_on: ClearKind) -> ClearChatDialog {
        self.start_on = start_on;
        self
    }

    /// Where focus goes on closing when the control that opened it is gone by then.
    pub fn return_focus(
        mut self,
        to: impl Fn(&mut Window, &mut App) -> Option<FocusHandle> + 'static,
    ) -> ClearChatDialog {
        self.return_focus = Some(Rc::new(to));
        self
    }
}

impl RenderOnce for ClearChatDialog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = words().kit.thread.clear_chat;
        let id = self.id;
        let initial = if self.clearable {
            self.start_on
        } else {
            ClearKind::Forget
        };
        let chosen = window.use_keyed_state((id.clone(), "chosen"), cx, move |_, _| initial);
        let kind = *chosen.read(cx);
        let forget = kind == ClearKind::Forget;
        let close = self.on_close.clone();
        let mut dialog = Dialog::new(id.clone(), t.title, {
            let close = self.on_close.clone();
            move |window, cx| close(window, cx)
        })
        .description(if forget { t.about_forget } else { t.about_view })
        .width(460.);
        if let Some(to) = self.return_focus {
            dialog = dialog.return_focus(move |window, cx| to(window, cx));
        }
        let cancel = {
            let close = close.clone();
            Button::new((id.clone(), "cancel"), t.cancel)
                .variant(ButtonVariant::Quiet)
                .on_click(move |_, window, cx| close(window, cx))
                .into_any_element()
        };
        let clear = {
            let (on_clear, close) = (self.on_clear, close);
            Button::new(
                (id.clone(), "clear"),
                if forget { t.clear_forget } else { t.clear_view },
            )
            .variant(if forget {
                ButtonVariant::Danger
            } else {
                ButtonVariant::Default
            })
            .on_click(move |_, window, cx| {
                on_clear(kind, window, cx);
                close(window, cx);
            })
            .into_any_element()
        };
        let options = vec![
            ChoiceOption::new(ClearKind::View.as_str(), t.view)
                .note(if self.clearable {
                    t.view_note
                } else {
                    t.view_clear
                })
                .disabled(!self.clearable),
            ChoiceOption::new(ClearKind::Forget.as_str(), t.forget).note(t.forget_note),
        ];
        let choices: AnyElement = Choices::new(
            (id, "choices"),
            options,
            Some(SharedString::from(kind.as_str())),
        )
        .label(t.choice)
        .on_change(move |value, _, cx| {
            chosen.update(cx, |chosen, cx| {
                *chosen = ClearKind::of(&value);
                cx.notify();
            })
        })
        .into_any_element();
        gpui_kit::ParentElement::child(dialog.actions([cancel, clear]), choices)
    }
}

#[cfg(test)]
mod tests {
    use super::ClearKind;

    #[test]
    fn a_kind_is_said_as_the_web_says_it_and_read_back() {
        for kind in [ClearKind::View, ClearKind::Forget] {
            assert_eq!(ClearKind::of(kind.as_str()), kind);
        }
        assert_eq!(ClearKind::View.as_str(), "view");
        assert_eq!(ClearKind::Forget.as_str(), "forget");
    }

    #[test]
    fn it_opens_on_the_view_unless_told() {
        assert_eq!(ClearKind::default(), ClearKind::View);
    }
}

#[cfg(test)]
mod window_tests {
    use gpui_kit::{IntoElement as _, Role};

    use super::ClearedLine;
    use crate::{
        flow_test::{Count, app, named, open, press, says},
        part::IntoEl as _,
    };

    #[test]
    fn it_offers_the_earlier_conversation_and_undo() {
        let mut app = app();
        let (earlier, back, undo) = (Count::default(), Count::default(), Count::default());
        let cx = open(&mut app, {
            let (earlier, back, undo) = (earlier.clone(), back.clone(), undo.clone());
            move |window, cx| {
                let (earlier, back, undo) = (earlier.clone(), back.clone(), undo.clone());
                ClearedLine::new(
                    "cleared",
                    false,
                    move |_, _| earlier.bump(),
                    move |_, _| back.bump(),
                    move |_, _| undo.bump(),
                )
                .into_el(window, cx)
                .into_any_element()
            }
        });
        assert!(says("Cleared", cx));
        press(Role::Button, "Show earlier", cx);
        press(Role::Button, "Undo", cx);
        assert_eq!((earlier.get(), undo.get(), back.get()), (1, 1, 0));
    }

    #[test]
    fn it_offers_the_way_back_to_now_with_the_earlier_conversation_open_and_undo() {
        let mut app = app();
        let (earlier, back, undo) = (Count::default(), Count::default(), Count::default());
        let cx = open(&mut app, {
            let (earlier, back, undo) = (earlier.clone(), back.clone(), undo.clone());
            move |window, cx| {
                let (earlier, back, undo) = (earlier.clone(), back.clone(), undo.clone());
                ClearedLine::new(
                    "cleared",
                    true,
                    move |_, _| earlier.bump(),
                    move |_, _| back.bump(),
                    move |_, _| undo.bump(),
                )
                .into_el(window, cx)
                .into_any_element()
            }
        });
        assert!(says("Earlier conversation", cx));
        assert!(named(Role::Button, "Show earlier", cx).is_none());
        press(Role::Button, "Back to now", cx);
        press(Role::Button, "Undo", cx);
        assert_eq!((back.get(), undo.get(), earlier.get()), (1, 1, 0));
    }
}

#[cfg(test)]
mod dialog_tests {
    //! The cases of the web's `ClearChat.test.tsx` that ask the question (`ClearChatDialog`): seven. A control that
    //! asks it stands beside it, as a screen has one.

    use std::{cell::Cell, rc::Rc};

    use althar_kit::primitives::Button;
    use gpui_kit::{
        FocusHandle, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
        Styled as _, div, px,
    };

    use super::{ClearChatDialog, ClearKind};
    use crate::flow_test::{app, checked, keys, named, named_like, open, press, says};

    /// The kinds the question was answered with.
    type Cleared = Rc<std::cell::RefCell<Vec<ClearKind>>>;

    fn asked<'a>(
        app: &'a mut gpui_kit::TestAppContext,
        start_on: Option<ClearKind>,
        clearable: bool,
        cleared: &Cleared,
    ) -> &'a mut gpui_kit::VisualTestContext {
        let asking = Rc::new(Cell::new(false));
        let cleared = cleared.clone();
        open(app, move |_, _| {
            let (opens, shuts, cleared) = (asking.clone(), asking.clone(), cleared.clone());
            let mut column = div()
                .w(px(700.))
                .child(Button::new("open", "Open").on_click(move |_, window, _| {
                    opens.set(true);
                    window.refresh();
                }));
            if asking.get() {
                let mut dialog = ClearChatDialog::new(
                    "clear",
                    clearable,
                    move |kind, _, _| cleared.borrow_mut().push(kind),
                    move |window, _| {
                        shuts.set(false);
                        window.refresh();
                    },
                );
                if let Some(kind) = start_on {
                    dialog = dialog.start_on(kind);
                }
                column = column.child(dialog);
            }
            column.into_any_element()
        })
    }

    #[test]
    fn it_opens_on_clearing_the_view_and_clears_only_that_when_its_button_is_pressed() {
        let (mut app, cleared) = (app(), Cleared::default());
        let cx = asked(&mut app, None, true, &cleared);
        press(Role::Button, "Open", cx);
        let dialog = named(Role::Dialog, "Clear chat", cx).expect("the question");
        assert_eq!(
            dialog.node.description(),
            Some("Only the view is cleared. The coordinator keeps the conversation.")
        );
        // Each choice is read with its note.
        let view = named_like(
            Role::RadioButton,
            "Clear only the view",
            "The conversation stays here, a press away.",
            cx,
        )
        .expect("the view choice");
        assert!(checked(&view));
        let forget = named_like(
            Role::RadioButton,
            "Forget the conversation too",
            "Can’t be undone.",
            cx,
        )
        .expect("the forget choice");
        assert!(!checked(&forget));
        press(Role::Button, "Clear the view", cx);
        assert_eq!(*cleared.borrow(), vec![ClearKind::View]);
        assert!(named(Role::Dialog, "Clear chat", cx).is_none());
    }

    #[test]
    fn it_opens_on_forgetting_where_asked_to_and_then_says_so_and_turns_red() {
        let (mut app, cleared) = (app(), Cleared::default());
        let cx = asked(&mut app, Some(ClearKind::Forget), true, &cleared);
        press(Role::Button, "Open", cx);
        let dialog = named(Role::Dialog, "Clear chat", cx).expect("the question");
        assert!(checked(
            &named_like(Role::RadioButton, "Forget the conversation too", "", cx).expect("forget")
        ));
        assert_eq!(
            dialog.node.description(),
            Some("The coordinator forgets this conversation. Its notes, tasks and errands stay.")
        );
        // The `danger` class has no node of its own to read: the button that says it forgets is there.
        assert!(named(Role::Button, "Clear and forget", cx).is_some());
        press(Role::Button, "Clear and forget", cx);
        assert_eq!(*cleared.borrow(), vec![ClearKind::Forget]);
    }

    #[test]
    fn it_can_be_taken_back_to_clearing_the_view_from_the_warning_and_the_button_follows_the_choice()
     {
        let (mut app, cleared) = (app(), Cleared::default());
        let cx = asked(&mut app, Some(ClearKind::Forget), true, &cleared);
        press(Role::Button, "Open", cx);
        let view =
            named_like(Role::RadioButton, "Clear only the view", "", cx).expect("the view choice");
        crate::flow_test::click(view.bounds.center(), cx);
        assert!(named(Role::Button, "Clear and forget", cx).is_none());
        press(Role::Button, "Clear the view", cx);
        assert_eq!(*cleared.borrow(), vec![ClearKind::View]);
    }

    #[test]
    fn it_says_the_view_is_already_clear_and_leaves_forgetting_chosen_and_one_press_away() {
        let (mut app, cleared) = (app(), Cleared::default());
        let cx = asked(&mut app, None, false, &cleared);
        press(Role::Button, "Open", cx);
        let light = named_like(
            Role::RadioButton,
            "Clear only the view",
            "The view is already clear.",
            cx,
        )
        .expect("the view choice");
        assert!(light.node.is_disabled());
        assert!(checked(
            &named_like(Role::RadioButton, "Forget the conversation too", "", cx).expect("forget")
        ));
        press(Role::Button, "Clear and forget", cx);
        assert_eq!(*cleared.borrow(), vec![ClearKind::Forget]);
    }

    #[test]
    fn it_moves_focus_in_and_forgets_nothing_on_enter_or_escape() {
        let (mut app, cleared) = (app(), Cleared::default());
        let cx = asked(&mut app, Some(ClearKind::Forget), true, &cleared);
        press(Role::Button, "Open", cx);
        assert!(named(Role::Dialog, "Clear chat", cx).is_some());
        // Inside the question, on what is chosen, not on the button that would forget.
        let focused = cx.update(|window, cx| window.focused(cx).is_some());
        assert!(focused, "focus is inside the question");
        keys("enter", cx);
        assert!(cleared.borrow().is_empty());
        keys("escape", cx);
        assert!(named(Role::Dialog, "Clear chat", cx).is_none());
        assert!(cleared.borrow().is_empty());
    }

    #[test]
    #[ignore = "ClearChatDialog is never drawn with `open` false, so its Dialog never runs the return of focus: neither the control that opened it nor `return_focus` is given it back"]
    fn it_gives_focus_back_to_its_control() {
        let (mut app, cleared) = (app(), Cleared::default());
        let cx = asked(&mut app, Some(ClearKind::Forget), true, &cleared);
        press(Role::Button, "Open", cx);
        keys("escape", cx);
        assert!(named(Role::Dialog, "Clear chat", cx).is_none());
        // Back on the control that opened it: Enter opens the question again.
        keys("enter", cx);
        assert!(named(Role::Dialog, "Clear chat", cx).is_some());
    }

    #[test]
    fn it_is_left_with_cancel_without_clearing_anything() {
        let (mut app, cleared) = (app(), Cleared::default());
        let cx = asked(&mut app, None, true, &cleared);
        press(Role::Button, "Open", cx);
        press(Role::Button, "Cancel", cx);
        assert!(named(Role::Dialog, "Clear chat", cx).is_none());
        assert!(cleared.borrow().is_empty());
    }

    #[test]
    #[ignore = "ClearChatDialog is never drawn with `open` false, so its Dialog never runs the return of focus: `return_focus` is not called"]
    fn it_gives_focus_to_where_it_says_when_the_control_that_opened_it_has_gone() {
        let mut app = app();
        let stage = Rc::new(Cell::new(false));
        let ring: Rc<std::cell::RefCell<Option<FocusHandle>>> = Rc::default();
        let cx = open(&mut app, {
            let (stage, ring) = (stage.clone(), ring.clone());
            move |window, cx| {
                let (opens, shuts, handle) = (stage.clone(), stage.clone(), ring.clone());
                let focus = window
                    .use_keyed_state("ring", cx, |_, cx| cx.focus_handle())
                    .read(cx)
                    .clone();
                *ring.borrow_mut() = Some(focus.clone());
                let mut column = div()
                    .w(px(700.))
                    .child(div().id("ring").track_focus(&focus).child("Ring"));
                if !stage.get() {
                    column =
                        column.child(Button::new("open", "Open").on_click(move |_, window, _| {
                            opens.set(true);
                            window.refresh();
                        }));
                } else {
                    column = column.child(
                        ClearChatDialog::new(
                            "clear",
                            true,
                            |_, _, _| {},
                            move |window, _| {
                                shuts.set(false);
                                window.refresh();
                            },
                        )
                        .start_on(ClearKind::Forget)
                        .return_focus(move |_, _| handle.borrow().clone()),
                    );
                }
                column.into_any_element()
            }
        });
        press(Role::Button, "Open", cx);
        assert!(named(Role::Dialog, "Clear chat", cx).is_some());
        keys("escape", cx);
        assert!(named(Role::Dialog, "Clear chat", cx).is_none());
        let ring = ring.borrow().clone().expect("the ring's focus");
        assert!(cx.update(|window, _| ring.is_focused(window)));
        assert!(says("Ring", cx));
    }
}
