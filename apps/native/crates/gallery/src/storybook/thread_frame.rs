//! `packages/ui/src/storybook/ThreadFrame.tsx` and its module: a thread's column for stories, at the reading width,
//! centred in room that is measured, as the task's face holds its thread. A grid of states lays its cells out across
//! the canvas instead (`.column:has(> [data-states]) { max-width: none }`).
//!
//! On the web it also gives the thread a working shell, so a document, a table or an image a story opens shows in a
//! side panel or the lightbox; those open from a play, and are the thread area's to port with the panels they show.

use std::rc::Rc;

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement, Styled, Window, div, prelude::FluentBuilder as _,
    px,
};

use crate::{
    data::Value,
    tree::{Node, Props},
};

/// `<ThreadFrame term?>{children}</ThreadFrame>`.
pub fn build(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    // `data-term` on the frame, which a terminal inside reads (`[data-term='dark'] .term`).
    let term = props.str("term").unwrap_or("paper");
    let inside = props
        .scope()
        .child("children")
        .with_attr("data-term".into(), Rc::from(term));
    let nodes = props
        .raw("children")
        .map(|children| Node::flatten(children, &inside))
        .unwrap_or_default();
    let states = nodes.first().is_some_and(|node| {
        node.is("src/storybook/States.tsx", "States")
            || node.element().is_some_and(|element| {
                element
                    .props
                    .get("data-states")
                    .is_some_and(|it| !matches!(it, Value::Null))
            })
    });
    let measure = props
        .var("--measure")
        .and_then(|measure| props.css_px(&measure))
        .unwrap_or(tokens::MEASURE);
    // `.frame`: one column, `minmax(0, 1fr)`, its item centred across it; at least 120px tall.
    div()
        .flex()
        .flex_col()
        .items_center()
        .min_h(px(120.))
        .child(
            // `.column`: the reading width, `padding: 8px 0 24px`.
            div()
                .w_full()
                .when(!states, |column| column.max_w(px(measure)))
                .pt(px(8.))
                .pb(px(24.))
                .map(|column| {
                    // The thread's parts stand in one block as elements of its tree, so what CSS says of one
                    // against the next (`.tool + .tool`) holds as it does under the web's `.column`.
                    #[cfg(feature = "thread")]
                    {
                        column.child(crate::stories::thread::flow::column(nodes, window, cx))
                    }
                    #[cfg(not(feature = "thread"))]
                    {
                        column.children(nodes)
                    }
                }),
        )
        .into_any_element()
}
