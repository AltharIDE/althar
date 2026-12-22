//! `setup/AgentInstall`: `<AgentInstall name brand? size? pinned? state? checking? noBuild? onInstall? onHelp? onCheck? />`,
//! and its stories' `Downloading`, which starts the download when it is pressed.

use althar_kit_setup::{AgentInstall, AgentInstallProps, AgentInstallState};
use gpui_kit::{AnyElement, App, IntoElement, Window};
use serde_json::json;

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/setup/AgentInstall/AgentInstall.tsx",
        "AgentInstall",
        agent_install,
    );
    registry.local(
        "src/setup/AgentInstall/AgentInstall.stories.tsx",
        "Downloading",
        downloading,
    );
}

fn agent_install(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut install = AgentInstall::new(props.id(), props.de::<AgentInstallProps>());
    if let Some(on) = props.handler("onInstall") {
        install = install.on_install(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onHelp") {
        install = install.on_help(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onCheck") {
        install = install.on_check(move |_, _| on.call(()));
    }
    install.into_any_element()
}

/// `Downloading`: OpenCode, 45 MB, idle until its download is pressed, then installing.
fn downloading(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let started = window.use_keyed_state((id.clone(), "started"), cx, |_, _| false);
    let state = if *started.read(cx) {
        AgentInstallState::Installing
    } else {
        AgentInstallState::Idle
    };
    let given: AgentInstallProps = serde_json::from_value(json!({
        "name": "OpenCode", "brand": "opencode", "size": "45 MB",
    }))
    .expect("OpenCode's props read as AgentInstall's");
    let heard = props.module_mock("onInstall");
    AgentInstall::new(id, AgentInstallProps { state, ..given })
        .on_install(move |_, cx| {
            heard.call(());
            started.update(cx, |started, cx| {
                *started = true;
                cx.notify();
            })
        })
        .on_help(|_, _| {})
        .into_any_element()
}
