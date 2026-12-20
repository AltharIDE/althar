//! `primitives/Code`: `<Code>{words}</Code>`.

use althar_kit::primitives::Code;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.inline("src/primitives/Code/Code.tsx", "Code");
    registry.component("src/primitives/Code/Code.tsx", "Code", code);
}

fn code(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    Code::new().children(props.children()).into_any_element()
}
