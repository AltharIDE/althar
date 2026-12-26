//! `setup/ModelSwitches`: an agent's models, each switched on or off.

use althar_kit_setup::{ModelSwitches, SwitchedModel};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};

use super::setting_parts::heading_level;
use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/setup/ModelSwitches/ModelSwitches.tsx",
        "ModelSwitches",
        |props, window, cx| model_switches(props, false, window, cx),
    );
    registry.local(
        "src/setup/ModelSwitches/ModelSwitches.stories.tsx",
        "Kept",
        |props, window, cx| model_switches(props, true, window, cx),
    );
}

/// `Kept`: keeps which are off as a consumer does, switching one as it is told.
fn model_switches(props: &Props, keeps: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let models = props
        .get::<Vec<SwitchedModel>>("models")
        .unwrap_or_default();
    let given = props.get::<Vec<SharedString>>("off").unwrap_or_default();
    let state = window.use_keyed_state((props.id(), "off"), cx, |_, _| given.clone());
    let off = match keeps {
        true => state.read(cx).clone(),
        false => given,
    };
    let mut switches = ModelSwitches::new(props.id(), props.text("agent"), models, off);
    if let Some(level) = props.get::<u8>("headingLevel") {
        switches = switches.heading_level(heading_level(level));
    }
    let heard = props.handler("onChange");
    switches
        .on_change(move |id, on, _, cx| {
            if keeps {
                state.update(cx, |off, cx| {
                    match on {
                        true => off.retain(|one| *one != id),
                        false => off.push(id.clone()),
                    }
                    cx.notify();
                });
            }
            if let Some(heard) = &heard {
                heard.call((id.to_string(), on));
            }
        })
        .into_any_element()
}
