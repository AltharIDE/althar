//! `thread/FailedLogs`: `<FailedLogs logs>`.

use althar_kit::css::El;
use althar_kit_thread::{
    failed_logs::{FailedLog, FailedLogs},
    part::IntoEl as _,
};
use gpui_kit::{App, IntoElement, Window};

use crate::tree::{Props, Registry};

const FAILED_LOGS: &str = "src/thread/FailedLogs/FailedLogs.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(FAILED_LOGS, "FailedLogs", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    FailedLogs::new(
        props.id(),
        props.get::<Vec<FailedLog>>("logs").unwrap_or_default(),
    )
    .into_el(window, cx)
}
