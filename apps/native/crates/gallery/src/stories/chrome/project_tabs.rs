//! `chrome/ProjectTabs`: `<ProjectTabs tabs current onSelect … start? end? />`; the stories' own `Window` is drawn from
//! its first render, which is a ProjectTabs.

use althar_kit::{
    foundations::IconName,
    primitives::{IconButton, IconButtonSize},
};
use althar_kit_chrome::{
    load_meter::{LoadMeter, LoadMeterProps},
    offline::Offline,
    project_tabs::{AltharTab, ProjectTab, ProjectTabs, ProjectTabsProps, SettingsTab},
    sign_in_ends::{SignInEnds, SignInEndsProps},
    title_bar::Lights,
    update_ready::UpdateReady,
};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/chrome/ProjectTabs/ProjectTabs.tsx",
        "ProjectTabs",
        project_tabs,
    );
    registry.local(
        "src/chrome/ProjectTabs/ProjectTabs.stories.tsx",
        "Window",
        window_of_stories,
    );
    // TEMP: stands in for PlanGauge (another port's) until it lands.
    registry.component("src/chrome/PlanGauge/PlanGauge.tsx", "PlanGauge", |_, _, _| {
        gpui_kit::div().into_any_element()
    });
}

fn project_tabs(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut tabs = ProjectTabs::new(props.id(), props.de::<ProjectTabsProps>());
    if let Some(on) = props.handler("onSelect") {
        tabs = tabs.on_select(move |tab, _, _| on.call([tab]));
    }
    if let Some(on) = props.handler("onPreview") {
        tabs = tabs.on_preview(move |tab, _, _| on.call([tab]));
    }
    if let Some(on) = props.handler("onClose") {
        tabs = tabs.on_close(move |tab, _, _| on.call([tab]));
    }
    if let Some(on) = props.handler("onReorder") {
        tabs = tabs.on_reorder(move |tab, before, _, _| on.call((tab, before)));
    }
    if let Some(on) = props.handler("onCloseHome") {
        tabs = tabs.on_close_home(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onOpenHome") {
        tabs = tabs.on_open_home(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onOpen") {
        tabs = tabs.on_open(move |tab, _, _| on.call([tab]));
    }
    if let Some(on) = props.handler("onNewProject") {
        tabs = tabs.on_new_project(move |_, _| on.call(()));
    }
    if let Some(on) = props.at("settings").and_then(|s| s.handler("onSelect")) {
        tabs = tabs.on_select_settings(move |_, _| on.call(()));
    }
    if let Some(on) = props.at("settings").and_then(|s| s.handler("onClose")) {
        tabs = tabs.on_close_settings(move |_, _| on.call(()));
    }
    if let Some(on) = props.at("althar").and_then(|s| s.handler("onSelect")) {
        tabs = tabs.on_select_althar(move |_, _| on.call(()));
    }
    if let Some(on) = props.at("althar").and_then(|s| s.handler("onClose")) {
        tabs = tabs.on_close_althar(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onCloseWindow") {
        tabs = tabs.on_close_window(move |_, _, _| on.call(()));
    }
    if let Some(on) = props.handler("onMinimize") {
        tabs = tabs.on_minimize(move |_, _, _| on.call(()));
    }
    if let Some(on) = props.handler("onToggleMaximize") {
        tabs = tabs.on_toggle_maximize(move |_, _, _| on.call(()));
    }
    for page in props.list("pages") {
        let _ = page;
    }
    if let Some(start) = props.node("start") {
        tabs = tabs.start(start);
    }
    if let Some(end) = props.node("end") {
        tabs = tabs.end(end);
    }
    tabs.into_any_element()
}

/// The projects on this Mac (`fixtures/world/marks.ts`), with how many calls wait in each (the story's `YOURS`).
fn all() -> Vec<ProjectTab> {
    let file: serde_json::Value =
        serde_json::from_str(include_str!("../../../data/fixtures/world/marks.json"))
            .expect("the marks fixtures");
    file["MARKED"]
        .as_array()
        .expect("MARKED")
        .iter()
        .map(|project| {
            let id = project["id"].as_str().expect("an id");
            serde_json::from_value(serde_json::json!({
                "id": id,
                "name": project["name"],
                "seed": id,
                "ink": project["ink"],
                "running": project["running"],
                "yours": match id { "kestrel" => 2, "tessera" => 1, _ => 0 },
            }))
            .expect("a project")
        })
        .collect()
}

/// The story's own `Window({ initial?, current = 'kestrel', withSettings, offline, notices, withAlthar, …props })`: the
/// bar at the top of a window, with what the app keeps at its end.
fn window_of_stories(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let id = props.id();
    let all = all();
    let open: Vec<ProjectTab> = props
        .get("initial")
        .unwrap_or_else(|| all.iter().take(3).cloned().collect());
    let mut bar: ProjectTabsProps = props.de();
    if props.raw("lights").is_none() {
        bar.lights = Lights::Drawn;
    }
    if props.raw("current").is_none() {
        bar.current = Some(SharedString::from("kestrel"));
    }
    bar.yours = all.iter().map(|project| project.yours).sum();
    bar.others = all
        .iter()
        .filter(|project| !open.iter().any(|tab| tab.id == project.id))
        .cloned()
        .collect();
    bar.tabs = open;
    if props.bool("withSettings") {
        bar.settings = Some(SettingsTab { current: true });
    }
    if props.bool("withAlthar") {
        bar.althar = Some(AltharTab {
            current: false,
            news: true,
        });
    }
    let mut tabs = ProjectTabs::new(id.clone(), bar.clone())
        .on_select(|_, _, _| {})
        .on_close(|_, _, _| {})
        .on_open(|_, _, _| {})
        .on_reorder(|_, _, _, _| {})
        .on_new_project(|_, _| {});
    if let Some(on) = props.handler("onCloseHome") {
        tabs = tabs.on_close_home(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onOpenHome") {
        tabs = tabs.on_open_home(move |_, _| on.call(()));
    }
    if bar.settings.is_some() {
        tabs = tabs
            .on_select_settings(|_, _| {})
            .on_close_settings(|_, _| {});
    }
    if bar.althar.is_some() {
        tabs = tabs.on_select_althar(|_, _| {}).on_close_althar(|_, _| {});
    }
    if let Some(start) = props.node("start") {
        tabs = tabs.start(start);
    }
    let load: serde_json::Value =
        serde_json::from_str(include_str!("../../../data/fixtures/home/load.json"))
            .expect("the load fixtures");
    let meter: LoadMeterProps = serde_json::from_value(
        serde_json::json!({ "load": load["LOAD_BUSY"], "slots": load["LOAD_SLOTS"] }),
    )
    .expect("the meter");
    let notices = props.bool("notices");
    tabs = tabs.end(LoadMeter::from_props((id.clone(), "load"), meter));
    if props.bool("offline") || notices {
        tabs = tabs.end(Offline::new((id.clone(), "offline")));
    }
    if notices {
        let ends: SignInEndsProps = serde_json::from_value(
            serde_json::json!({ "whose": "Claude Code (work)", "when": "Mon 14:00" }),
        )
        .expect("the sign-in");
        tabs = tabs
            .end(UpdateReady::new((id.clone(), "update"), "0.1.1"))
            .end(SignInEnds::new((id.clone(), "sign-in"), "").props(ends));
    }
    tabs.end(IconButton::new((id, "gear"), IconName::Gear, "Settings").size(IconButtonSize::Small))
        .into_any_element()
}
