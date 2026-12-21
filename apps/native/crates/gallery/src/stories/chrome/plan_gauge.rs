//! `chrome/PlanGauge`: `<PlanGauge agents headingLevel? open? defaultOpen? onOpenChange? onSignIn?>`.

use althar_kit_chrome::plan_gauge::{PlanGauge, PlanGaugeProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/chrome/PlanGauge/PlanGauge.tsx",
        "PlanGauge",
        plan_gauge,
    );
}

fn plan_gauge(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut gauge = PlanGauge::new(props.id(), props.de::<PlanGaugeProps>());
    if let Some(on) = props.handler("onSignIn") {
        gauge = gauge.on_sign_in(move |agent, account, _, _| match account {
            Some(account) => on.call((agent, account)),
            None => on.call(agent),
        });
    }
    if let Some(on) = props.handler("onOpenChange") {
        gauge = gauge.on_open_change(move |open, _, _| on.call(open));
    }
    gauge.into_any_element()
}
