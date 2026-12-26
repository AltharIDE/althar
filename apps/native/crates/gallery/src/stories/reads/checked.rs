//! `thread/Checked`: `<Checked pieces unverified? />`.

use althar_kit_reads::checked::{Checked, CheckedProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/thread/Checked/Checked.tsx", "Checked", checked);
}

fn checked(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    Checked::new(props.id(), props.de::<CheckedProps>()).into_any_element()
}
