//! `setup/EdgeMini`: `<EdgeMini spot scale? />`.

use althar_kit_setup::edge_mini::{EdgeMini, EdgeMiniProps};
use gpui_kit::IntoElement;

use crate::tree::Registry;

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/setup/EdgeMini/EdgeMini.tsx",
        "EdgeMini",
        |props, _, _| {
            let given = props.de::<EdgeMiniProps>();
            EdgeMini::new(given.spot).props(given).into_any_element()
        },
    );
}
