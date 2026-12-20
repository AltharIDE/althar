//! `primitives/Heading/Heading.stories.tsx`: Primitives/Heading.

use althar_kit::primitives::{Heading, HeadingLevel};
use gpui_kit::{AnyElement, App, Window};

use crate::{
    stories::{Frame, Layout, Story},
    storybook::states::{StateCell, States},
};

pub const STORIES: &[Story] = &[Story {
    id: "primitives-heading--all-states",
    layout: Layout::Padded,
    render: all_states,
}];

/* The rank sets the outline, not the look: without a class every rank is plain text. */
fn all_states(frame: &Frame, _: &mut Window, cx: &mut App) -> AnyElement {
    States::new(vec![
        StateCell::new(
            "h1",
            Heading::new("h1", HeadingLevel::H1, "Checkout retries"),
        ),
        StateCell::new(
            "h2",
            Heading::new("h2", HeadingLevel::H2, "Checkout retries"),
        ),
        StateCell::new(
            "h3",
            Heading::new("h3", HeadingLevel::H3, "Checkout retries"),
        ),
        StateCell::new(
            "h6",
            Heading::new("h6", HeadingLevel::H6, "Checkout retries"),
        ),
    ])
    .render(frame, cx)
}
