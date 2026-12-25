//! `screens/YourAccount/KeptField`: a field kept as it is left or Enter is pressed; Escape puts back what was kept. Its
//! problem is said under it.

use std::rc::Rc;

use althar_kit::{
    css::{El, el},
    primitives::{Field, FieldError},
};
use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, ElementId, Entity, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _,
    RenderOnce, SharedString, Styled as _, Subscription, Window, div, px,
};

use super::STYLES;
use crate::whats_new::sub;

type Says = fn(&str) -> Option<String>;
type OnKeep = Rc<dyn Fn(String, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub(super) struct KeptField {
    pub id: ElementId,
    pub label: SharedString,
    pub value: SharedString,
    /// What was kept that didn't go through: it stays in the field, to send again.
    pub unsent: Option<SharedString>,
    /// What was typed, kept as the field is left or Enter is pressed, where it changed and nothing is wrong with it.
    pub on_keep: OnKeep,
    /// What is wrong with what is typed, said under it as it is typed; none where nothing is.
    pub problem_of: Says,
    /// What was refused of the last one kept, said under it until it is typed again.
    pub refused: Option<SharedString>,
    /// Before what is typed, as part of it: @ for a handle.
    pub prefix: Option<&'static str>,
    /// What is typed, as it is taken: a handle in lowercase, say.
    pub shape_of: fn(&str) -> String,
}

/// What the field holds as it is typed.
#[derive(Default)]
struct Draft {
    /// What is kept, and what didn't go through, as last given: the field shows them anew, unless more is typed.
    was: Option<SharedString>,
    unsent: Option<SharedString>,
    /// Goes up as the field is given something anew.
    given: usize,
    text: SharedString,
    typed: bool,
    on_keep: Option<OnKeep>,
    line: Option<Entity<InputState>>,
    _heard: Option<Subscription>,
}

/// The field, with nothing between it and what hears its line, which is found by where the field is drawn
/// (`Field::state`).
#[derive(IntoElement)]
struct Line {
    id: ElementId,
    field: Field,
    draft: Entity<Draft>,
    problem_of: Says,
    shape_of: fn(&str) -> String,
}

impl RenderOnce for Line {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if self.draft.read(cx).line.is_some() {
            return self.field;
        }
        let line = Field::state(self.id, window, cx);
        let (weak, shape_of, problem_of) = (self.draft.downgrade(), self.shape_of, self.problem_of);
        let heard = window.subscribe(&line, cx, move |line, event, window, cx| {
            let Some(draft) = weak.upgrade() else { return };
            match event {
                InputEvent::Change => {
                    let typed = line.read(cx).value();
                    let shaped = SharedString::from(shape_of(&typed));
                    if shaped != typed {
                        line.update(cx, |line, cx| line.set_value(shaped.clone(), window, cx));
                    }
                    draft.update(cx, |draft, _| (draft.text, draft.typed) = (shaped, true));
                    window.refresh();
                }
                // Enter leaves the field, which keeps it: one way to keep, so it is kept once.
                InputEvent::PressEnter { .. } => window.blur(cx),
                InputEvent::Blur => {
                    let (typed, on_keep) = draft.update(cx, |draft, _| {
                        draft.typed = false;
                        let changed = draft.was.as_ref() != Some(&draft.text);
                        (
                            draft.text.to_string(),
                            draft.on_keep.clone().filter(|_| changed),
                        )
                    });
                    if let Some(on_keep) = on_keep.filter(|_| problem_of(&typed).is_none()) {
                        on_keep(typed, window, cx);
                    }
                    window.refresh();
                }
                InputEvent::Focus => {}
            }
        });
        self.draft.update(cx, |draft, _| {
            (draft.line, draft._heard) = (Some(line), Some(heard))
        });
        self.field
    }
}

impl RenderOnce for KeptField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let draft = window.use_keyed_state(sub(&self.id, "draft"), cx, |_, _| Draft::default());
        let (text, typed, given) = draft.update(cx, |draft, _| {
            if draft.was.as_ref() != Some(&self.value) || draft.unsent != self.unsent {
                draft.was = Some(self.value.clone());
                draft.unsent.clone_from(&self.unsent);
                if !draft.typed {
                    draft.text = self.unsent.clone().unwrap_or(self.value.clone());
                    draft.given += 1;
                }
            }
            draft.on_keep = Some(self.on_keep);
            (draft.text.clone(), draft.typed, draft.given)
        });
        let refused = self.refused.filter(|_| !typed).map(|said| said.to_string());
        let problem = (self.problem_of)(&text).or(refused);
        // Escape leaves the field as it was: put back first, there is nothing to keep as it goes.
        let (value, held) = (self.value.clone(), draft.clone());
        let escapes = move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
            if event.keystroke.key != "escape" || event.keystroke.modifiers.modified() {
                return;
            }
            held.update(cx, |draft, _| draft.text = value.clone());
            if let Some(line) = held.read(cx).line.clone() {
                line.update(cx, |line, cx| line.set_value(value.clone(), window, cx));
            }
            window.blur(cx);
            cx.stop_propagation();
        };
        let field = sub(&self.id, "field");
        let mut input = Field::new(field.clone())
            .spell_check(false)
            .aria_label(self.label.to_string())
            .default_value(text.to_string())
            .given_again_on(given.to_string())
            .invalid(problem.is_some())
            .w_full();
        if self.prefix.is_some() {
            input = input.pl(px(23.));
        }
        if let Some(problem) = &problem {
            input = input.description(problem.clone());
        }
        let line = Line {
            id: field,
            field: input,
            draft,
            problem_of: self.problem_of,
            shape_of: self.shape_of,
        };
        let prefix = self.prefix.map(|prefix| {
            el(&STYLES, "prefix")
                .tag("span")
                .attr("aria-hidden", "true")
                .text(prefix)
        });
        let kept = el(&STYLES, "kept")
            .tag("span")
            .child(
                el(&STYLES, "fieldBox")
                    .tag("span")
                    .element(line)
                    .when_some(prefix, El::child),
            )
            .when_some(problem, |kept, problem| {
                kept.element(FieldError::new(sub(&self.id, "error"), problem))
            });
        div().capture_key_down(escapes).child(kept)
    }
}
