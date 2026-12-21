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
