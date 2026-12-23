//! `chrome/TaskHeader`: `<TaskHeader title status state? why? steps? took? elapsed? faces? face? onFace? waits? beside?
//! parts? actions? />`.

use althar_kit_chrome::{
    back_crumb::{BackCrumb, BackCrumbProps},
    chrome_button::{ChromeButton, ChromeButtonProps},
    task_header::{HeaderWaits, TaskHeader, TaskHeaderProps},
    task_menu::{TaskMenu, TaskMenuHandlers, TaskMenuProps},
    title_bar::{Lights, TitleBar, TitleBarProps},
};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use super::task_waits::{waited_by, waits_for};
use crate::{
    stories::Value,
    tree::{Props, Registry},
};

const TASK_HEADER: &str = "src/chrome/TaskHeader/TaskHeader.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(TASK_HEADER, "TaskHeader", task_header);
    registry.local(
        "src/chrome/TaskHeader/TaskHeader.stories.tsx",
        "Header",
        header,
    );
}

fn task_header(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    header_of(props, window, cx).into_any_element()
}

/// The stories' `BASE`: Reviewing, its plan's second step under way.
fn base() -> serde_json::Value {
    let step = |label: &str, state: &str, who: &str| serde_json::json!({ "label": label, "state": state, "who": who });
    serde_json::json!({
        "title": "Repair token refresh on privilege change",
        "status": "running",
        "state": "Reviewing",
        "steps": [step("Implement", "done", "Claude Opus 5"), step("Review", "now", "GPT-5.2 Codex")],
        "took": "6m",
        "elapsed": "2h 14m",
        "faces": [
            { "value": "talk", "label": "Conversation", "kbd": "c" },
            { "value": "out", "label": "Outputs", "kbd": "o" },
        ],
        "face": "talk",
    })
}

/// The stories' own `Header`: the header in the window's bar, after the way back and the title, its faces switching,
/// and Graph and the task's menu at its end.
fn header(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    // The story's props over `BASE`, as `{...BASE, ...props}`.
    let mut entries: Vec<(std::rc::Rc<str>, Value)> =
        match serde_json::from_value::<Value>(base()).ok() {
            Some(Value::Object(base)) => base.to_vec(),
            _ => Vec::new(),
        };
    for (key, value) in props.value().entries().unwrap_or_default() {
        match entries.iter_mut().find(|(at, _)| at == key) {
            Some(entry) => entry.1 = value.clone(),
            None => entries.push((key.clone(), value.clone())),
        }
    }
    // What the story takes away (`took: undefined`) the export never names, and `BASE` would give back.
    entries.retain(|(key, _)| !props.takes_away(TASK_HEADER, key));
    let read = |entries: &[(std::rc::Rc<str>, Value)], key: &str| {
        entries
            .iter()
            .find(|(at, _)| &**at == key)
            .and_then(|(_, value)| value.str().map(str::to_owned))
    };
    let id = props.id();
    let first = read(&entries, "face").unwrap_or_else(|| "talk".into());
    let face = window.use_keyed_state((id.clone(), "face"), cx, |_, _| first);
    let chosen = face.read(cx).clone();
    match entries.iter_mut().find(|(at, _)| &**at == "face") {
        Some(entry) => entry.1 = Value::from(chosen.as_str()),
        None => entries.push(("face".into(), Value::from(chosen.as_str()))),
    }
    let graph = window.use_keyed_state((id.clone(), "graph"), cx, |_, _| false);
    let status = read(&entries, "status").unwrap_or_else(|| "running".into());
    let title = read(&entries, "title").unwrap_or_default();
    let merged = Value::object(entries);
    let merged = Props::new(&merged, props.scope().clone());

    let nothing = || -> Option<althar_kit_chrome::OnPress> {
        Some(std::rc::Rc::new(|_: &mut Window, _: &mut App| {}))
    };
    let mut on = TaskMenuHandlers::default();
    match status.as_str() {
        "stopped" => (on.on_resume, on.on_abandon) = (nothing(), nothing()),
        "done" => on.on_reopen = nothing(),
        _ => (on.on_stop, on.on_abandon) = (nothing(), nothing()),
    }
    let shown = *graph.read(cx);
    let header = header_of(&merged, window, cx)
        .on_face({
            let face = face.clone();
            move |chosen, _, cx| face.update(cx, |face, _| *face = chosen.to_string())
        })
        .action(
            ChromeButton::from_props(
                (id.clone(), "graph"),
                serde_json::from_value::<ChromeButtonProps>(serde_json::json!({
                    "icon": "branch", "label": "Graph", "kbd": "g", "expanded": shown,
                }))
                .unwrap(),
            )
            .on_click(move |_, _, cx| graph.update(cx, |graph, _| *graph = !*graph)),
        )
        .action(TaskMenu::new((id.clone(), "menu"), TaskMenuProps::default()).handlers(on));
    TitleBar::new(
        (id.clone(), "bar"),
        TitleBarProps {
            lights: Lights::None,
            ..TitleBarProps::default()
        },
    )
    .end(header)
    .child(
        BackCrumb::new((id, "back"), "kestrel", |_, _| {}).props(BackCrumbProps {
            to: "kestrel".into(),
            kbd: Some("esc".into()),
            title: Some(title.into()),
            title_level: Some(1),
            ..BackCrumbProps::default()
        }),
    )
    .into_any_element()
}

fn header_of(props: &Props, _: &mut Window, _: &mut App) -> TaskHeader {
    let mut header = TaskHeader::new(
        props.id(),
        props.text("title"),
        althar_kit::foundations::TaskStatus::Running,
    )
    .props(props.de::<TaskHeaderProps>());
    if let Some(waits) = props.at("waits") {
        let start = waits.handler("onStartNow");
        header = header.waits(HeaderWaits {
            waits_for: waits_for(&waits),
            waited_by: waited_by(&waits),
            on_start_now: start.map(|on| {
                std::rc::Rc::new(move |_: &mut Window, _: &mut App| on.call(()))
                    as althar_kit_chrome::OnPress
            }),
        });
    }
    if let Some(on) = props.handler("onFace") {
        header = header.on_face(move |face, _, _| on.call([face.to_string()]));
    }
    if let Some(beside) = props.node("beside") {
        header = header.beside(beside);
    }
    if let Some(parts) = props.node("parts") {
        header = header.parts(parts);
    }
    for action in props.nodes("actions") {
        header = header.action(action);
    }
    header
}
