//! What stands in a file's or a canvas's place where it couldn't be opened: why, and Try again.

use std::rc::Rc;

use althar_kit::ActiveTheme as _;
use althar_kit::primitives::{Button, ButtonSize};
use althar_kit::theme::colour;
use althar_words::words;
use gpui_kit::{
    App, ClickEvent, Context, Div, Entity, IntoElement, ParentElement, SharedString, Styled, Task,
    Window, div, px,
};

use crate::{PageView, Standing};

/// What opens a page: done as the pane is made, and once more by Try again.
pub(crate) type Opens<T> = Rc<dyn Fn(&mut Context<T>) -> Task<()>>;

/// Whether a page went before it drew anything, as its engine ended: nothing is left to wait for.
pub(crate) fn ended_unseen(view: &Entity<PageView>, cx: &App) -> bool {
    let view = view.read(cx);
    *view.standing() == Standing::Gone && !view.drawn()
}

/// `failed` says what couldn't be opened, where `why` doesn't say it; `again`, pressed, opens it once more.
pub(crate) fn unopened(
    id: &'static str,
    failed: Option<&'static str>,
    why: SharedString,
    again: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let theme = cx.theme().tokens;
    let words = div().text_size(px(13.)).text_color(colour(theme.t_2));
    let words = match failed {
        None => words.child(why),
        Some(failed) => words.child(failed).child(
            div()
                .text_size(px(12.))
                .text_color(colour(theme.t_3))
                .child(why),
        ),
    };
    let again = Button::new(id, self::words().app.projects.page_view.try_again)
        .size(ButtonSize::Small)
        .on_click(again);
    div()
        .p(px(16.))
        .flex()
        .flex_col()
        .items_start()
        .gap(px(12.))
        .child(words)
        .child(again.into_any_element())
}
