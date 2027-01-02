//! `setup/ProjectSetup`: `<SetupDrop onChoose over? />` and `<NewRepositoryFields owners owner onOwner name onName
//! visibility onVisibility error? />`.

use althar_kit::css::El;
use althar_kit_setup::project_setup::{NewRepositoryFields, SetupDrop};
use gpui_kit::{AnyElement, App, IntoElement, Window, prelude::FluentBuilder as _};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/setup/ProjectSetup/ProjectSetup.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "SetupDrop", setup_drop);
    registry.component(MODULE, "NewRepositoryFields", new_repository_fields);
}

fn setup_drop(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut drop = SetupDrop::new(props.id()).over(props.bool("over"));
    if let Some(on) = props.handler("onChoose") {
        drop = drop.on_choose(move |_, _| on.call(()));
    }
    // The project's ink, which the page it stands on gives it.
    El::new()
        .when_some(props.var("--ink"), |page, ink| {
            page.style("--ink", ink.to_string())
        })
        .element(drop)
        .into_any_element()
}

fn new_repository_fields(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut fields = NewRepositoryFields::new(
        props.id(),
        props.get("owners"),
        props.get("owner"),
        props.text("name"),
        props.get("visibility").unwrap_or_default(),
    )
    .error(props.get("error"));
    if let Some(on) = props.handler("onOwner") {
        fields = fields.on_owner(move |owner, _, _| on.call(owner.to_string()));
    }
    if let Some(on) = props.handler("onName") {
        fields = fields.on_name(move |name, _, _| on.call(name.to_string()));
    }
    if let Some(on) = props.handler("onVisibility") {
        fields = fields.on_visibility(move |visibility, _, _| on.call(visibility.as_str()));
    }
    fields.into_any_element()
}
