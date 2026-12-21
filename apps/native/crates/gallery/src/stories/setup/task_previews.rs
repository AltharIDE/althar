//! `setup/TaskPreviews`: `<DiffersLine projects onUseEverywhere? busy? error? />`, `<PlanPreview countdown sample />`,
//! `<RoundsPreview rounds out facts />`, `<PullRequestPreview end screenshots issues seal sample />`,
//! `<PullRequestCard label title number state?>{children}</PullRequestCard>` and `<SettingPreviews>`.

use althar_kit::{
    foundations::{Icon, IconName, TaskEnd, vocabulary_text::task_end_text},
    primitives::{Segmented, SegmentedOption, Select, SelectOption},
    seal::SealFacts,
    theme::colour,
};
use althar_kit_setup::task_previews::{
    DifferingProject, DiffersLine, DiffersLineProps, PlanPreview, PlanPreviewProps,
    PullRequestCard, PullRequestPreview, PullRequestPreviewProps, RoundsPreview,
    RoundsPreviewProps, SettingPreviews,
};
use althar_kit_setup::{
    SettingList, SettingRow, SettingRows, SettingSwitch, plans_and_reviews_text, review_seal_glyph,
};
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement, SharedString, Styled as _, Window, div,
    px,
};
use std::rc::Rc;

use crate::tree::{Node, Props, Registry};

const PREFERENCES: &str = "src/setup/Preferences/Preferences.tsx";

/// A `SettingRow` a story of the previews writes out: its control is a function on the web, which the export can't
/// say, so each story's is made here by the row's name; and, on the project's page of `In Settings`, its switches,
/// kept as the stories' `ProjectTasks` keeps them, so the pull request above follows them.
pub(super) fn rows_of(
    node: &Node,
    props: &Props,
    window: &mut Window,
    cx: &mut App,
) -> Option<Box<dyn SettingRows>> {
    if node.is(PREFERENCES, "SettingRow") {
        return Some(Box::new(setting_row(props)));
    }
    if node.is(PREFERENCES, "SettingSwitch") && props.story().starts_with(PROJECTS_TASKS) {
        return Some(Box::new(kept_switch(props, window, cx)));
    }
    // A switch whose note is the line of the projects that differ is described by all the line says.
    if node.is(PREFERENCES, "SettingSwitch")
        && props.story().starts_with(IN_SETTINGS)
        && let Some(line) = props
            .nodes("note")
            .into_iter()
            .find(|note| note.is("src/setup/TaskPreviews/DiffersLine.tsx", "DiffersLine"))
        && let Some(given) = line.props()
    {
        let mut line = DiffersLine::new(given.id(), given.de::<DiffersLineProps>());
        if let Some(on) = given.handler("onUseEverywhere") {
            line = line.on_use_everywhere(on.listener());
        }
        let said = line.said();
        let mut switch = SettingSwitch::build(
            props.id(),
            props.text("title"),
            props.bool("checked"),
            false,
            Some(Rc::new(|_: bool, _: &mut Window, _: &mut App| {}) as _),
        )
        .note(line.into_any_element())
        .described(said);
        if let Some(glyph) = props.node("glyph") {
            switch = switch.glyph(glyph);
        }
        return Some(Box::new(switch));
    }
    None
}

const IN_SETTINGS: &str = "setup-taskpreviews-in-settings--";
const PROJECTS_TASKS: &str = "setup-taskpreviews-in-settings--projects-tasks";

/// What `ProjectTasks` keeps that its pull request shows.
#[derive(Clone, Copy)]
struct ProjectTasks {
    shots: bool,
    issues: bool,
}

fn project_tasks(window: &mut Window, cx: &mut App) -> gpui_kit::Entity<ProjectTasks> {
    window.use_keyed_state("project-tasks", cx, |_, _| ProjectTasks {
        shots: false,
        issues: true,
    })
}

const SHOTS: &str = "Post screenshots to pull requests automatically";
const ISSUES: &str = "Move issues along with their tasks";

/// A switch of `ProjectTasks`, which keeps what it is turned to.
fn kept_switch(props: &Props, window: &mut Window, cx: &mut App) -> SettingSwitch {
    let title = props.text("title");
    let first = props.bool("checked");
    let own = window.use_keyed_state((props.id(), "on"), cx, |_, _| first);
    let shown = project_tasks(window, cx);
    let on = *own.read(cx);
    let name = title.clone();
    let mut switch = SettingSwitch::build(
        props.id(),
        title,
        on,
        false,
        Some(
            Rc::new(move |next: bool, window: &mut Window, cx: &mut App| {
                own.update(cx, |own, _| *own = next);
                shown.update(cx, |shown, _| match name.as_ref() {
                    SHOTS => shown.shots = next,
                    ISSUES => shown.issues = next,
                    _ => {}
                });
                window.refresh();
            }) as _,
        ),
    );
    if let Some(glyph) = props.node("glyph") {
        switch = switch.glyph(glyph);
    }
    switch
}

/// Words at a row's end, where the web has a `<span>` or a `<code>` of its own.
fn end_words(words: impl Into<SharedString>, code: bool, ink: gpui_kit::Hsla) -> AnyElement {
    match code {
        true => div()
            .font_family(althar_kit::fonts::Family::Mono.name())
            .text_size(px(12.))
            .child(words.into())
            .into_any_element(),
        false => div()
            .text_size(px(12.5))
            .text_color(ink)
            .child(words.into())
            .into_any_element(),
    }
}

fn chosen(
    id: ElementId,
    title: SharedString,
    value: &str,
    options: Vec<(String, String)>,
) -> AnyElement {
    let options = options
        .into_iter()
        .map(|(value, label)| SelectOption {
            value: value.into(),
            label: label.into(),
            disabled: false,
        })
        .collect();
    Select::new(id, options, Some(value.to_owned().into()))
        .label(title)
        .into_any_element()
}

fn setting_row(props: &Props) -> SettingRow {
    let story = props.story().to_owned();
    let title = props.text("title");
    let t = plans_and_reviews_text();
    let quiet = colour(props.theme().t_2);
    let plain = colour(props.theme().t_1);
    let id: ElementId = (props.id(), "control").into();
    let name = title.clone();
    let mut row = SettingRow::new(props.id(), title, move |_, _, _| {
        let settings = story.starts_with(IN_SETTINGS);
        let projects = story.starts_with(PROJECTS_TASKS);
        match name.as_ref() {
            // DiffersLine's `Narrow`: `<span style={{ fontSize: 12.5 }}>Open a draft PR</span>`
            "When a task is done" if !settings => end_words("Open a draft PR", false, plain),
            "When a task is done" if projects => chosen(
                id,
                name.clone(),
                "draft",
                [
                    ("draft", TaskEnd::DraftPr),
                    ("ready", TaskEnd::ReadyPr),
                    ("none", TaskEnd::PushOnly),
                    ("keep", TaskEnd::KeepHere),
                ]
                .into_iter()
                .map(|(value, end)| (value.to_owned(), task_end_text(end).title.to_string()))
                .collect(),
            ),
            "When a task is done" => end_words(task_end_text(TaskEnd::DraftPr).title, false, quiet),
            "When an account runs out" => {
                end_words("Move to the strongest model with usage left", false, quiet)
            }
            "New tasks start in" => end_words("A worktree", false, quiet),
            "Work toward" => end_words("main", true, plain),
            title if settings && title == t.countdown.title => chosen(
                id,
                name.clone(),
                "25",
                [0., 10., 25., 60.]
                    .into_iter()
                    .map(|one: f64| (one.to_string(), t.countdown.label(one)))
                    .collect(),
            ),
            title if settings && title == t.rounds.title => chosen(
                id,
                name.clone(),
                "3",
                [1., 2., 3., 5.]
                    .into_iter()
                    .map(|one: f64| (one.to_string(), t.rounds.label(one)))
                    .collect(),
            ),
            title if settings && title == t.rounds_out.title => chosen(
                id,
                name.clone(),
                "settled",
                ["settled", "ask"]
                    .into_iter()
                    .map(|one| (one.to_owned(), t.rounds_out.label(one)))
                    .collect(),
            ),
            _ => gpui_kit::Empty.into_any_element(),
        }
    });
    // Words and then the line of the projects that differ: the line is a block of its own under the words.
    let parts = props.nodes("note");
    let under = parts.len() > 1
        && parts
            .iter()
            .any(|part| part.is("src/setup/TaskPreviews/DiffersLine.tsx", "DiffersLine"));
    if under {
        row = row.note(
            parts
                .into_iter()
                .fold(div(), |note, part| match part.text() {
                    Some(words) => note.child(words),
                    None => note.child(part),
                })
                .into_any_element(),
        );
    } else if let Some(note) = super::said(props, "note") {
        row = row.note(note);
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
    registry.component(
        "src/setup/ReviewSeal/ReviewSeal.tsx",
        "ReviewSealGlyph",
        |props, _, cx| {
            let facts = props.get::<SealFacts>("facts").expect("the seal's facts");
            review_seal_glyph(&facts, props.f32("size").unwrap_or(30.), cx).into_any_element()
        },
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
        |props, window, cx| {
            let mut given = props.de::<PullRequestPreviewProps>();
            // `ProjectTasks` draws it from the switches under it.
            if props.story().starts_with(PROJECTS_TASKS) {
                let kept = *project_tasks(window, cx).read(cx);
                given.screenshots = kept.shots;
                given.issues = kept.issues;
            }
            PullRequestPreview::new(props.id(), given).into_any_element()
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

/// A group of `In Settings` after the first on its page: `.group:not(:first-child)`, which a group drawn among a
/// story's own elements doesn't see, so its room and its rule above are given here.
pub(super) fn after_the_first(props: &Props) -> bool {
    props.story().starts_with(IN_SETTINGS)
        && matches!(
            props.text("title").as_ref(),
            "New projects start with" | "Pull requests and issues"
        )
}
