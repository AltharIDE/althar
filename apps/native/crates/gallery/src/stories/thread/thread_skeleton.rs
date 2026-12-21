//! `thread/ThreadSkeleton`: `<ThreadSkeleton label />`.

use althar_kit::css::El;
use althar_kit_thread::{part::IntoEl as _, thread_skeleton::ThreadSkeleton};
use gpui_kit::{App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/ThreadSkeleton/ThreadSkeleton.tsx",
        "ThreadSkeleton",
        |props, window, cx| part(props, window, cx).into_any_element(),
    );
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    ThreadSkeleton::new(props.id(), props.text("label")).into_el(window, cx)
}
