//! `thread/External`: `<WebFetch />`, `<WebReads />`, `<WebSearch />` and `<McpCall />`.

use althar_kit_thread::external::{
    McpCall, McpCallProps, WebFetch, WebFetchProps, WebReads, WebReadsProps, WebSearch,
    WebSearchProps,
};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/thread/External/External.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "WebFetch", web_fetch);
    registry.component(MODULE, "WebReads", web_reads);
    registry.component(MODULE, "WebSearch", web_search);
    registry.component(MODULE, "McpCall", mcp_call);
}

fn web_fetch(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    WebFetch::new(props.id(), props.de::<WebFetchProps>()).into_any_element()
}

fn web_reads(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    WebReads::new(props.id(), props.de::<WebReadsProps>()).into_any_element()
}

fn web_search(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    WebSearch::new(props.id(), props.de::<WebSearchProps>()).into_any_element()
}

fn mcp_call(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    McpCall::new(props.id(), props.de::<McpCallProps>()).into_any_element()
}
