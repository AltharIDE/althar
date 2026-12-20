//! `primitives/Dialog`: `<Dialog title description? actions? onClose onBack? holding? width? tall? onSubmit?>`.

use althar_kit::primitives::{Dialog, DialogProps};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/primitives/Dialog/Dialog.tsx", "Dialog", dialog);
}

fn dialog(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let on_close = props.handler("onClose");
    let mut dialog = Dialog::new(props.id(), props.text("title"), move |_, _| {
        if let Some(on) = &on_close {
            on.call(());
        }
    })
    .props(props.de::<DialogProps>())
    .actions(
        props
            .nodes("actions")
            .into_iter()
            .map(IntoElement::into_any_element),
    );
    if let Some(on) = props.handler("onBack") {
        dialog = dialog.on_back(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onSubmit") {
        dialog = dialog.on_submit(move |_, _| on.call(()));
    }
    dialog.children(props.children()).into_any_element()
}
