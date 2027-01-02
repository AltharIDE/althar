//! `primitives/FormRow`: one setting in a panel of settings, its name and a line on what it covers beside its control.

use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    AnyElement, App, ElementId, FontWeight, IntoElement, ParentElement, Refineable, RenderOnce,
    SharedString, StyleRefinement, Styled, Window, canvas_again, div, prelude::FluentBuilder as _,
    px, relative,
};

use crate::{
    ActiveTheme,
    primitives::provide::{Provide, provided},
    theme::colour,
};

/// Below this width of its container, a row's label and control stack.
pub const STACKS_BELOW: f32 = 560.;
/// `grid-template-columns: 200px minmax(0, 1fr)`.
const LABEL: f32 = 200.;

/// What a row gives the control inside it: the words that name it, and the line that describes it. The control,
/// whatever it is (a Field, a Select, a Choices group), reads them ([`control_name`]), so the name you see is the name
/// a screen reader hears.
#[derive(Clone, Debug, PartialEq)]
pub struct RowName {
    pub label: SharedString,
    pub note: Option<SharedString>,
}

/// A control's name and description (`useControlName`): its own `label` where it has one, described by the row's note;
/// otherwise the row around it, by its label and its note. A control with neither is unnamed. Call it as the control
/// renders.
pub fn control_name(label: Option<SharedString>) -> (Option<SharedString>, Option<SharedString>) {
    let row = provided::<RowName>();
    let note = row.as_ref().and_then(|row| row.note.clone());
    match (label, row) {
        (Some(label), _) => (Some(label), note),
        (None, Some(row)) => (Some(row.label.clone()), note),
        (None, None) => (None, None),
    }
}

/// One setting in a panel of settings: its name and a line on what it covers on the left, the control on the right, a
/// rule above. Below 560px of its container the two stack.
///
/// CSS reads the container's width as it lays the row out (`@container (max-width: 560px)`); GPUI has no container
/// queries, so the row reads its own width, which a row's container gives it whole, as it was last laid out, and lays
/// itself out again when that crosses 560px: on the frame after, as a `ResizeObserver` would.
#[derive(IntoElement)]
pub struct FormRow {
    id: ElementId,
    label: SharedString,
    note: Option<SharedString>,
    control: AnyElement,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl FormRow {
    /// A row naming `control` by `label`.
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        control: impl IntoElement,
    ) -> FormRow {
        FormRow {
            id: id.into(),
            label: label.into(),
            note: None,
            control: control.into_any_element(),
            style: StyleRefinement::default(),
        }
    }

    /// A line on what it covers, under the label. It describes the control.
    pub fn note(mut self, note: impl Into<SharedString>) -> FormRow {
        self.note = Some(note.into());
        self
    }
}

impl Styled for FormRow {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for FormRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let width = window
            .use_keyed_state((self.id.clone(), "width"), cx, |_, _| {
                Rc::new(Cell::new(None::<f32>))
            })
            .read(cx)
            .clone();
        let stacked = width.get().is_some_and(|width| width <= STACKS_BELOW);
        let name = Rc::new(RowName {
            label: self.label.clone(),
            note: self.note.clone(),
        });
        let mut row = div()
            .relative()
            .flex()
            .when(stacked, |row| row.flex_col())
            .gap(px(if stacked { 10. } else { 24. }))
            .px(px(22.))
            .py(px(18.))
            .border_t_1()
            .border_color(colour(theme.line));
        row.style().refine(&self.style);
        row.child(
            // Where the row is now: laid out again on the next frame where it crossed the width it stacks at.
            canvas_again(
                move |bounds, window, _| {
                    let now = f32::from(bounds.size.width);
                    let before = width.replace(Some(now));
                    let stacks =
                        |width: Option<f32>| width.is_some_and(|width| width <= STACKS_BELOW);
                    if stacks(before) != stacks(Some(now)) {
                        window.refresh_before_shown();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(3.))
                .pt(px(7.))
                .map(|label| match stacked {
                    true => label.w_full(),
                    false => label.w(px(LABEL)),
                })
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colour(theme.t_1))
                        .child(self.label),
                )
                .when_some(self.note, |label, note| {
                    label.child(
                        div()
                            .text_size(px(11.5))
                            .line_height(relative(1.5))
                            .text_color(colour(theme.t_3))
                            .child(note),
                    )
                }),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .child(Provide::new(name, self.control)),
        )
    }
}
