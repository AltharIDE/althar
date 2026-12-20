//! `primitives/Model`: `<Model model short? strong?>`, `<ModelList models short? strong?>` and
//! `<WithModels models>{text}</WithModels>`.

use althar_kit::primitives::{Model, ModelInfo, ModelList, WithModels};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

const MODEL: &str = "src/primitives/Model/Model.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODEL, "Model", model);
    registry.component(MODEL, "ModelList", model_list);
    registry.component(MODEL, "WithModels", with_models);
}

fn model(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    Model::new(
        props.id(),
        props.get::<ModelInfo>("model").unwrap_or_default(),
    )
    .short(props.bool("short"))
    .strong(props.bool("strong"))
    .into_any_element()
}

fn model_list(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    ModelList::new(
        props.id(),
        props.get::<Vec<ModelInfo>>("models").unwrap_or_default(),
    )
    .short(props.bool("short"))
    .strong(props.bool("strong"))
    .into_any_element()
}

fn with_models(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    WithModels::new(
        props.id(),
        props.get::<Vec<ModelInfo>>("models").unwrap_or_default(),
        props.text("children"),
    )
    .into_any_element()
}
