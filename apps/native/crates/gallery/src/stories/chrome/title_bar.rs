//! `chrome/TitleBar`: `<TitleBar lights? window? controls? end?>children</TitleBar>`, and the stories' own
//! `ProjectBar`, a project window's bar put together as the app does.

use std::rc::Rc;

use althar_kit::foundations::{IconName, Room};
use althar_kit_chrome::{
    chrome_button::ChromeButton,
    project_switcher::{ProjectSummary, ProjectSwitcher, ProjectSwitcherProps},
    room_switch::RoomSwitch,
    title_bar::{Lights, OnWindow, TitleBar, TitleBarProps, TitleBarRule, TitleBarWindow},
    window_buttons::WindowControls,
    work_status::{WorkStatus, WorkStatusProps},
};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/chrome/TitleBar/TitleBar.tsx", "TitleBar", title_bar);
    registry.component(
        "src/chrome/TitleBar/TitleBar.tsx",
        "TitleBarRule",
        |_, _, _| TitleBarRule.into_any_element(),
    );
    registry.inline("src/chrome/TitleBar/TitleBar.tsx", "TitleBarRule");
    registry.local(
        "src/chrome/TitleBar/TitleBar.stories.tsx",
        "ProjectBar",
        project_bar,
    );
}

/// What a story's `window={{ onClose: fn(), … }}` gives: each handler records its call.
fn window_of(props: &Props) -> Option<TitleBarWindow> {
    let window = props.at("window")?;
    let recorded = |name: &str| -> OnWindow {
        let handler = window.handler(name);
        Rc::new(move |_, _| {
            if let Some(handler) = &handler {
                handler.call(());
            }
        })
    };
    Some(TitleBarWindow {
        on_close: recorded("onClose"),
        on_minimize: recorded("onMinimize"),
        on_toggle_maximize: recorded("onToggleMaximize"),
        maximized: window.get("maximized"),
    })
}

fn title_bar(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut bar = TitleBar::new(
        props.id(),
        TitleBarProps {
            lights: props.get("lights").unwrap_or_default(),
            controls: props.get("controls"),
        },
    );
    if let Some(window) = window_of(props) {
        bar = bar.window(window);
    }
    for child in props.children() {
        bar = bar.child(child);
    }
    // `end={<>…</>}`: each node is an item of the bar's end, a gap from the next.
    for end in props.nodes("end") {
        bar = bar.end(end);
    }
    bar.into_any_element()
}

/// The fixtures the story reads: `home/chrome#/KESTREL` and `#/PROJECTS`.
fn fixtures() -> (ProjectSummary, Vec<ProjectSummary>) {
    let file: serde_json::Value =
        serde_json::from_str(include_str!("../../../data/fixtures/home/chrome.json"))
            .expect("the chrome fixtures");
    let projects = serde_json::from_value::<Vec<serde_json::Value>>(file["PROJECTS"].clone())
        .expect("PROJECTS");
    let read = |value: serde_json::Value| -> ProjectSummary {
        serde_json::from_value(value).expect("a project")
    };
    let kestrel = read(file["KESTREL"].clone());
    (
        kestrel,
        projects
            .into_iter()
            .map(|project| {
                // An entry that is a reference to a fixture (`$fixture`) is the Kestrel one.
                if project.get("$fixture").is_some() {
                    read(file["KESTREL"].clone())
                } else {
                    read(project)
                }
            })
            .collect(),
    )
}

/// `ProjectBar({ compact, lights, controls })`: the project, the views, the work's status, and the panels.
fn project_bar(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let (kestrel, projects) = fixtures();
    let id = props.id();
    let compact = props.bool("compact");
    let mut bar = TitleBar::new(
        id.clone(),
        TitleBarProps {
            lights: props.get("lights").unwrap_or(Lights::Drawn),
            controls: props.get::<WindowControls>("controls"),
        },
    )
    .window(TitleBarWindow {
        on_close: Rc::new(|_, _| {}),
        on_minimize: Rc::new(|_, _| {}),
        on_toggle_maximize: Rc::new(|_, _| {}),
        maximized: None,
    });
    bar = bar
        .end(
            WorkStatus::new(
                (id.clone(), "status"),
                WorkStatusProps {
                    running: 5,
                    yours: 4,
                    ..WorkStatusProps::default()
                },
            )
            .on_yours(|_, _| {}),
        )
        .end(TitleBarRule)
        .end(
            ChromeButton::new((id.clone(), "knowledge"), IconName::Knowledge, "Knowledge")
                .compact(compact)
                .expanded(false)
                .kbd("k"),
        )
        .end(
            ChromeButton::new((id.clone(), "artifacts"), IconName::Artifact, "Artifacts")
                .compact(compact)
                .expanded(false)
                .kbd("a"),
        );
    bar.child(
        ProjectSwitcher::new(
            (id.clone(), "projects"),
            ProjectSwitcherProps {
                current: kestrel,
                projects,
                ..ProjectSwitcherProps::default()
            },
        )
        .on_pick(|_, _, _| {})
        .on_rename(|_, _, _| {})
        .on_new(|_, _| {}),
    )
    .child(RoomSwitch::new((id, "rooms"), Room::Board).news(true))
    .into_any_element()
}
