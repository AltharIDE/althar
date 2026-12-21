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

fn branch_select(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut given = props.de::<BranchSelectProps>();
    // Kept by the story's own component where it holds the branch.
    let held = props.held("value", "onChange", window, cx);
    if let Some(value) = held.as_ref().and_then(|held| held.read(cx).clone()) {
        given.value = value;
    }
    let mut select = BranchSelect::new(props.id(), given);
    if let Some(on) = props.handler("onChange") {
        let held = held.clone();
        select = select.on_change(move |branch, window, cx| {
            on.call([branch.to_string()]);
            if let Some(held) = &held {
                held.update(cx, |held, _| *held = Some(branch.clone()));
                window.refresh();
            }
        });
    }
    if let Some(on) = props.handler("onCreate") {
        select = select.on_create(move |branch, window, cx| {
            on.call([branch.to_string()]);
            // The story's own component takes the branch made as its value.
            if let Some(held) = &held {
                held.update(cx, |held, _| *held = Some(branch.clone()));
                window.refresh();
            }
        });
    }
    if let Some(on) = props.handler("onOpenChange") {
        select = select.on_open_change(move |open, _, _| on.call([open]));
    }
    select.into_any_element()
}
