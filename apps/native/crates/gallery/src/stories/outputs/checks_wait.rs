//! `outputs/ChecksWait`: `<ChecksWait checks have? need? passed? onLeave />`.

use althar_kit_outputs::{ChecksWait, ChecksWaitProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/outputs/ChecksWait/ChecksWait.tsx",
        "ChecksWait",
        checks_wait,
    );
}

fn checks_wait(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let leave = props.handler("onLeave");
    ChecksWait::new(props.id(), props.de::<ChecksWaitProps>(), move |_, _| {
        if let Some(leave) = &leave {
            leave.call(());
        }
    })
    .into_any_element()
}
