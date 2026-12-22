//! `chrome/LoadMeter/LoadPeek`'s `<LoadReadings load agents? slots? width? along?>`, which are the kit's
//! (`althar_kit::primitives::load_peek`), since the setup area's Computers reads them too.

use althar_kit::primitives::{LoadAgents, LoadGlance, LoadReadings};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

const PEEK: &str = "src/chrome/LoadMeter/LoadPeek.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(PEEK, "LoadReadings", load_readings);
}

fn slots(props: &Props) -> Option<usize> {
    props.f32("slots").map(|slots| slots as usize)
}

fn load_readings(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let load: LoadGlance = props.get("load").expect("readings are given their load");
    let mut readings = LoadReadings::new(props.id(), load)
        .agents(props.get::<Option<LoadAgents>>("agents").flatten())
        .slots(slots(props))
        .along(props.bool("along"));
    if let Some(width) = props.f32("width") {
        readings = readings.width(width);
    }
    readings.into_any_element()
}
