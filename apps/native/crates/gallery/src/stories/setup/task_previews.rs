//! `setup/TaskPreviews`: `<DiffersLine projects onUseEverywhere? busy? error? />`, `<PlanPreview countdown sample />`,
//! `<RoundsPreview rounds out facts />`, `<PullRequestPreview end screenshots issues seal sample />`,
//! `<PullRequestCard label title number state?>{children}</PullRequestCard>` and `<SettingPreviews>`.

use althar_kit::{
    foundations::{Icon, IconName},
    primitives::{Segmented, SegmentedOption},
};
use althar_kit_setup::task_previews::{
    DifferingProject, DiffersLine, DiffersLineProps, PlanPreview, PlanPreviewProps,
    PullRequestCard, PullRequestPreview, PullRequestPreviewProps, RoundsPreview,
    RoundsPreviewProps, SettingPreviews,
};
use althar_kit_setup::{SettingList, SettingRow, SettingRows, SettingSwitch};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Styled as _, Window, div, px};
use std::rc::Rc;

use crate::tree::{Node, Props, Registry};

const PREFERENCES: &str = "src/setup/Preferences/Preferences.tsx";

/// A `SettingRow` a story of the previews writes out: its control is a function on the web, which the export can't
/// say, so each story's is made here. `Narrow`'s is words, "Open a draft PR".
pub(super) fn rows_of(node: &Node, props: &Props) -> Option<Box<dyn SettingRows>> {
    if !node.is(PREFERENCES, "SettingRow") {
        return None;
    }
    Some(Box::new(setting_row(props)))
}

fn setting_row(props: &Props) -> SettingRow {
    let narrow = props.story() == "setup-taskpreviews-differsline--narrow";
    let mut row = SettingRow::new(props.id(), props.text("title"), move |_, _, _| {
        match narrow {
            // `<span style={{ fontSize: 12.5 }}>Open a draft PR</span>`
            true => div()
                .text_size(px(12.5))
                .child("Open a draft PR")
                .into_any_element(),
            false => gpui_kit::Empty.into_any_element(),
        }
    });
    match props.str("note") {
        Some(words) => row = row.note(words.to_owned()),
        None => {
            if let Some(note) = props.node("note") {
                row = row.note(note);
            }
        }
    }
    if let Some(glyph) = props.node("glyph") {
        row = row.glyph(glyph);
    }
    if let Some(mark) = props.node("mark") {
        row = row.mark(mark);
    }
    row
}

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

/// `Changing`: the choice of how long a plan waits over the preview, which follows it.
fn changing(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let given = props.de::<PlanPreviewProps>();
    let countdown = window.use_keyed_state((id.clone(), "countdown"), cx, |_, _| 25u32);
    let now = *countdown.read(cx);
    let options = [0u32, 10, 25, 60]
        .into_iter()
        .map(|one| {
            SegmentedOption::new(
                one.to_string(),
                match one {
                    0 => "Right away".to_owned(),
                    one => format!("{one}s"),
                },
            )
        })
        .collect();
    let choice = Segmented::new(
        (id.clone(), "choice"),
        options,
        Some(now.to_string().into()),
    )
    .label("Start a plan after")
    .on_change(move |value, window, cx| {
        if let Ok(next) = value.parse::<u32>() {
            countdown.update(cx, |countdown, _| *countdown = next);
            window.refresh();
        }
    });
    div()
        .grid()
        .gap(px(12.))
        .child(choice)
        .child(PlanPreview::new(
            (id, "plan"),
            PlanPreviewProps {
                countdown: now as f32,
                sample: given.sample,
            },
        ))
        .into_any_element()
}

pub fn register(registry: &mut Registry) {
    registry.story(
        "setup-taskpreviews-planpreview--changing-the-setting",
        changing,
    );
    registry.component(PREFERENCES, "SettingRow", |props, _, _| {
        SettingList::new()
            .rows(setting_row(props))
            .into_any_element()
    });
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
