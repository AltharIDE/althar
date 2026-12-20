//! `primitives/Kbd/Kbd.stories.tsx`: Primitives/Kbd.

use althar_kit::{ActiveTheme, primitives::Kbd, theme::colour};
use gpui_kit::{AnyElement, App, Hsla, IntoElement, ParentElement, Styled, Window, div, px};

use crate::{
    stories::{Frame, Layout, Story},
    storybook::states::{StateCell, States},
};

pub const STORIES: &[Story] = &[Story {
    id: "primitives-kbd--all-states",
    layout: Layout::Padded,
    render: all_states,
}];

/// On a filled button it takes the button's words' colour: violet, then ink.
fn fill(background: Hsla, color: Hsla, key: &'static str) -> AnyElement {
    div()
        .flex()
        .p(px(6.))
        .rounded(px(7.))
        .bg(background)
        .text_color(color)
        .child(Kbd::new(key).on_fill(true))
        .into_any_element()
}

fn all_states(frame: &Frame, _: &mut Window, cx: &mut App) -> AnyElement {
    let theme = cx.theme().tokens;
    States::new(vec![
        StateCell::new("key", Kbd::new("↵")),
        StateCell::new("word", Kbd::new("esc")),
        StateCell::new("chord", Kbd::new("⌘P")),
        StateCell::new(
            "on fill",
            fill(colour(theme.signal_fill), colour(theme.on_signal), "↵"),
        ),
        StateCell::new(
            "on ink",
            fill(colour(theme.ink_fill), colour(theme.on_ink), "esc"),
        ),
    ])
    .render(frame, cx)
}
