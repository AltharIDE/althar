//! `primitives/ResizeHandle`: `<ResizeHandle value min max label edge? step? onChange onCommit? onReset?>`, and its
//! stories' own parts: `Columns` and `CommittingOnce`'s render, which keep the width in `useState` as the handle moves
//! it.

use althar_kit::{
    ActiveTheme,
    css::El,
    observe::ObservePart as _,
    primitives::{ResizeHandle, ResizeHandleProps},
    theme::colour,
};
use gpui_kit::{
    AnyElement, App, Entity, IntoElement, ParentElement, SharedString, Styled, Window, div, px,
};

use crate::tree::{Props, Registry};

const STORIES: &str = "src/primitives/ResizeHandle/ResizeHandle.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/primitives/ResizeHandle/ResizeHandle.tsx",
        "ResizeHandle",
        resize_handle,
    );
    registry.local(STORIES, "Columns", columns);
    registry.story("primitives-resizehandle--committing-once", committing_once);
}

fn resize_handle(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut handle = ResizeHandle::new(props.id(), props.de::<ResizeHandleProps>());
    if let Some(on) = props.handler("onChange") {
        handle = handle.on_change(move |width, _, _| on.call([width]));
    }
    if let Some(on) = props.handler("onCommit") {
        handle = handle.on_commit(move |width, _, _| on.call([width]));
    }
    if let Some(on) = props.handler("onReset") {
        handle = handle.on_reset(move |_, _| on.call(()));
    }
    handle.into_any_element()
}

/// The handle the stories draw: 240 to 480, named for what it resizes.
fn handle(id: gpui_kit::ElementId, width: f32) -> ResizeHandle {
    ResizeHandle::new(
        id,
        ResizeHandleProps {
            value: width,
            min: 240.,
            max: 480.,
            label: "Width of the conversation".into(),
            ..ResizeHandleProps::default()
        },
    )
}

/// `Columns`: a column with the handle on its end, beside the rest; its width is the story's `useState`, set by the
/// handle's `onChange` and put back to `start` by `onReset`.
fn columns(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let theme = cx.theme().tokens;
    let id = props.id();
    let start = props.f32("start").unwrap_or(320.);
    let width: Entity<f32> = window.use_keyed_state((id.clone(), "width"), cx, move |_, _| start);
    let now = *width.read(cx);
    let (set, reset) = (width.clone(), width.clone());
    let handle = handle((id, "handle").into(), now)
        .on_change(move |to, window, cx| {
            set.update(cx, |width, _| *width = to);
            window.refresh();
        })
        .on_reset(move |window, cx| {
            reset.update(cx, |width, _| *width = start);
            window.refresh();
        });
    div()
        .flex()
        .h(px(160.))
        .border_1()
        .border_color(colour(theme.line))
        .bg(colour(theme.n_2))
        .child(
            div()
                .relative()
                .w(px(now))
                .flex_none()
                .bg(colour(theme.n_1))
                .border_r_1()
                .border_color(colour(theme.line))
                .child(
                    div()
                        .m(px(16.))
                        .text_size(px(12.))
                        .text_color(colour(theme.t_3))
                        .child(SharedString::from(format!("{now}px"))),
                )
                .child(handle)
                .part("div"),
        )
        .child(div().flex_1())
        .into_any_element()
}

/// `CommittingOnce`: a column whose handle says where each move ended, kept in a line (`data-testid="kept"`).
fn committing_once(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let theme = cx.theme().tokens;
    let id = props.id();
    let width: Entity<f32> = window.use_keyed_state((id.clone(), "width"), cx, |_, _| 320.);
    let kept: Entity<Vec<f32>> = window.use_keyed_state((id.clone(), "kept"), cx, |_, _| vec![]);
    let now = *width.read(cx);
    let words = kept
        .read(cx)
        .iter()
        .map(|at| format!("{at}"))
        .collect::<Vec<_>>()
        .join(" ");
    let (set, keep) = (width.clone(), kept.clone());
    let handle = handle((id, "handle").into(), now)
        .on_change(move |to, window, cx| {
            set.update(cx, |width, _| *width = to);
            window.refresh();
        })
        .on_commit(move |at, window, cx| {
            keep.update(cx, |all, _| all.push(at));
            window.refresh();
        });
    div()
        .relative()
        .w(px(now))
        .h(px(120.))
        .bg(colour(theme.n_1))
        .child(
            El::new()
                .tag("p")
                .attr("data-testid", "kept")
                .style("margin", "16px")
                .style("font-size", "12px")
                .text(words),
        )
        .child(handle)
        .part("div")
        .into_any_element()
}
