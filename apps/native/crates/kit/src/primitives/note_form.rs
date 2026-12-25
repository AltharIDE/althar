//! `primitives/NoteForm`: a one-line note sent with an action: sending a change back, saying why. It takes focus when
//! it appears. Enter or the button sends it; sent empty, it says what is missing rather than greying the button out.
//! Escape or Cancel, from anywhere in the form, puts it away.

use std::rc::Rc;

use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Refineable,
    RenderOnce, SharedString, StyleRefinement, Styled, Window, div, prelude::FluentBuilder as _,
    px,
};

use crate::half_written::{half_written, keep_half_written};
use crate::primitives::{
    Button, ButtonVariant, Field, FieldError, Form,
    handlers::{On, Then},
    overlay::{after_frame, focus_first},
    provide::Provide,
};

/// What a note form keeps: what is typed, and whether it was sent empty.
#[derive(Default)]
struct Draft {
    text: String,
    missing: bool,
    shown: bool,
    /// Sent, or put away.
    over: bool,
}

/// The words a note form says, where the consumer's differ from the kit's.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default)]
pub struct NoteFormText {
    /// What to write, as the field's placeholder and name.
    pub placeholder: Option<SharedString>,
    /// The button that sends it: Send to the lead.
    pub submit: Option<SharedString>,
    pub cancel: Option<SharedString>,
    /// Said when it is sent empty.
    pub empty: Option<SharedString>,
}

/// A one-line note, sent or put away.
#[derive(IntoElement)]
pub struct NoteForm {
    id: ElementId,
    on_submit: On<SharedString>,
    on_cancel: Then,
    default_value: Option<SharedString>,
    given_back: bool,
    memory: Option<SharedString>,
    pending: bool,
    text: NoteFormText,
    style: StyleRefinement,
}

impl NoteForm {
    pub fn new(
        id: impl Into<ElementId>,
        on_submit: impl Fn(SharedString, &mut Window, &mut App) + 'static,
        on_cancel: impl Fn(&mut Window, &mut App) + 'static,
    ) -> NoteForm {
        NoteForm {
            id: id.into(),
            on_submit: Rc::new(on_submit),
            on_cancel: Rc::new(on_cancel),
            default_value: None,
            given_back: false,
            memory: None,
            pending: false,
            text: NoteFormText::default(),
            style: StyleRefinement::default(),
        }
    }

    /// What the field starts with.
    pub fn default_value(mut self, value: impl Into<SharedString>) -> NoteForm {
        self.default_value = Some(value.into());
        self
    }

    /// The note sent before, which didn't go through: there again, to be sent or changed. It came by itself, so it takes
    /// focus only where nothing else has it.
    pub fn unsent(self, note: impl Into<SharedString>) -> NoteForm {
        NoteForm {
            given_back: true,
            ..self.default_value(note)
        }
    }

    /// What is half written in it is kept under this name while it isn't drawn, its own among every form's.
    pub fn memory(mut self, memory: Option<SharedString>) -> NoteForm {
        self.memory = memory;
        self
    }

    /// Sending: the button says so and ignores presses.
    pub fn pending(mut self, pending: bool) -> NoteForm {
        self.pending = pending;
        self
    }

    pub fn text(mut self, text: NoteFormText) -> NoteForm {
        self.text = text;
        self
    }
}

impl Styled for NoteForm {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Sent, or put away: what was in it isn't kept.
fn over(draft: &gpui_kit::Entity<Draft>, memory: Option<&SharedString>, cx: &mut App) {
    draft.update(cx, |draft, _| draft.over = true);
    keep_half_written::<SharedString>(memory, None);
}

impl RenderOnce for NoteForm {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let kit = &words().kit.primitives.note_form;
        let placeholder = self
            .text
            .placeholder
            .clone()
            .unwrap_or(kit.placeholder.into());
        let empty = self.text.empty.clone().unwrap_or(kit.empty.into());
        // Come back to, it is as it was left, for as long as it is drawn.
        let memory = self.memory.clone();
        let left = window.use_keyed_state((id.clone(), "left"), cx, |_, _| {
            half_written::<SharedString>(memory.as_ref())
        });
        if let Some(left) = left.read(cx).clone().filter(|_| !self.given_back) {
            self = self.unsent(left);
        }
        let default = self.default_value.clone().unwrap_or_default();
        let draft = window.use_keyed_state((id.clone(), "draft"), cx, |_, _| Draft {
            text: default.to_string(),
            ..Draft::default()
        });
        let focus = crate::control::focus_handle(&(id.clone(), "form").into(), window, cx);
        let focus = focus.tab_stop(false);
        // It takes focus as it appears: its field's.
        if !draft.read(cx).shown {
            draft.update(cx, |draft, _| draft.shown = true);
            let (focus, given_back) = (focus.clone(), self.given_back);
            after_frame(window, cx, move |window, cx| {
                if !given_back || window.focused(cx).is_none() {
                    focus_first(&focus, window, cx);
                }
            });
        }
        let missing = draft.read(cx).missing;
        let written = SharedString::from(draft.read(cx).text.clone());
        let half = !draft.read(cx).over && !written.trim().is_empty();
        keep_half_written(memory.as_ref(), half.then_some(written));

        let submit: Then = {
            let (draft, on_submit, focus) = (draft.clone(), self.on_submit.clone(), focus.clone());
            let memory = memory.clone();
            Rc::new(move |window, cx| {
                let said = draft.read(cx).text.trim().to_owned();
                if said.is_empty() {
                    draft.update(cx, |draft, _| draft.missing = true);
                    // Back to the field, to write it.
                    let focus = focus.clone();
                    after_frame(window, cx, move |window, cx| {
                        focus_first(&focus, window, cx);
                    });
                    window.refresh();
                } else {
                    over(&draft, memory.as_ref(), cx);
                    on_submit(said.into(), window, cx);
                }
            })
        };
        let on_change = {
            let draft = draft.clone();
            move |value: &SharedString, window: &mut Window, cx: &mut App| {
                let filled = !value.trim().is_empty();
                draft.update(cx, |draft, _| {
                    draft.text = value.to_string();
                    if filled {
                        draft.missing = false;
                    }
                });
                window.refresh();
            }
        };
        let field = Field::new((id.clone(), "field"))
            .aria_label(placeholder.to_string())
            .placeholder(placeholder.to_string())
            .default_value(default.to_string())
            .invalid(missing)
            .when(missing, |field| field.description(empty.clone()))
            .on_change(on_change)
            .w_full();
        let cancel: Then = {
            let (draft, on_cancel) = (draft.clone(), self.on_cancel.clone());
            Rc::new(move |window, cx| {
                over(&draft, memory.as_ref(), cx);
                on_cancel(window, cx);
            })
        };
        let (escape, pressed) = (cancel.clone(), submit.clone());
        let mut form = div()
            .id(id.clone())
            .track_focus(&focus)
            .flex_1()
            .flex()
            .flex_wrap()
            .items_start()
            .gap(px(8.))
            // The form's Escape, not the panel's around it.
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key != "escape" || event.keystroke.modifiers.modified() {
                    return;
                }
                window.prevent_default();
                cx.stop_propagation();
                // Focus goes with the form, as with the web's removed field, so what stands in can give it back.
                window.blur(cx);
                escape(window, cx);
            })
            // What is missing says so under the field, so the buttons beside it stay put.
            .child(
                div()
                    .flex_grow(1.)
                    .flex_shrink(1.)
                    .flex_basis(px(240.))
                    .flex()
                    .flex_col()
                    .min_w(px(0.))
                    .child(field)
                    .when(missing, |entry| {
                        entry.child(FieldError::new((id.clone(), "error"), empty.clone()))
                    }),
            )
            // The two buttons go together: where the line is short they move under the field as a pair, at its end.
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .ml_auto()
                    .child(
                        Button::new(
                            (id.clone(), "cancel"),
                            self.text.cancel.clone().unwrap_or(kit.cancel.into()),
                        )
                        .variant(ButtonVariant::Quiet)
                        .on_click(move |_, window, cx| {
                            window.blur(cx);
                            cancel(window, cx)
                        }),
                    )
                    .child(
                        Button::new(
                            (id.clone(), "submit"),
                            self.text.submit.clone().unwrap_or(kit.submit.into()),
                        )
                        .busy(self.pending)
                        .on_click(move |_, window, cx| pressed(window, cx)),
                    ),
            );
        form.style().refine(&self.style);
        Provide::new(Rc::new(Form::new(submit)), form)
    }
}

/// Its stories' plays (`NoteForm.stories.tsx`), as the app's window draws it.
#[cfg(all(test, feature = "test-support"))]
mod plays {
    use std::{cell::RefCell, rc::Rc, time::Duration};

    use althar_words::words;
    use gpui_kit::{
        InteractiveElement as _, IntoElement as _, ParentElement as _, SharedString,
        VisualTestContext, accesskit, div,
    };

    use super::{NoteForm, NoteFormText};
    use crate::harness::{Count, after, app, click, keys, nodes, open};

    fn named(
        role: accesskit::Role,
        name: &str,
        cx: &mut VisualTestContext,
    ) -> crate::observe::Node {
        nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == role && node.node.label() == Some(name))
            .unwrap_or_else(|| panic!("a {role:?} named {name}"))
    }

    fn textbox(cx: &mut VisualTestContext) -> accesskit::Node {
        nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == accesskit::Role::TextInput)
            .expect("its field")
            .node
    }

    /// A note form, its sends and its cancels counted.
    fn form(
        sent: &Rc<RefCell<Vec<SharedString>>>,
        cancelled: &Count,
    ) -> &'static mut VisualTestContext {
        let app = Box::leak(Box::new(app()));
        let (sent, cancelled) = (sent.clone(), cancelled.clone());
        let cx = open(app, move |_, _| {
            let (sent, cancelled) = (sent.clone(), cancelled.clone());
            NoteForm::new(
                "note",
                move |note, _, _| sent.borrow_mut().push(note),
                move |_, _| cancelled.bump(),
            )
            .text(NoteFormText {
                placeholder: Some("What should change?".into()),
                submit: Some("Send to the lead".into()),
                ..NoteFormText::default()
            })
            .into_any_element()
        });
        after(Duration::from_millis(100), cx);
        cx
    }

    /// `Empty`: sent empty, it says to write a note first, and nothing is sent.
    #[test]
    fn sent_empty_it_asks_for_a_note() {
        let (sent, cancelled) = (Rc::default(), Count::default());
        let cx = form(&sent, &cancelled);
        click(
            named(accesskit::Role::Button, "Send to the lead", cx)
                .bounds
                .center(),
            cx,
        );
        assert!(sent.borrow().is_empty());
        let field = textbox(cx);
        assert_eq!(field.invalid(), Some(accesskit::Invalid::True));
        assert_eq!(field.description(), Some("Write a note first"));
    }

    /// One that didn't go through is there again to send, and takes nothing from the field the person writes in by then.
    #[test]
    fn one_given_back_is_sent_as_it_was_and_leaves_focus_where_it_is() {
        let sent: Rc<RefCell<Vec<SharedString>>> = Rc::default();
        let mut app = app();
        let back = Rc::new(std::cell::Cell::new(false));
        let (heard, shown) = (sent.clone(), back.clone());
        let elsewhere = Rc::new(RefCell::new(None));
        let kept = elsewhere.clone();
        let cx = open(&mut app, move |window, cx| {
            let focus = crate::control::focus_handle(&"elsewhere".into(), window, cx);
            *kept.borrow_mut() = Some(focus.clone());
            let heard = heard.clone();
            let form = shown.get().then(|| {
                NoteForm::new(
                    "note",
                    move |note, _, _| heard.borrow_mut().push(note),
                    |_, _| {},
                )
                .unsent("Keep the old cache")
            });
            div()
                .child(div().id("elsewhere").track_focus(&focus))
                .children(form)
                .into_any_element()
        });
        let elsewhere = elsewhere.borrow().clone().expect("drawn");
        cx.update(|window, cx| elsewhere.focus(window, cx));
        back.set(true);
        cx.update(|window, _| window.refresh());
        after(Duration::from_millis(100), cx);
        cx.update(|window, _| assert!(elsewhere.is_focused(window)));
        let send = words().kit.primitives.note_form.submit;
        click(named(accesskit::Role::Button, send, cx).bounds.center(), cx);
        assert_eq!(*sent.borrow(), [SharedString::from("Keep the old cache")]);
    }

    /// `Sends`: focus is in its field as it appears, and what is written there is sent.
    #[test]
    fn what_is_written_is_sent() {
        let (sent, cancelled) = (Rc::default(), Count::default());
        let cx = form(&sent, &cancelled);
        cx.simulate_input("Keep the old cache");
        click(
            named(accesskit::Role::Button, "Send to the lead", cx)
                .bounds
                .center(),
            cx,
        );
        assert_eq!(*sent.borrow(), [SharedString::from("Keep the old cache")]);
    }

    /// `Cancels`: Escape and Cancel each put it away, and nothing is sent.
    #[test]
    fn escape_and_cancel_put_it_away() {
        let (sent, cancelled) = (Rc::default(), Count::default());
        let cx = form(&sent, &cancelled);
        keys("escape", cx);
        click(
            named(accesskit::Role::Button, "Cancel", cx).bounds.center(),
            cx,
        );
        assert_eq!(cancelled.get(), 2);
        assert!(sent.borrow().is_empty());
    }
}
