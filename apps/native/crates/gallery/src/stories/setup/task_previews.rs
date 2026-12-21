//! `setup/TaskPreviews`: `<DiffersLine projects onUseEverywhere? busy? error? />`, `<PlanPreview countdown sample />`,
//! `<RoundsPreview rounds out facts />`, `<PullRequestPreview end screenshots issues seal sample />`,
//! `<PullRequestCard label title number state?>{children}</PullRequestCard>` and `<SettingPreviews>`.

use althar_kit_setup::task_previews::{
    DiffersLine, DiffersLineProps, PlanPreview, PlanPreviewProps, PullRequestCard,
    PullRequestPreview, PullRequestPreviewProps, RoundsPreview, RoundsPreviewProps,
    SettingPreviews,
};
use gpui_kit::{IntoElement, ParentElement};

use crate::tree::Registry;

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/setup/TaskPreviews/DiffersLine.tsx",
        "DiffersLine",
        |props, _, _| {
            let mut line = DiffersLine::new(props.id(), props.de::<DiffersLineProps>());
            if let Some(on) = props.handler("onUseEverywhere") {
                line = line.on_use_everywhere(on.listener());
            }
            line.into_any_element()
        },
    );
    registry.component(
        "src/setup/TaskPreviews/PlanPreview.tsx",
        "PlanPreview",
        |props, _, _| {
            PlanPreview::new(props.id(), props.de::<PlanPreviewProps>()).into_any_element()
        },
    );
    registry.component(
        "src/setup/TaskPreviews/RoundsPreview.tsx",
        "RoundsPreview",
        |props, _, _| {
            RoundsPreview::new(props.id(), props.de::<RoundsPreviewProps>()).into_any_element()
        },
    );
    registry.component(
        "src/setup/TaskPreviews/PullRequestPreview.tsx",
        "PullRequestPreview",
        |props, _, _| {
            PullRequestPreview::new(props.id(), props.de::<PullRequestPreviewProps>())
                .into_any_element()
        },
    );
    registry.component(
        "src/setup/TaskPreviews/PullRequestCard.tsx",
        "PullRequestCard",
        |props, _, _| {
            let mut card = PullRequestCard::new(
                props.id(),
                props.text("label"),
                props.text("title"),
                props.text("number"),
            );
            if let Some(state) = props.node("state") {
                card = card.state(state);
            }
            card.children(props.children()).into_any_element()
        },
    );
    registry.component(
        "src/setup/TaskPreviews/SettingPreviews.tsx",
        "SettingPreviews",
        |props, _, _| {
            SettingPreviews::new()
                .children(props.children())
                .into_any_element()
        },
    );
}
