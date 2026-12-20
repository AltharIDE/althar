//! `primitives/BranchSelect`: `<BranchSelect label value branches defaultBranch? from? variant? note? disabled?
//! defaultOpen? onChange onCreate?>`.

use althar_kit::primitives::{BranchSelect, BranchSelectProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/primitives/BranchSelect/BranchSelect.tsx",
        "BranchSelect",
        branch_select,
    );
}

fn branch_select(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut select = BranchSelect::new(props.id(), props.de::<BranchSelectProps>());
    if let Some(on) = props.handler("onChange") {
        select = select.on_change(move |branch, _, _| on.call([branch.to_string()]));
    }
    if let Some(on) = props.handler("onCreate") {
        select = select.on_create(move |branch, _, _| on.call([branch.to_string()]));
    }
    if let Some(on) = props.handler("onOpenChange") {
        select = select.on_open_change(move |open, _, _| on.call([open]));
    }
    select.into_any_element()
}
