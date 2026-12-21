//! `outputs/Usage`: `<UsageLines lines heading? />` and `<UsageCard lines open onOpenChange />`.

use althar_kit::foundations::usage::UsageLine;
use althar_kit_outputs::{UsageCard, UsageLines};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/outputs/Usage/Usage.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "UsageLines", lines);
    registry.component(MODULE, "UsageCard", card);
}

fn lines(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let lines: Vec<UsageLine> = props.get("lines").unwrap_or_default();
    let mut usage = UsageLines::new(props.id(), lines);
    if let Some(heading) = props.str("heading") {
        usage = usage.heading(heading.to_owned());
    }
    usage.into_any_element()
}

fn card(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let lines: Vec<UsageLine> = props.get("lines").unwrap_or_default();
    let mut card = UsageCard::new(props.id(), lines, props.bool("open"));
    if let Some(on) = props.handler("onOpenChange") {
        card = card.on_open_change(move |open, _, _| on.call([open]));
    }
    card.into_any_element()
}
