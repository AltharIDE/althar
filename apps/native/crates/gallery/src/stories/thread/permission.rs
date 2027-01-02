//! `thread/Permission`: `<Permission {...request} project answer? defaultAnswer? answeredBy? defaultDecision?
//! defaultScope? focusOnMount? onAnswer? onUndo? />`, `<Permissions items project onAnswer? onUndo? />` and
//! `<Allowed items project open? defaultOpen? />`.

use althar_kit_thread::permission::{
    Allowed, AllowedProps, Permission, PermissionProps, PermissionRequest, Permissions,
};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    let module = "src/thread/Permission/Permission.tsx";
    registry.component(module, "Permission", permission);
    registry.component(module, "Permissions", permissions);
    registry.component(module, "Allowed", allowed);
}

fn permission(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let permission_props = PermissionProps {
        request: props.de::<PermissionRequest>(),
        ..props.de::<PermissionProps>()
    };
    let mut permission = Permission::new(props.id(), permission_props);
    if let Some(held) = props.node("held") {
        permission = permission.held(held);
    }
    if let Some(answer) = props.handler("onAnswer") {
        permission = permission.on_answer(move |given, _, _| answer.call(given));
    }
    if let Some(undo) = props.handler("onUndo") {
        permission = permission.on_undo(move |given, _, _| undo.call(given));
    }
    permission.into_any_element()
}

fn permissions(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let items: Vec<PermissionRequest> = props.get("items").unwrap_or_default();
    let mut stack = Permissions::new(props.id(), items, props.text("project"));
    if let Some(answer) = props.handler("onAnswer") {
        stack =
            stack.on_answer(move |request, given, _, _| answer.call((request.id.clone(), given)));
    }
    if let Some(undo) = props.handler("onUndo") {
        stack = stack.on_undo(move |request, given, _, _| undo.call((request.id.clone(), given)));
    }
    stack.into_any_element()
}

fn allowed(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    Allowed::new(props.id(), props.de::<AllowedProps>()).into_any_element()
}
