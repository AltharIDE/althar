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

fn card(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let lines: Vec<UsageLine> = props.get("lines").unwrap_or_default();
    // `Card`'s own render keeps whether it is open, and tells `onOpenChange` as well.
    let first = props.bool("open");
    let kept = window.use_keyed_state((props.id(), "open"), cx, move |_, _| first);
    let keeps = props.story() == "outputs-usage--card";
    let open = if keeps { *kept.read(cx) } else { first };
    let mut card = UsageCard::new(props.id(), lines, open);
    if let Some(on) = props.handler("onOpenChange") {
        card = card.on_open_change(move |open, window, cx| {
            kept.update(cx, |kept, _| *kept = open);
            window.refresh();
            on.call([open]);
        });
    }
    card.into_any_element()
}
