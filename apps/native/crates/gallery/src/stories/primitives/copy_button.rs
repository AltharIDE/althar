//! `primitives/CopyButton`: `<CopyButton value text? ghost? tone? write?>`. The stories' `write` is `ok`, which
//! resolves, or `refused`, which rejects: a clipboard that takes it, or one that won't.

use althar_kit::primitives::{CopyButton, CopyButtonProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.inline("src/primitives/CopyButton/CopyButton.tsx", "CopyButton");
    registry.component(
        "src/primitives/CopyButton/CopyButton.tsx",
        "CopyButton",
        copy_button,
    );
}

fn copy_button(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut copy = CopyButton::from_props(props.id(), props.de::<CopyButtonProps>());
    if let Some(write) = props.handler("write") {
        let refuses = write.name() == "refused";
        copy = copy.write(move |value, _| {
            write.call(value);
            if refuses { Err(()) } else { Ok(()) }
        });
    }
    copy.into_any_element()
}
