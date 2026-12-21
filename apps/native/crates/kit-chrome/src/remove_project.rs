//! `chrome/RemoveProject`: taking a project out of Althar, asked first: what stops, what goes and what stays. It is
//! the one step; nothing goes until it is pressed, and Cancel, first, has focus as it opens. One that didn't go says
//! why, and Remove project stays to try again.

use std::rc::Rc;

use althar_kit::primitives::{Button, ButtonVariant, Dialog, Problem};
use althar_words::words;
use gpui_kit::{
    App, ElementId, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window, div, px,
};
use serde::Deserialize;

use crate::sheet::{Then, bulleted};

/// `width={460}`.
const WIDTH: f32 = 460.;

/// What a story's JSON gives it, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RemoveProjectProps {
    pub project: SharedString,
    /// Its tasks under way: running, or waiting on the person.
    pub working: u32,
    /// Where its tasks' worktrees are; `None` where it has none.
    pub worktrees: Option<SharedString>,
    pub busy: bool,
    pub error: Option<SharedString>,
}

/// `RemoveProject::new("remove", props).on_remove(…).on_close(…)`.
#[derive(IntoElement)]
pub struct RemoveProject {
    id: ElementId,
    props: RemoveProjectProps,
    on_remove: Option<Then>,
    on_close: Option<Then>,
}

impl RemoveProject {
    pub fn new(id: impl Into<ElementId>, props: RemoveProjectProps) -> RemoveProject {
        RemoveProject {
            id: id.into(),
            props,
            on_remove: None,
            on_close: None,
        }
    }

    pub fn on_remove(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> RemoveProject {
        self.on_remove = Some(Rc::new(on));
        self
    }

    /// Cancel, Escape or a press outside.
    pub fn on_close(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> RemoveProject {
        self.on_close = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for RemoveProject {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.chrome.remove_project;
        let id = self.id;
        let props = self.props;
        let close = self.on_close.clone();
        let close_with = move |window: &mut Window, cx: &mut App| {
            if let Some(close) = &close {
                close(window, cx);
            }
        };
        let cancel = {
            let close = self.on_close.clone();
            Button::new((id.clone(), "cancel"), t.cancel)
                .variant(ButtonVariant::Quiet)
                .on_click(move |_, window, cx| {
                    if let Some(close) = &close {
                        close(window, cx);
                    }
                })
        };
        let remove = {
            let remove = self.on_remove.clone();
            Button::new((id.clone(), "remove"), t.remove)
                .variant(ButtonVariant::Danger)
                .busy(props.busy)
                .on_click(move |_, window, cx| {
                    if let Some(remove) = &remove {
                        remove(window, cx);
                    }
                })
        };
        let mut items = Vec::new();
        if props.working > 0 {
            items.push(
                div()
                    .child(t.working(props.working.into()))
                    .into_any_element(),
            );
        }
        items.push(
            div()
                .child(match props.worktrees {
                    None => t.kept_folders,
                    Some(_) => t.kept,
                })
                .into_any_element(),
        );
        Dialog::new(id.clone(), t.title(&props.project), close_with)
            .width(WIDTH)
            .actions([cancel.into_any_element(), remove.into_any_element()])
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(bulleted((id.clone(), "list"), items, false, cx))
                    .children(
                        props
                            .error
                            .map(|error| Problem::new((id.clone(), "error"), error)),
                    ),
            )
    }
}
