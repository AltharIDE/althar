//! `thread/McpAct`: `<McpAct server brand? did words? link? open?>` and `<McpServer name brand?>`, which sits in a
//! row's trailing note.

use althar_kit::{css::El, foundations::Brand};
use althar_kit_thread::{
    mcp_act::{McpAct, McpServer},
    part::IntoEl as _,
};
use gpui_kit::{App, IntoElement, Window};

use crate::tree::{Props, Registry};

const MCP_ACT: &str = "src/thread/McpAct/McpAct.tsx";

pub fn register(registry: &mut Registry) {
    registry.inline(MCP_ACT, "McpServer");
    registry.component(MCP_ACT, "McpAct", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
    registry.component(MCP_ACT, "McpServer", |props, window, cx| {
        let mut server = McpServer::new(props.text("name"));
        if let Some(brand) = props.get::<Brand>("brand") {
            server = server.brand(brand);
        }
        server.into_el(window, cx).into_any_element()
    });
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let mut act = McpAct::new(props.id(), props.text("server"), props.text("did"));
    if let Some(brand) = props.get::<Brand>("brand") {
        act = act.brand(brand);
    }
    if let Some(words) = props.str("words") {
        act = act.words(words.to_owned());
    }
    if let Some(link) = props.str("link") {
        act = act.link(link.to_owned());
    }
    if let Some(open) = props.str("open") {
        act = act.open(open.to_owned());
    }
    act.into_el(window, cx)
}
