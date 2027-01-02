//! `chrome/BackCrumb`: `<BackCrumb to onBack kbd? task? title? shown? titleLevel? onRename? maxLength? editing? />`.

use althar_kit_chrome::back_crumb::{BackCrumb, BackCrumbProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/chrome/BackCrumb/BackCrumb.tsx",
        "BackCrumb",
        back_crumb,
    );
}

fn back_crumb(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let back = props.handler("onBack");
    let mut crumb = BackCrumb::new(props.id(), "", move |_, _| {
        if let Some(back) = &back {
            back.call(());
        }
    })
    .props(props.de::<BackCrumbProps>());
    if let Some(on) = props.handler("onRename") {
        crumb = crumb.on_rename(move |title, _, _| on.call(title));
    }
    if let Some(on) = props.handler("onEditingChange") {
        crumb = crumb.on_editing_change(move |editing, _, _| on.call(editing));
    }
    crumb.into_any_element()
}
