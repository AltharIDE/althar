//! `board/KeptRow`: a task kept for later, in one line beside the settled ledger: what it is, and when it was kept.
//! Done sits at its end, a check shown as the row is hovered or has the focus, where it is the person's to settle.
//! What went wrong settling it is said under.

use std::rc::Rc;

use althar_kit::{
    css::{Module, el},
    foundations::IconName,
    primitives::{IconButton, IconButtonSize, Problem, ProblemSize, Tooltip},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{Open, Shape, card, card_title};

static STYLES: Module = Module::new("board/KeptRow/KeptRow.module.css");

/// What a story's JSON gives a row beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KeptRowProps {
    pub title: SharedString,
    /// When it was kept, in words: kept 5h ago.
    pub at: SharedString,
    pub current: bool,
    /// What Done does, on hover: that it stops its page, where it left one running.
    pub done_hint: Option<SharedString>,
    /// Done under way.
    pub busy: bool,
    /// What went wrong settling it, in words.
    pub error: Option<SharedString>,
}

/// One row of what was kept for later. Put it in a [`board_list`](crate::board_list).
#[derive(Clone, IntoElement)]
pub struct KeptRow {
    id: ElementId,
    props: KeptRowProps,
    on_open: Option<Open>,
    on_done: Option<Open>,
    style: StyleRefinement,
}

impl KeptRow {
    pub fn new(id: impl Into<ElementId>, props: KeptRowProps) -> KeptRow {
        KeptRow {
            id: id.into(),
            props,
            on_open: None,
            on_done: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn on_open(mut self, open: impl Fn(&mut Window, &mut App) + 'static) -> KeptRow {
        self.on_open = Some(Rc::new(open));
        self
    }

    /// Settles it; absent where it isn't the person's to settle here.
    pub fn on_done(mut self, done: impl Fn(&mut Window, &mut App) + 'static) -> KeptRow {
        self.on_done = Some(Rc::new(done));
        self
    }
}

impl Styled for KeptRow {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for KeptRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.board.kept_row;
        let id = self.id;
        let props = self.props;
        let row = card(&id, Shape::Row, props.current, self.on_open.clone())
            .class(&STYLES, "row")
            .refine(&self.style);
        let title = card_title(&id, props.title, self.on_open, window, cx).class(&STYLES, "title");
        let hint = props.done_hint;
        row.child(title)
            .child(el(&STYLES, "at").tag("span").text(props.at))
            .when_some(self.on_done, |row, done| {
                let tip = match &hint {
                    None => text.done.to_string(),
                    Some(hint) => text.named(text.done, hint),
                };
                let button = IconButton::new((id.clone(), "done"), IconName::Check, text.done)
                    .size(IconButtonSize::Small)
                    .tooltip(None)
                    .busy(props.busy)
                    .on_click(move |_, window, cx| done(window, cx));
                row.child(
                    el(&STYLES, "done")
                        .tag("span")
                        .on(div()
                            .id((id.clone(), "above"))
                            .on_click(|_, _, cx| crate::own_press(cx)))
                        .element(Tooltip::new((id.clone(), "done-tip"), button, tip)),
                )
            })
            .when_some(props.error.filter(|e| !e.is_empty()), |row, error| {
                row.child(
                    el(&STYLES, "error").element(
                        Problem::new((id.clone(), "error"), error).size(ProblemSize::Small),
                    ),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use gpui_kit::{IntoElement, Role, VisualTestContext};

    use super::{KeptRow, KeptRowProps};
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

    #[test]
    fn done_settles_it_without_opening_the_task() {
        let (done, opened) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let mut app = app();
        let (d, o) = (done.clone(), opened.clone());
        let cx = open(&mut app, move |_, _| {
            let (d, o) = (d.clone(), o.clone());
            KeptRow::new(
                "row",
                KeptRowProps {
                    title: "Prototype: link cards".into(),
                    at: "kept 2d ago".into(),
                    ..KeptRowProps::default()
                },
            )
            .on_open(move |_, _| o.set(o.get() + 1))
            .on_done(move |_, _| d.set(d.get() + 1))
            .into_any_element()
        });
        press("Done", cx);
        assert_eq!((done.get(), opened.get()), (1, 0));
    }
}
