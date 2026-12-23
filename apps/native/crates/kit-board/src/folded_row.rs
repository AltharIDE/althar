//! `board/FoldedRow`: a task stopped because its work went on in another: settled in all but name, so one quiet row
//! rather than a card waiting on the person. Its title, when it stopped, and the task its work went on in, which opens
//! that task. Resume, quiet at its end, shows as the row is hovered or has the focus.
//!
//! The web's `title` on the line that says where it went (its whole on hover) has no counterpart in GPUI.

use std::rc::Rc;

use althar_kit::{
    css::{Module, el},
    primitives::{Button, ButtonSize, ButtonVariant, LinkButton},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{Open, Shape, card, card_title};

static STYLES: Module = Module::new("board/FoldedRow/FoldedRow.module.css");

/// What a story's JSON gives a row beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FoldedRowProps {
    pub title: SharedString,
    /// The task its work went on in, by its title.
    pub into: SharedString,
    /// When it stopped: 5m ago.
    pub at: Option<SharedString>,
    pub current: bool,
    /// Resume under way.
    pub resuming: bool,
}

/// One row of a task whose work went on in another. Put it in a [`board_list`](crate::board_list).
#[derive(Clone, IntoElement)]
pub struct FoldedRow {
    id: ElementId,
    props: FoldedRowProps,
    on_open: Option<Open>,
    on_open_into: Option<Open>,
    on_resume: Option<Open>,
    style: StyleRefinement,
}

impl FoldedRow {
    pub fn new(id: impl Into<ElementId>, props: FoldedRowProps) -> FoldedRow {
        FoldedRow {
            id: id.into(),
            props,
            on_open: None,
            on_open_into: None,
            on_resume: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn on_open(mut self, open: impl Fn(&mut Window, &mut App) + 'static) -> FoldedRow {
        self.on_open = Some(Rc::new(open));
        self
    }

    /// Opens the task its work went on in: its title is then a link, apart from the row's own press.
    pub fn on_open_into(mut self, open: impl Fn(&mut Window, &mut App) + 'static) -> FoldedRow {
        self.on_open_into = Some(Rc::new(open));
        self
    }

    /// Carries it on; absent where it can't be from here.
    pub fn on_resume(mut self, resume: impl Fn(&mut Window, &mut App) + 'static) -> FoldedRow {
        self.on_resume = Some(Rc::new(resume));
        self
    }
}

impl Styled for FoldedRow {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for FoldedRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.board.folded_row;
        let id = self.id;
        let props = self.props;
        let row = card(&id, Shape::Row, props.current, self.on_open.clone())
            .class(&STYLES, "row")
            .refine(&self.style);
        let title = card_title(&id, props.title, self.on_open, window, cx).class(&STYLES, "title");
        let task = match self.on_open_into {
            None => el(&STYLES, "task").tag("span").text(props.into.clone()),
            Some(open) => el(&STYLES, "task").styling(
                LinkButton::new((id.clone(), "into"), props.into.clone()).on_click(
                    move |_, window, cx| {
                        crate::own_press(cx);
                        open(window, cx)
                    },
                ),
            ),
        };
        row.child(title)
            .when_some(props.at.filter(|at| !at.is_empty()), |row, at| {
                row.child(el(&STYLES, "at").tag("span").text(at))
            })
            .child(
                el(&STYLES, "into")
                    .tag("p")
                    .attr("title", text.folded_into(&props.into))
                    .child(
                        el(&STYLES, "lead")
                            .tag("span")
                            .text(format!("{} ", text.folded)),
                    )
                    .child(task),
            )
            .when_some(self.on_resume, |row, resume| {
                row.child(
                    el(
                        &STYLES,
                        if props.resuming {
                            "resume busy"
                        } else {
                            "resume"
                        },
                    )
                    .tag("span")
                    .on(div()
                        .id((id.clone(), "above"))
                        .on_click(|_, _, cx| crate::own_press(cx)))
                    .element(
                        Button::new((id.clone(), "resume"), text.resume)
                            .variant(ButtonVariant::Quiet)
                            .size(ButtonSize::Small)
                            .busy(props.resuming)
                            .on_click(move |_, window, cx| resume(window, cx)),
                    ),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use gpui_kit::{IntoElement, Role, VisualTestContext};

    use super::{FoldedRow, FoldedRowProps};
    use crate::harness::{app, click, nodes, open};

    fn press(name: &str, cx: &mut VisualTestContext) {
        let at = nodes(cx)
            .iter()
            .find(|node| node.node.role() == Role::Button && node.node.label() == Some(name))
            .unwrap_or_else(|| panic!("a button named {name}"))
            .bounds
            .center();
        click(at, cx);
    }

    fn row(resumed: Rc<Cell<usize>>, opened: Rc<Cell<usize>>) -> impl Fn() -> gpui_kit::AnyElement {
        move || {
            let (resumed, opened) = (resumed.clone(), opened.clone());
            FoldedRow::new(
                "row",
                FoldedRowProps {
                    title: "Mobile: crisp pull-to-reload icon".into(),
                    into: "Phone pairs with this Mac".into(),
                    at: Some("just now".into()),
                    ..FoldedRowProps::default()
                },
            )
            .on_open(move |_, _| opened.set(opened.get() + 1))
            .on_resume(move |_, _| resumed.set(resumed.get() + 1))
            .into_any_element()
        }
    }

    #[test]
    fn resume_is_pressed_apart_from_the_rows_own_press() {
        let (resumed, opened) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let mut app = app();
        let make = row(resumed.clone(), opened.clone());
        let cx = open(&mut app, move |_, _| make());
        press("Resume", cx);
        assert_eq!((resumed.get(), opened.get()), (1, 0));
        press("Mobile: crisp pull-to-reload icon", cx);
        assert_eq!((resumed.get(), opened.get()), (1, 1));
    }
}
