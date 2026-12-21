//! `chrome/ProjectTabs`: `<ProjectTabs tabs current onSelect … start? end? />`; the stories' own `Window` is drawn from
//! its first render, which is a ProjectTabs.

use althar_kit::{
    foundations::IconName,
    primitives::{IconButton, IconButtonSize},
};
use althar_kit_chrome::{
    load_meter::{LoadMeter, LoadMeterProps},
    offline::Offline,
    plan_gauge::{PlanGauge, PlanGaugeProps},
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
    // `end={<>…</>}`: each node is an item of the bar's end, a gap from the next.
    for end in props.nodes("end") {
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

/// What the story's `Window` keeps in state.
#[derive(Clone)]
struct Kept {
    open: Vec<ProjectTab>,
    current: Option<SharedString>,
    /// None, open, or the tab with the window.
    settings: Option<bool>,
    althar: Option<(bool, bool)>,
}

/// The story's own `Window({ initial?, current = 'kestrel', withSettings, offline, notices, withAlthar, …props })`: the
/// bar at the top of a window, with what the app keeps at its end.
fn window_of_stories(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let all = all();
    let mut bar: ProjectTabsProps = props.de();
    if props.raw("lights").is_none() {
        bar.lights = Lights::Drawn;
    }
    if props.raw("current").is_none() {
        bar.current = Some(SharedString::from("kestrel"));
    }
    let initial = Kept {
        open: props
            .get("initial")
            .unwrap_or_else(|| all.iter().take(3).cloned().collect()),
        current: bar.current.clone(),
        settings: props.bool("withSettings").then_some(true),
        althar: props.bool("withAlthar").then_some((false, true)),
    };
    let kept = window.use_keyed_state((id.clone(), "window"), cx, move |_, _| initial);
    let now = kept.read(cx).clone();
    bar.current = now.current.clone();
    bar.yours = all.iter().map(|project| project.yours).sum();
    bar.others = all
        .iter()
        .filter(|project| !now.open.iter().any(|tab| tab.id == project.id))
        .cloned()
        .collect();
    bar.tabs = now.open.clone();
    bar.settings = now.settings.map(|current| SettingsTab { current });
    bar.althar = now
        .althar
        .map(|(current, news)| AltharTab { current, news });
    let change = {
        let kept = kept.clone();
        move |edit: Box<dyn Fn(&mut Kept)>| {
            let kept = kept.clone();
            move |window: &mut Window, cx: &mut App| {
                kept.update(cx, |state, _| edit(state));
                window.refresh();
            }
        }
    };
    let all_for_open = all.clone();
    let select = {
        let kept = kept.clone();
        move |tab: Option<SharedString>, window: &mut Window, cx: &mut App| {
            kept.update(cx, |state, _| {
                state.current = tab;
                if state.settings == Some(true) {
                    state.settings = Some(false);
                }
                if matches!(state.althar, Some((true, _))) {
                    state.althar = state.althar.map(|(_, news)| (false, news));
                }
            });
            window.refresh();
        }
    };
    let close = {
        let kept = kept.clone();
        move |tab: SharedString, window: &mut Window, cx: &mut App| {
            kept.update(cx, |state, _| {
                let at = state.open.iter().position(|one| one.id == tab);
                state.open.retain(|one| one.id != tab);
                if state.current.as_ref() == Some(&tab) {
                    let next = at.map(|at| at.min(state.open.len().saturating_sub(1)));
                    state.current = next
                        .and_then(|at| state.open.get(at))
                        .map(|one| one.id.clone());
                }
            });
            window.refresh();
        }
    };
    let open = {
        let kept = kept.clone();
        move |tab: SharedString, window: &mut Window, cx: &mut App| {
            if let Some(project) = all_for_open.iter().find(|one| one.id == tab) {
                kept.update(cx, |state, _| {
                    state.open.push(project.clone());
                    state.current = Some(tab.clone());
                });
                window.refresh();
            }
        }
    };
    // `onReorder`: the tab stands before the one named, or last.
    let reorder = {
        let kept = kept.clone();
        move |tab: SharedString, before: Option<SharedString>, window: &mut Window, cx: &mut App| {
            kept.update(cx, |state, _| {
                let Some(from) = state.open.iter().position(|one| one.id == tab) else {
                    return;
                };
                let moved = state.open.remove(from);
                let at = before
                    .and_then(|before| state.open.iter().position(|one| one.id == before))
                    .unwrap_or(state.open.len());
                state.open.insert(at, moved);
            });
            window.refresh();
        }
    };
    let mut tabs = ProjectTabs::new(id.clone(), bar.clone())
        .on_select(select)
        .on_close(close)
        .on_open(open)
        .on_reorder(reorder);
    tabs = match props.handler("onNewProject") {
        Some(on) => tabs.on_new_project(move |_, _| on.call(())),
        None => tabs.on_new_project(|_, _| {}),
    };
    if bar.settings.is_some() {
        tabs = tabs
            .on_select_settings(change(Box::new(|state| state.settings = Some(true))))
            .on_close_settings(change(Box::new(|state| state.settings = None)));
    }
    if bar.althar.is_some() {
        tabs = tabs
            .on_select_althar(change(Box::new(|state| state.althar = Some((true, false)))))
            .on_close_althar(change(Box::new(|state| state.althar = None)));
    }
    if let Some(on) = props.handler("onCloseHome") {
        tabs = tabs.on_close_home(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onOpenHome") {
        tabs = tabs.on_open_home(move |_, _| on.call(()));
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
    // `<PlanGauge agents={[CLAUDE_PLENTY, CODEX_PLENTY]} />`.
    let plan: serde_json::Value =
        serde_json::from_str(include_str!("../../../data/fixtures/home/plan.json"))
            .expect("the plan fixtures");
    let gauge: PlanGaugeProps = serde_json::from_value(serde_json::json!({
        "agents": [plan["CLAUDE_PLENTY"], plan["CODEX_PLENTY"]],
    }))
    .expect("the gauge");
    tabs = tabs.end(PlanGauge::new((id.clone(), "plan"), gauge));
    if props.bool("offline") || notices {
        tabs = tabs.end(Offline::new((id.clone(), "offline")));
    }
    if notices {
        let ends: SignInEndsProps = serde_json::from_value(
            serde_json::json!({ "whose": "Claude Code (work)", "when": "Mon 14:00" }),
        )
        .expect("the sign-in");
        tabs = tabs
            .end(UpdateReady::new((id.clone(), "update"), "0.1.1").on_restart(|_, _| {}))
            .end(
                SignInEnds::new((id.clone(), "sign-in"), "")
                    .props(ends)
                    .on_sign_in(|_, _| {})
                    .on_dismiss(|_, _| {}),
            );
    }
    tabs.end(IconButton::new((id, "gear"), IconName::Gear, "Settings").size(IconButtonSize::Small))
        .into_any_element()
}
