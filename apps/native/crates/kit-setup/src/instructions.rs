//! `setup/Instructions`: the person's own instructions, in Settings for every project and in a project's settings for
//! that one: what the coordinator and every task's lead follow, in their words. One field, as tall as what is in it,
//! with how long they may be under it, and, once they differ from what is kept, Save and Cancel beside that; Escape
//! puts them back, and Ctrl or ⌘ with Enter saves. What isn't saved yet is the consumer's to hold. Close to how long
//! they may be, it says how many characters are left, in the same place. Where they are only to be read
//! (`InstructionsShown`), the words stand as they were written, in a quiet panel. On a settings page the field is
//! the section's white panel, with how long they may be, quiet, and Save and Cancel at its foot.
//!
//! The field is the kit's `Field::area`, which keeps what is typed itself: given a new `value` that is not what it
//! last said, it is given it, and whoever is in it stays in it. It grows with its lines as the web's
//! layout effect grows the textarea (`scrollHeight + 2`), counting the lines the words break at; a long line that
//! wraps isn't counted yet.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    primitives::{Button, ButtonSize, ButtonVariant, Field, FieldError},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _,
    RenderOnce, SharedString, StyleRefinement, Styled, Window, div, prelude::FluentBuilder as _,
};

use crate::setting_parts::in_settings_page;

static STYLES: Module = Module::new("setup/Instructions/Instructions.module.css");

/// How close to the limit the characters left are said.
const NEAR: i64 = 200;

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type Changed = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;

/// What the field last said, and how many times it was given another value.
#[derive(Default)]
struct Typed {
    said: SharedString,
    generation: usize,
}

/// The person's instructions, in a field to write them in.
#[derive(IntoElement)]
pub struct Instructions {
    id: ElementId,
    value: SharedString,
    changed: bool,
    limit: usize,
    error: Option<SharedString>,
    on_change: Option<Changed>,
    on_save: Option<Then>,
    on_cancel: Option<Then>,
    style: StyleRefinement,
}

impl Instructions {
    pub fn new(
        id: impl Into<ElementId>,
        value: impl Into<SharedString>,
        limit: usize,
    ) -> Instructions {
        Instructions {
            id: id.into(),
            value: value.into(),
            changed: false,
            limit,
            error: None,
            on_change: None,
            on_save: None,
            on_cancel: None,
            style: StyleRefinement::default(),
        }
    }

    /// It differs from what is kept: Save and Cancel show.
    pub fn changed(mut self, changed: bool) -> Instructions {
        self.changed = changed;
        self
    }

    /// Why the last save didn't hold.
    pub fn error(mut self, error: impl Into<SharedString>) -> Instructions {
        self.error = Some(error.into());
        self
    }

    pub fn on_change(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> Instructions {
        self.on_change = Some(Rc::new(on));
        self
    }

    /// Keeps what is in the field.
    pub fn on_save(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Instructions {
        self.on_save = Some(Rc::new(on));
        self
    }

    /// Puts back what is kept.
    pub fn on_cancel(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Instructions {
        self.on_cancel = Some(Rc::new(on));
        self
    }
}

impl Styled for Instructions {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// `n.toLocaleString('en')`.
fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

impl RenderOnce for Instructions {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.setup.instructions;
        let id = self.id;
        let page = in_settings_page();
        let length_id: ElementId = (id.clone(), "length").into();
        let typed = window.use_keyed_state((id.clone(), "typed"), cx, |_, _| Typed {
            said: SharedString::default(),
            generation: 0,
        });
        // A value that is not what the field last said is given to it.
        if typed.read(cx).said != self.value {
            let value = self.value.clone();
            typed.update(cx, |typed, _| {
                typed.said = value;
                typed.generation += 1;
            });
        }
        let generation = typed.read(cx).generation;
        let left = self.limit as i64 - self.value.chars().count() as i64;
        let length = if left <= NEAR {
            text.left(left.max(0) as f64)
        } else {
            text.most(&grouped(self.limit))
        };
        // As tall as what is in it, from a few lines: `scrollHeight + 2`, in the field's own line and padding, the first
        // a whole number.
        let lines = self.value.split('\n').count().max(5);
        let (size, pad) = if page {
            (13., 13. + 4.)
        } else {
            (13.5, 7. + 7.)
        };
        let height = (lines as f32 * size * 1.5 + pad).round() + 2.;
        let describe = match &self.error {
            None => length.clone(),
            Some(error) => format!("{length} {error}"),
        };
        let mut area = Field::area((id.clone(), "field"))
            .fixed()
            // The same field, so focus stays in it as Escape takes back what was typed.
            .given_again_on(generation.to_string())
            .aria_label(text.field)
            .description(describe)
            .invalid(self.error.is_some())
            .default_value(self.value.to_string())
            .placeholder(text.placeholder)
            .rows(5)
            .max_length(self.limit)
            .on_change({
                let (typed, on_change) = (typed.clone(), self.on_change.clone());
                move |value, window, cx| {
                    typed.update(cx, |typed, _| typed.said = value.clone());
                    if let Some(on_change) = &on_change {
                        on_change(value.clone(), window, cx);
                    }
                }
            });
        if self.changed
            && let Some(save) = self.on_save.clone()
        {
            area = area.on_secondary_enter(move |window, cx| save(window, cx));
        }
        let field = el(&STYLES, "field")
            .style("height", format!("{height}px"))
            .styling(area);
        // Always the same tree, so focus stays in the field as Save and Cancel come and go.
        let (cancel, changed) = (self.on_cancel.clone(), self.changed);
        let field = El::new().element(
            div()
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    let key = &event.keystroke;
                    if let Some(cancel) = &cancel
                        && changed
                        && key.key == "escape"
                        && !key.modifiers.modified()
                    {
                        cancel(window, cx);
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                })
                .child(field.into_any_element()),
        );
        let foot = el(&STYLES, "foot")
            .child(el(&STYLES, "length").tag("span").id(length_id).text(length))
            .when(self.changed, |foot| {
                let (cancel, save) = (self.on_cancel.clone(), self.on_save.clone());
                let mut quiet = Button::new((id.clone(), "cancel"), text.cancel)
                    .size(ButtonSize::Small)
                    .variant(ButtonVariant::Quiet);
                if let Some(cancel) = cancel {
                    quiet = quiet.on_click(move |_, window, cx| cancel(window, cx));
                }
                let mut ink = Button::new((id.clone(), "save"), text.save)
                    .size(ButtonSize::Small)
                    .variant(ButtonVariant::Ink);
                if let Some(save) = save {
                    ink = ink.on_click(move |_, window, cx| save(window, cx));
                }
                foot.child(
                    el(&STYLES, "buttons")
                        .tag("span")
                        .element(quiet)
                        .element(ink),
                )
            });
        let failed = self
            .error
            .clone()
            .map(|error| FieldError::new((id.clone(), "error"), error));
        let root = el(&STYLES, "instructions")
            .id(id.clone())
            .refine(&self.style);
        if page {
            root.child(
                el(&STYLES, "panel")
                    .when(self.error.is_some(), |panel| panel.attr("data-invalid", ""))
                    .child(field)
                    .child(foot),
            )
            .when_some(failed, |root, failed| root.element(failed))
        } else {
            root.child(field)
                .when_some(failed, |root, failed| root.element(failed))
                .child(foot)
        }
    }
}

/// Instructions only to be read here, as they were written: those for every project, in a project's settings.
#[derive(IntoElement)]
pub struct InstructionsShown {
    id: ElementId,
    body: SharedString,
    style: StyleRefinement,
}

impl InstructionsShown {
    pub fn new(id: impl Into<ElementId>, body: impl Into<SharedString>) -> InstructionsShown {
        InstructionsShown {
            id: id.into(),
            body: body.into(),
            style: StyleRefinement::default(),
        }
    }
}

impl Styled for InstructionsShown {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for InstructionsShown {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        el(&STYLES, "shown")
            .id(self.id)
            .refine(&self.style)
            .text(self.body)
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui_kit::{IntoElement as _, Role, SharedString, VisualTestContext};

    use super::Instructions;
    use crate::harness::{app, click, frame, nodes, open};

    const KEPT: &str = "Write in British English.";

    /// What the field says.
    fn said(cx: &mut VisualTestContext) -> String {
        nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == Role::MultilineTextInput)
            .and_then(|node| node.node.value().map(str::to_owned))
            .expect("the field")
    }

    /// Escape takes back what was typed, and the person is still in the field: what they type next goes in it.
    #[test]
    fn escape_takes_back_what_was_typed_and_stays_in_the_field() {
        let mut app = app();
        app.update(gpui_kit::base::init);
        let value = Rc::new(RefCell::new(SharedString::from(KEPT)));
        let held = value.clone();
        let cx = open(&mut app, move |_, _| {
            let (typed, back) = (held.clone(), held.clone());
            let now = held.borrow().clone();
            let changed = now != KEPT;
            Instructions::new("instructions", now, 4000)
                .changed(changed)
                .on_change(move |to, window, _| {
                    *typed.borrow_mut() = to;
                    window.refresh();
                })
                .on_cancel(move |window, _| {
                    *back.borrow_mut() = KEPT.into();
                    window.refresh();
                })
                .into_any_element()
        });
        let field = nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == Role::MultilineTextInput)
            .expect("the field");
        click(field.bounds.center(), cx);
        cx.simulate_input("Hm. ");
        frame(cx);
        assert_ne!(said(cx), KEPT);
        cx.simulate_keystrokes("escape");
        frame(cx);
        frame(cx);
        assert_eq!(said(cx), KEPT);
        cx.simulate_input("Still here. ");
        frame(cx);
        assert!(said(cx).contains("Still here."), "{}", said(cx));
    }
}
