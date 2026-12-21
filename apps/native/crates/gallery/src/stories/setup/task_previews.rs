//! `setup/TaskPreviews`: `<DiffersLine projects onUseEverywhere? busy? error? />`, `<PlanPreview countdown sample />`,
//! `<RoundsPreview rounds out facts />`, `<PullRequestPreview end screenshots issues seal sample />`,
//! `<PullRequestCard label title number state?>{children}</PullRequestCard>` and `<SettingPreviews>`.

use althar_kit::foundations::{Icon, IconName};
use althar_kit_setup::task_previews::{
    DifferingProject, DiffersLine, DiffersLineProps, PlanPreview, PlanPreviewProps,
    PullRequestCard, PullRequestPreview, PullRequestPreviewProps, RoundsPreview,
    RoundsPreviewProps, SettingPreviews,
};
use althar_kit_setup::{SettingList, SettingSwitch};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Window};
use std::rc::Rc;

use crate::tree::{Props, Registry};

/// `InRow`: the line as it sits, the note of a setting's row, which describes the row's switch by all it says.
fn in_row(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut line = DiffersLine::new(props.id(), props.de::<DiffersLineProps>());
    if let Some(on) = props.handler("onUseEverywhere") {
        line = line.on_use_everywhere(on.listener());
    }
    row(props, line)
}

/// `Kept`: kept the way a consumer keeps it: pressed, it works, then no project differs.
fn kept(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    // 0 as it starts, 1 while it works, 2 once no project differs.
    let phase = window.use_keyed_state((id.clone(), "phase"), cx, |_, _| 0u8);
    let task = window.use_keyed_state((id.clone(), "timer"), cx, |_, _| None::<gpui_kit::Task<()>>);
    let now = *phase.read(cx);
    let two = |id: &'static str, value: &'static str| DifferingProject {
        id: id.into(),
        name: id.into(),
        value: value.into(),
    };
    let line = DiffersLine::new(
        id,
        DiffersLineProps {
            projects: if now == 2 {
                Vec::new()
            } else {
                vec![
                    two("fnt", "Open a pull request for review"),
                    two("althar", "Off"),
                ]
            },
            busy: now == 1,
            error: None,
        },
    )
    .on_use_everywhere(move |_, window, cx| {
        phase.update(cx, |phase, _| *phase = 1);
        let kept = phase.downgrade();
        let wait = window.spawn(cx, async move |cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(300))
                .await;
            if let Some(phase) = kept.upgrade() {
                let _ = cx.update(|window, cx| {
                    phase.update(cx, |phase, _| *phase = 2);
                    window.refresh();
                });
            }
        });
        task.update(cx, |task, _| *task = Some(wait));
        window.refresh();
    });
    row(props, line)
}

/// The row the line is the note of.
fn row(props: &Props, line: DiffersLine) -> AnyElement {
    let said = line.said();
    SettingList::new()
        .rows(
            SettingSwitch::build(
                (props.id(), "row"),
                "Post screenshots to pull requests automatically",
                false,
                false,
                Some(Rc::new(|_: bool, _: &mut Window, _: &mut App| {}) as _),
            )
            .glyph(Icon::new(IconName::Image).size(15.))
            .note(line.into_any_element())
            .described(said),
        )
        .into_any_element()
}

pub fn register(registry: &mut Registry) {
    registry.local(
        "src/setup/TaskPreviews/DiffersLine.stories.tsx",
        "InRow",
        in_row,
    );
    registry.local(
        "src/setup/TaskPreviews/DiffersLine.stories.tsx",
        "Kept",
        kept,
    );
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
