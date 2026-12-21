//! `thread/Thread`: `<Thread label busy?>{children}</Thread>` and `<ThreadMeasure wide?>{children}</ThreadMeasure>`.

use althar_kit::css::El;
use althar_kit_thread::{
    part::IntoEl as _,
    thread::{Thread, ThreadMeasure},
};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, Window};

use super::flow::held;
use crate::tree::{Props, Registry};

const THREAD: &str = "src/thread/Thread/Thread.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(THREAD, "Thread", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
    registry.component(THREAD, "ThreadMeasure", measure);
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    Thread::new(props.id(), props.text("label"))
        .busy(props.bool("busy"))
        .held(held(props.nodes("children"), window, cx))
        .into_el(window, cx)
}

fn measure(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    ThreadMeasure::new()
        .wide(props.bool("wide"))
        .children(props.children())
        .into_any_element()
}
