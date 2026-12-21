//! `setup/SettingsNav`: `<SettingsNav label groups value onChange action? />`, and its stories' `Side`, which keeps
//! which section is open.

use althar_kit_setup::{SettingsNav, SettingsNavProps};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window, div, prelude::*, px};
use serde_json::json;

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/setup/SettingsNav/SettingsNav.tsx",
        "SettingsNav",
        settings_nav,
    );
    registry.local(
        "src/setup/SettingsNav/SettingsNav.stories.tsx",
        "Side",
        side,
    );
    registry.story("setup-settingsnav--with-action", with_action);
}

/// `WithAction`: a project's sections, with taking it out of Althar at the foot, in red, apart from them. Its render
/// keeps which section is open and whether the action was taken, which it says under the sections, in a paragraph as
/// a browser draws a bare `<p>` (`margin: 1em 0`).
fn with_action(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let open = window.use_keyed_state((id.clone(), "open"), cx, |_, _| {
        SharedString::from("general")
    });
    let removing = window.use_keyed_state((id.clone(), "removing"), cx, |_, _| false);
    let given: SettingsNavProps = serde_json::from_value(json!({
        "label": "Project settings",
        "groups": [
            [
                { "id": "general", "title": "General", "icon": "gear" },
                { "id": "code", "title": "Code and issues", "icon": "plug", "yours": true },
            ],
            [
                { "id": "rules", "title": "Rules", "icon": "lock" },
                { "id": "running", "title": "Running", "icon": "play" },
            ],
            [{ "id": "notes", "title": "Notes", "icon": "quote" }],
        ],
        "value": open.read(cx).clone(),
        "action": { "title": "Remove from Althar…", "icon": "close", "danger": true },
    }))
    .expect("the project's sections read as SettingsNav's props");
    let asked = *removing.read(cx);
    let em = window.text_style().font_size.to_pixels(window.rem_size());
    div()
        .w(px(248.))
        .child(
            SettingsNav::new(id, given)
                .on_change(move |section, _, cx| {
                    let section = section.clone();
                    open.update(cx, |open, cx| {
                        *open = section;
                        cx.notify();
                    });
                })
                .on_select(move |_, cx| {
                    removing.update(cx, |removing, cx| {
                        *removing = true;
                        cx.notify();
                    });
                }),
        )
        .when(asked, |side| {
            side.child(div().my(em).child("Asked first, in a dialog."))
        })
        .into_any_element()
}

/// `Side`: Althar's sections, as the app groups them (what it works with, its own ways, and about it), 248px wide,
/// keeping which is open: `start` at first, then the one pressed.
fn side(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let start: SharedString = props.str("start").unwrap_or("agents").to_owned().into();
    let open = window.use_keyed_state((id.clone(), "open"), cx, |_, _| start);
    let given: SettingsNavProps = serde_json::from_value(json!({
        "label": "Settings",
        "groups": [
            [
                { "id": "agents", "title": "Agents", "icon": "agents", "yours": props.bool("yours") },
                { "id": "hosts", "title": "Code hosts and trackers", "icon": "plug" },
            ],
            [
                { "id": "mac", "title": "Work on this Mac", "icon": "load" },
                { "id": "reviews", "title": "Reviews and pull requests", "icon": "pr" },
                { "id": "notify", "title": "Notifications", "icon": "bell" },
                { "id": "look", "title": "Appearance", "icon": "image" },
                { "id": "editor", "title": "Editor", "icon": "file" },
            ],
            [{ "id": "about", "title": "About Althar", "icon": "down" }],
        ],
        "value": open.read(cx).clone(),
    }))
    .expect("Side's sections read as SettingsNav's props");
    div()
        .w(px(248.))
        .child(
            SettingsNav::new(id, given).on_change(move |section, _, cx| {
                let section = section.clone();
                open.update(cx, |open, cx| {
                    *open = section;
                    cx.notify();
                });
            }),
        )
        .into_any_element()
}

fn settings_nav(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut nav = SettingsNav::new(props.id(), props.de::<SettingsNavProps>());
    if let Some(on) = props.handler("onChange") {
        nav = nav.on_change(move |id, _, _| on.call(id.to_string()));
    }
    if let Some(on) = props
        .at("action")
        .and_then(|action| action.handler("onSelect"))
    {
        nav = nav.on_select(move |_, _| on.call(()));
    }
    nav.into_any_element()
}
