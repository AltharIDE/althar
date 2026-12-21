//! `outputs/ChangeSet/MergeNeeds`: `<MergeNeeds needs host target? checks? went? actions? />`.

use althar_kit_outputs::{MergeNeeds, MergeNeedsProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/outputs/ChangeSet/MergeNeeds.tsx",
        "MergeNeeds",
        merge_needs,
    );
}

fn merge_needs(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut needs = MergeNeeds::new(props.id(), props.de::<MergeNeedsProps>());
    if let Some(actions) = props.at("actions")
        && let Some(entries) = actions.value().entries()
    {
        for (kind, _) in entries.iter() {
            if let Some(action) = actions.node(kind) {
                needs = needs.action(kind.to_string(), action);
            }
        }
    }
    needs.into_any_element()
}
