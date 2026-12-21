//! `thread/SubAgents`: `<SubAgents list open? defaultOpen?>`.

use althar_kit::{css::El, foundations::vocabulary::ToolState, primitives::ModelInfo};
use althar_kit_thread::{
    part::IntoEl as _,
    sub_agents::{SubAgent, SubAgents},
};
use gpui_kit::{App, IntoElement, SharedString, Window};

use super::flow::held;
use crate::tree::{Props, Registry};

const SUB: &str = "src/thread/SubAgents/SubAgents.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(SUB, "SubAgents", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let list = props
        .list("list")
        .into_iter()
        .map(|agent| SubAgent {
            id: agent.text("id").into(),
            label: agent.text("label").into(),
            model: agent.get::<ModelInfo>("model"),
            state: agent.get::<ToolState>("state").unwrap_or(ToolState::Done),
            meta: agent.text("meta").into(),
            calls: held(agent.nodes("calls"), window, cx),
        })
        .collect();
    let mut agents = SubAgents::new(props.id(), list).default_open(
        props
            .str("defaultOpen")
            .map(|id| SharedString::from(id.to_owned())),
    );
    if let Some(open) = props.str("open") {
        agents = agents.open(Some(SharedString::from(open.to_owned())));
    }
    agents.into_el(window, cx)
}
