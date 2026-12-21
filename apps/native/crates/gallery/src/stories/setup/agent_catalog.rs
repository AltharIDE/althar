//! `setup/AgentCatalog`: `<AgentCatalog items connections onRefresh onSave onCheck onRemove onGuide />`.

use althar_kit_setup::{AgentCatalog, AgentCatalogProps};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, Window};

use super::setting_parts::heading_level;
use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/setup/AgentCatalog/AgentCatalog.tsx",
        "AgentCatalog",
        agent_catalog,
    );
}

fn agent_catalog(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut catalog = AgentCatalog::new(props.id(), props.de::<AgentCatalogProps>());
    if let Some(level) = props.get::<u8>("headingLevel") {
        catalog = catalog.heading_level(heading_level(level));
    }
    if let Some(heard) = props.handler("onRefresh") {
        catalog = catalog.on_refresh(move |_, _| heard.call(()));
    }
    if let Some(heard) = props.handler("onSave") {
        // The web hands on what closes the form, too: a function, which a call's record can't hold.
        catalog = catalog.on_save(move |draft, _, _, _| heard.call((draft.clone(),)));
    }
    if let Some(heard) = props.handler("onCheck") {
        catalog = catalog.on_check(move |id, _, _| heard.call(id.to_owned()));
    }
    if let Some(heard) = props.handler("onRemove") {
        catalog = catalog.on_remove(move |id, _, _| heard.call(id.to_owned()));
    }
    if let Some(heard) = props.handler("onGuide") {
        catalog = catalog.on_guide(move |url, _, _| heard.call(url.to_owned()));
    }
    catalog.children(props.children()).into_any_element()
}
