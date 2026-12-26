//! `outputs/NoOutputs`: `<NoOutputs title note? working? looked? headingLevel? />`.

use althar_kit_outputs::{NoOutputs, NoOutputsProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/outputs/NoOutputs/NoOutputs.tsx",
        "NoOutputs",
        no_outputs,
    );
}

fn no_outputs(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    props
        .placed(NoOutputs::new(props.id(), props.de::<NoOutputsProps>()))
        .into_any_element()
}
