//! `home/WorkTicks`: `<WorkTicks tasks max? />`.

use althar_kit_home::{WorkTicks, WorkTicksProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/home/WorkTicks/WorkTicks.tsx", "WorkTicks", work_ticks);
}

fn work_ticks(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    WorkTicks::new(props.id(), props.de::<WorkTicksProps>()).into_any_element()
}
