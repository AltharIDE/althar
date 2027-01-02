//! `setup/SettingsLayout`: `<SettingsLayout side banner? section title lede? action?>{the page}</SettingsLayout>`,
//! and its story's `Page`, a project's settings, which keeps the section open.

use althar_kit::foundations::IconName;
use althar_kit_setup::{
    SettingGroup, SettingList, SettingSwitch, SettingsLayout, SettingsNav, SettingsNavProps,
};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window, div, prelude::*};
use serde_json::json;

use super::{said, setting_parts::heading_level};
use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/setup/SettingsLayout/SettingsLayout.tsx",
        "SettingsLayout",
        settings_layout,
    );
    registry.local(
        "src/setup/SettingsLayout/SettingsLayout.stories.tsx",
        "Page",
        page,
    );
}

fn settings_layout(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut layout = SettingsLayout::new(
        props.id(),
        props.text("section"),
        props.text("title"),
        div().children(props.nodes("side")),
        div().children(props.children()),
    );
    if let Some(banner) = props.node("banner") {
        layout = layout.banner(banner);
    }
    if let Some(lede) = said(props, "lede") {
        layout = layout.lede(lede);
    }
    if let Some(action) = props.node("action") {
        layout = layout.action(action);
    }
    if let Some(level) = props.get::<u8>("headingLevel") {
        layout = layout.heading_level(heading_level(level));
    }
    layout.into_any_element()
}

/// A project's sections, as its settings list them down the side: each by its id, its title, the line on it and its
/// icon.
const SECTIONS: [(&str, &str, &str, IconName); 5] = [
    (
        "general",
        "General",
        "Its name and colour, and how its tasks work.",
        IconName::Gear,
    ),
    (
        "code",
        "Code and issues",
        "Its repositories and where their work goes, and its trackers.",
        IconName::Plug,
    ),
    (
        "rules",
        "Rules",
        "What agents may do without asking, and how a task ends.",
        IconName::Lock,
    ),
    (
        "running",
        "Running",
        "What it runs with no agent, and where its tasks’ work goes.",
        IconName::Play,
    ),
    (
        "notes",
        "Notes",
        "What the coordinator keeps from your conversations.",
        IconName::Quote,
    ),
];

/// `Page`: a project's settings, as tall as the window, the section pressed down the side open on its sheet.
fn page(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let start: SharedString = props.str("start").unwrap_or("general").to_owned().into();
    let open = window.use_keyed_state((id.clone(), "section"), cx, |_, _| start);
    let section = open.read(cx).clone();
    let (_, title, lede, _) = SECTIONS
        .iter()
        .find(|(id, ..)| *id == section.as_ref())
        .copied()
        .unwrap_or(SECTIONS[0]);
    let one = |at: usize| {
        let (id, title, _, icon) = SECTIONS[at];
        json!({ "id": id, "title": title, "icon": icon_name(icon) })
    };
    let given: SettingsNavProps = serde_json::from_value(json!({
        "label": "Project settings",
        "groups": [[one(0), one(1)], [one(2), one(3)], [one(4)]],
        "value": section.clone(),
        "action": { "title": "Remove from Althar…", "icon": "close", "danger": true },
    }))
    .expect("the project's sections read as SettingsNav's props");
    let side = SettingsNav::new((id.clone(), "nav"), given).on_change(move |section, _, cx| {
        let section = section.clone();
        open.update(cx, |open, cx| {
            *open = section;
            cx.notify();
        });
    });
    let body = SettingGroup::new((id.clone(), "tasks"), "How its tasks work")
        .note("For every task in Kestrel, from its next step on.")
        .child(
            SettingList::new()
                .child(
                    SettingSwitch::new(
                        (id.clone(), "conflicts"),
                        "Resolve merge conflicts automatically",
                        true,
                        |_, _, _| {},
                    )
                    .note(
                        "The lead brings main in, fixes the clashing lines and runs the checks again.",
                    ),
                )
                .child(
                    SettingSwitch::new(
                        (id.clone(), "issues"),
                        "Move issues to In Progress",
                        false,
                        |_, _, _| {},
                    )
                    .note("As a task starts from one."),
                ),
        );
    div()
        .h(window.viewport_size().height)
        .child(SettingsLayout::new(id, section, title, side, body).lede(lede))
        .into_any_element()
}

/// An icon's name as a story's JSON says it.
fn icon_name(icon: IconName) -> &'static str {
    match icon {
        IconName::Gear => "gear",
        IconName::Plug => "plug",
        IconName::Lock => "lock",
        IconName::Play => "play",
        _ => "quote",
    }
}
