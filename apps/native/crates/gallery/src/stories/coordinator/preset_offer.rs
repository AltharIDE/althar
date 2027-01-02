//! `coordinator/PresetOffer`: `<PresetOffer name near? kept? onKeep onDecline onUndo? />`. The story `NameTaken` keeps
//! with a function that rejects, as another preset of the name would.

use althar_kit_coordinator::{Near, PresetOffer};
use gpui_kit::{AnyElement, App, IntoElement, Task, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/coordinator/PresetOffer/PresetOffer.tsx",
        "PresetOffer",
        preset_offer,
    );
}

fn preset_offer(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let taken = props.story() == "coordinator-presetoffer--name-taken";
    let keep = props.handler("onKeep");
    let decline = props.handler("onDecline");
    let mut offer = PresetOffer::new(
        props.id(),
        props.str("name").unwrap_or_default(),
        move |name, _, _| {
            if let Some(keep) = &keep {
                keep.call(name);
            }
            taken.then(|| Task::ready(Err(format!("Another preset is called {name}.").into())))
        },
        move |_, _| {
            if let Some(decline) = &decline {
                decline.call(());
            }
        },
    );
    if let Some(near) = props.get::<Near>("near") {
        offer = offer.near(near);
    }
    if let Some(kept) = props.str("kept") {
        offer = offer.kept(kept);
    }
    if let Some(undo) = props.handler("onUndo") {
        offer = offer.on_undo(move |_, _| undo.call(()));
    }
    offer.into_any_element()
}
