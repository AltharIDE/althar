//! `setup/RepositoryMap`: `<RepositoryMap repositories hosts reading? onOpen? onConnect? focused? />`.

use althar_kit_setup::repository_map::{RepositoryMap, RepositoryMapProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/setup/RepositoryMap/RepositoryMap.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "RepositoryMap", repository_map);
}

fn repository_map(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut map = RepositoryMap::new(props.id(), props.de::<RepositoryMapProps>());
    if let Some(on_open) = props.handler("onOpen") {
        map = map.on_open(move |id, _, _| on_open.call(id.to_string()));
    }
    if let Some(on_connect) = props.handler("onConnect") {
        map = map.on_connect(move |host, _, _| on_connect.call(host.to_string()));
    }
    map.into_any_element()
}
