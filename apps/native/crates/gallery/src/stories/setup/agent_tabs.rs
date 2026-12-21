//! `setup/AgentTabs`: `<AgentTabs value onValueChange>` round an `<AgentTabList>` and an `<AgentTabPanel>`.
//!
//! The stories' own `Agents` and `InSettingsPage` keep which agent is chosen and which are off round the Control
//! Center's `ControlDetail`, `Accounts`, `ModelSwitches` and `AgentInstall`: they are drawn once those have builders.

use althar_kit::primitives::HeadingLevel;
use althar_kit_setup::{AgentTab, AgentTabList, AgentTabPanel, AgentTabs};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};
use serde::Deserialize;

use crate::tree::{Props, Registry};

const MODULE: &str = "src/setup/AgentTabs/AgentTabs.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "AgentTabs", agent_tabs);
    registry.component(MODULE, "AgentTabList", agent_tab_list);
    registry.component(MODULE, "AgentTabPanel", agent_tab_panel);
}

fn agent_tabs(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut tabs = AgentTabs::new(props.text("value"), props.children());
    if let Some(on) = props.handler("onValueChange") {
        tabs = tabs.on_value_change(move |id, _, _| on.call(id.to_string()));
    }
    tabs.into_any_element()
}

#[derive(Deserialize)]
struct ListProps {
    label: SharedString,
    agents: Vec<AgentTab>,
}

fn agent_tab_list(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let ListProps { label, agents } = props.de();
    AgentTabList::new(props.id(), label, agents).into_any_element()
}

fn agent_tab_panel(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let agent: AgentTab = props
        .get("agent")
        .expect("an AgentTabPanel is given its agent");
    let mut panel = AgentTabPanel::new(props.id(), agent, props.children());
    if let Some(aside) = props.node("aside") {
        panel = panel.aside(aside);
    }
    if let Some(level) = props.get::<u8>("headingLevel") {
        panel = panel.heading_level(match level {
            1 => HeadingLevel::H1,
            2 => HeadingLevel::H2,
            3 => HeadingLevel::H3,
            4 => HeadingLevel::H4,
            5 => HeadingLevel::H5,
            _ => HeadingLevel::H6,
        });
    }
    if let Some(on) = props.handler("onUse") {
        panel = panel.on_use(move |on_off, _, _| on.call(on_off));
    }
    panel.into_any_element()
}
