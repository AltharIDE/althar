//! `chrome/LoadMeter/LoadPeek`: `<LoadPeek load agents? workers? onWorker? onOpen? onHide? slots? headingLevel?>`, and
//! `<LoadReadings load agents? slots? width? along?>`. They are the kit's (`althar_kit::primitives::load_peek`), beside
//! `load.rs`, since the setup area's Computers reads them too.

use althar_kit::primitives::{
    HeadingLevel, LoadAgents, LoadGlance, LoadPeek, LoadReadings, LoadWorker,
};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

const PEEK: &str = "src/chrome/LoadMeter/LoadPeek.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(PEEK, "LoadPeek", load_peek);
    registry.component(PEEK, "LoadReadings", load_readings);
}

fn slots(props: &Props) -> Option<usize> {
    props.f32("slots").map(|slots| slots as usize)
}

fn load_peek(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let load: LoadGlance = props.get("load").expect("a peek is given its load");
    let mut peek = LoadPeek::new(props.id(), load)
        .agents(props.get::<Option<LoadAgents>>("agents").flatten())
        .workers(
            props
                .get::<Option<Vec<LoadWorker>>>("workers")
                .flatten()
                .unwrap_or_default(),
        )
        .slots(slots(props));
    if let Some(on) = props.handler("onWorker") {
        peek = peek.on_worker(move |id, _, _| on.call([id.to_owned()]));
    }
    if let Some(on) = props.handler("onOpen") {
        peek = peek.on_open(move |id, _, _| on.call([id.to_owned()]));
    }
    if let Some(on) = props.handler("onHide") {
        peek = peek.on_hide(move |_, _| on.call(()));
    }
    let level = match props.f32("headingLevel").map(|level| level as u8) {
        Some(1) => Some(HeadingLevel::H1),
        Some(3) => Some(HeadingLevel::H3),
        Some(4) => Some(HeadingLevel::H4),
        Some(5) => Some(HeadingLevel::H5),
        _ => None,
    };
    if let Some(level) = level {
        peek = peek.heading_level(level);
    }
    peek.into_any_element()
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
