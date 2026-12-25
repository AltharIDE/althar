//! The prompt: its words, or a field to change them in; one that says nothing where it must is said under its field.

use std::{cell::Cell, rc::Rc};

use althar_kit::half_written::{half_written, keep_half_written};
use althar_kit::{
    css::{El, el},
    primitives::{Field, FieldError, LinkButton, after_frame},
};
use althar_words::types::AutomationCardText;
use gpui_kit::{
    App, ElementId, Entity, FocusHandle, InteractiveElement as _, KeyDownEvent, SharedString,
    Styled as _, Window, div, prelude::FluentBuilder as _, px, relative,
};

use super::{ActWith, STYLES, named};

/// An area's text: `font-size: 12.5px; line-height: 1.55`, three rows of it in `padding: 7px 10px`.
const SIZE: f32 = 12.5;
const LINE: f32 = 1.55;

#[derive(Default)]
struct Kept {
    editing: bool,
    draft: SharedString,
    /// What it was left at, before it wasn't drawn, or was given that didn't go through: what the field starts from.
    left: Option<SharedString>,
    /// Done on a blank prompt keeps it open, saying why.
    blank: bool,
    /// Which edit this is: the field starts at the prompt again with each.
    opening: usize,
    /// Set for the field to take focus as it is next drawn.
    focus: Rc<Cell<bool>>,
    /// The writing field has taken focus.
    writing: bool,
    /// Done, or Escape: focus goes back to Edit.
    back: bool,
    /// What the writing field last said, and how often the prompt has been set from outside since.
    said: Option<SharedString>,
    given: usize,
}

pub(super) struct Prompt {
    pub id: ElementId,
    pub prompt: SharedString,
    pub unsent: Option<SharedString>,
    pub kept: bool,
    pub writing: bool,
    pub missing: bool,
    pub memory: Option<SharedString>,
    pub on_change: Option<ActWith<SharedString>>,
    pub text: AutomationCardText,
}

fn area(id: ElementId, t: &AutomationCardText, value: &str, invalid: bool) -> Field {
    let mut field = Field::area(id)
        .rows(3)
        .default_value(value.to_owned())
        .aria_label(t.prompt_label)
        .placeholder(t.prompt_placeholder)
        .invalid(invalid)
        .w_full()
        .text_size(px(SIZE))
        .line_height(relative(LINE))
        .h(px(3. * SIZE * LINE + 14.));
    if invalid {
        field = field.description(t.prompt_missing);
    }
    field
}

impl Prompt {
    /// An element of the head's grid, so it is made in the card's own tree.
    pub(super) fn el(self, window: &mut Window, cx: &mut App) -> El {
        let (id, t, prompt) = (self.id, self.text, self.prompt);
        let state: Entity<Kept> = window.use_keyed_state(named(&id, "prompt"), cx, |_, _| {
            // Come back to, it is as it was left, and takes no focus from where the person is.
            let left = half_written::<SharedString>(self.memory.as_ref());
            Kept {
                editing: left.is_some(),
                draft: left.clone().unwrap_or_default(),
                left,
                ..Kept::default()
            }
        });
        let edit = window.use_keyed_state(named(&id, "edit-focus"), cx, |_, cx| cx.focus_handle());
        let edit: FocusHandle = edit.read(cx).clone().tab_stop(true);
        let focus = state.read(cx).focus.clone();

        if self.writing
            && let Some(on) = self.on_change.clone()
        {
            if !state.read(cx).writing {
                focus.set(true);
                state.update(cx, |kept, _| {
                    kept.writing = true;
                    kept.said = Some(prompt.clone());
                });
            }
            // A prompt set from outside, not typed here, starts the field again.
            if state.read(cx).said.as_ref() != Some(&prompt) {
                state.update(cx, |kept, _| {
                    kept.given += 1;
                    kept.said = Some(prompt.clone());
                });
            }
            let given = state.read(cx).given;
            let typing = state.clone();
            let field = area(
                named(&id, format!("writing-{given}")),
                &t,
                &prompt,
                self.missing,
            )
            .focus_when(focus)
            .on_change(move |value, window, cx| {
                typing.update(cx, |kept, _| kept.said = Some(value.clone()));
                on(value.clone(), window, cx);
                window.refresh();
            });
            return el(&STYLES, "promptWriting")
                .element(field)
                .when(self.missing, |writing| {
                    writing.element(FieldError::new(named(&id, "missing"), t.prompt_missing))
                });
        }
        state.update(cx, |kept, _| kept.writing = false);

        let (editing, blank, opening, back) = {
            let kept = state.read(cx);
            (kept.editing, kept.blank, kept.opening, kept.back)
        };
        let half = Some(&state.read(cx).draft).filter(|draft| editing && **draft != prompt);
        keep_half_written(self.memory.as_ref(), half.cloned());
        let starts = state.read(cx).left.clone().unwrap_or(prompt.clone());
        if editing && let Some(on) = self.on_change.clone() {
            let typing = state.clone();
            let field = area(named(&id, format!("edit-{opening}")), &t, &starts, blank)
                .attr("data-own-escape", "")
                .focus_when(focus.clone())
                .on_change(move |value, window, cx| {
                    typing.update(cx, |kept, _| {
                        kept.draft = value.clone();
                        if !value.trim().is_empty() {
                            kept.blank = false;
                        }
                    });
                    window.refresh();
                });
            let shut = {
                let state = state.clone();
                move |window: &mut Window, cx: &mut App| {
                    state.update(cx, |kept, cx| {
                        kept.editing = false;
                        kept.blank = false;
                        kept.back = true;
                        cx.notify();
                    });
                    window.refresh();
                }
            };
            let escape = shut.clone();
            let done = {
                let state = state.clone();
                let prompt = prompt.clone();
                let focus = focus.clone();
                move |window: &mut Window, cx: &mut App| {
                    let draft = state.read(cx).draft.trim().to_owned();
                    if draft.is_empty() {
                        state.update(cx, |kept, _| kept.blank = true);
                        focus.set(true);
                        window.refresh();
                        return;
                    }
                    if draft != prompt.trim() {
                        on(draft.into(), window, cx);
                    }
                    shut(window, cx);
                }
            };
            return el(&STYLES, "promptEdit")
                .on(div()
                    .id(named(&id, "editing"))
                    // its Escape, not a panel's round it
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "escape" {
                            cx.stop_propagation();
                            escape(window, cx);
                        }
                    }))
                .element(field)
                .when(blank, |edit| {
                    edit.element(FieldError::new(named(&id, "blank"), t.prompt_missing))
                })
                .child(
                    el(&STYLES, "promptButtons").element(
                        LinkButton::new(named(&id, "done"), t.done)
                            .on_click(move |_, window, cx| done(window, cx)),
                    ),
                );
        }

        if back {
            state.update(cx, |kept, _| kept.back = false);
            let edit = edit.clone();
            after_frame(window, cx, move |window, cx| edit.focus(window, cx));
        }
        let mut line = el(&STYLES, "prompt")
            .tag("p")
            .when(self.kept, |line| line.class(&STYLES, "promptHead"));
        line = if prompt.is_empty() {
            line.child(
                el(&STYLES, "placeholder")
                    .tag("span")
                    .text(t.prompt_placeholder),
            )
        } else {
            line.text(prompt.clone())
        };
        if self.on_change.is_some() {
            let state = state.clone();
            // One that didn't go through is there again to edit.
            let unsent = self.unsent;
            line = line.text(" ").inline(
                LinkButton::new(named(&id, "edit"), t.edit)
                    .track_focus(&edit)
                    .on_click(move |_, window, cx| {
                        state.update(cx, |kept, cx| {
                            kept.draft = unsent.clone().unwrap_or(prompt.clone());
                            kept.editing = true;
                            kept.left = unsent.clone();
                            kept.opening += 1;
                            kept.focus.set(true);
                            cx.notify();
                        });
                        window.refresh();
                    }),
            );
        }
        line
    }
}
