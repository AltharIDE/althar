//! `thread/WorkedFor`: `<WorkedFor took most? spent? live? said? now? defaultOpen?>{work}</WorkedFor>`,
//! `<WorkNow icon?>{words}</WorkNow>` and `<Shimmer>{words}</Shimmer>`.

use althar_kit::{css::El, foundations::IconName};
use althar_kit_thread::{
    part::IntoEl as _,
    worked_for::{WorkedFor, shimmer, work_now},
};
use gpui_kit::{App, IntoElement, SharedString, Window};

use super::flow::held;
use crate::tree::{Props, Registry};

const WORKED: &str = "src/thread/WorkedFor/WorkedFor.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(WORKED, "WorkedFor", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
    registry.component(WORKED, "WorkNow", |props, window, cx| {
        now_part(props, window, cx).into_any_element()
    });
    registry.inline(WORKED, "Shimmer");
    registry.component(WORKED, "Shimmer", |props, _, _| {
        shimmer(props.text("children")).into_any_element()
    });
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let mut worked = WorkedFor::new(props.id(), props.text("took"))
        .live(props.bool("live"))
        .default_open(props.bool("defaultOpen"))
        .spent(props.get::<Vec<SharedString>>("spent").unwrap_or_default())
        .said(held(props.nodes("said"), window, cx))
        .now(held(props.nodes("now"), window, cx));
    if let Some(most) = props.str("most") {
        worked = worked.most(most.to_owned());
    }
    if props
        .raw("children")
        .is_some_and(|children| !matches!(children, crate::data::Value::Null))
    {
        worked = worked.held(held(props.nodes("children"), window, cx));
    }
    worked.into_el(window, cx)
}

pub fn now_part(props: &Props, _: &mut Window, _: &mut App) -> El {
    work_now(props.get::<IconName>("icon"), props.text("children"))
}

/// The stories' `<EditedRouter />`: an edit whose path opens the file beside the thread, where the shell it is drawn in
/// opens documents. The export read its first render outside any shell, where it opens nothing.
pub fn edited_router(props: &Props, window: &mut Window, cx: &mut App) -> El {
    use althar_kit::{foundations::vocabulary::ToolKind, primitives::Delta};
    use althar_kit_reads::shell::thread_shell;
    use althar_kit_thread::tool::Tool;

    let mut tool = Tool::new(
        props.id(),
        ToolKind::Edit,
        "Edited",
        "src/refunds/router.ts",
    )
    .meta_element(Delta::new().added(14).removed(3), "+14 −3");
    if thread_shell().open_doc.is_some() {
        tool = tool.on_open_target(|_, _| {});
    }
    tool.into_el(window, cx)
}
