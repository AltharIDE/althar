//! `chrome/PlanGauge`: how much of the plans is left, in the window's bar, after CPU and memory and in their exact
//! manner: five steps, lit as the agent with least room uses its tightest window, in full ink once under a tenth is
//! left. A click opens the peek ([`PlanPeek`]).
//!
//! Drawn from `PlanGauge.module.css`; its button and gauge are the load meter's ([`MeterButton`], [`Gauge`]).

pub mod plan;
pub mod plan_peek;

use std::rc::Rc;

use althar_kit::{
    css::{Module, el},
    forced::{self, Forced, Kind},
    primitives::{Align, InitialFocus, OpenWith, Placement, Popover},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce,
    SharedString, StyleRefinement, Styled, Window, div,
};
use serde::Deserialize;

use crate::load_meter::{Gauge, MeterButton, STEPS, controlled, level};

pub use plan::{
    PlanAccount, PlanAgent, PlanWindow, SAY_UNDER, UsageTone, first_running, steps_used, usage_tone,
};
pub use plan_peek::{OnSignIn, PlanPeek, level_of};

static STYLES: Module = Module::new("chrome/PlanGauge/PlanGauge.module.css");

/// What a story's JSON gives the gauge, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlanGaugeProps {
    /// Least room first; the first that can run is the figure that counts.
    pub agents: Vec<PlanAgent>,
    pub heading_level: Option<u8>,
    pub open: Option<bool>,
    pub default_open: bool,
}

/// The plans' room, in the bar: `PlanGauge::new("plan", props)`.
#[derive(IntoElement)]
pub struct PlanGauge {
    id: ElementId,
    props: PlanGaugeProps,
    on_open_change: Option<crate::OnBool>,
    on_sign_in: Option<OnSignIn>,
    forced: Forced,
    style: StyleRefinement,
}

impl PlanGauge {
    pub fn new(id: impl Into<ElementId>, props: PlanGaugeProps) -> PlanGauge {
        PlanGauge {
            id: id.into(),
            props,
            on_open_change: None,
            on_sign_in: None,
            forced: forced::take(Kind::new("button")),
            style: StyleRefinement::default(),
        }
    }

    pub fn on_open_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> PlanGauge {
        self.on_open_change = Some(Rc::new(on));
        self
    }

    /// Puts right a sign-in: the one that stops an agent, by its id, or one account's, by the agent's and the account's.
    pub fn on_sign_in(
        mut self,
        on: impl Fn(&str, Option<&str>, &mut Window, &mut App) + 'static,
    ) -> PlanGauge {
        self.on_sign_in = Some(Rc::new(on));
        self
    }
}

impl Styled for PlanGauge {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for PlanGauge {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let words = &words().kit.chrome;
        let (t, peek_t) = (words.plan_gauge, words.plan_peek);
        let id = self.id;
        let props = self.props;
        let (shown, set) = controlled(
            &id,
            props.open,
            props.default_open,
            self.on_open_change,
            window,
            cx,
        );
        let first = first_running(&props.agents);
        let left = first.map_or(100., |first| first.left);
        let low = first.is_some() && left <= SAY_UNDER;
        let label: SharedString = match first {
            None => t
                .level(peek_t.heading, &level_of(&props.agents, &peek_t))
                .into(),
            Some(first) => t
                .label(&first.name, first.left, first.until.as_deref())
                .into(),
        };
        let gauge = Gauge::new(
            (id.clone(), "gauge"),
            t.short,
            steps_used(left, STEPS),
            0,
            low,
        );
        let (button_id, forced) = ((id.clone(), "button"), self.forced);
        let trigger = OpenWith(Box::new(move |opening| {
            (
                MeterButton::new(button_id, label, opening, forced, vec![gauge]).into_any_element(),
                true,
            )
        }));
        let mut peek =
            PlanPeek::new((id.clone(), "peek"), props.agents).on_sign_in_rc(self.on_sign_in);
        if let Some(rank) = props.heading_level {
            peek = peek.heading_level(level(rank));
        }
        let popover = Popover::new((id.clone(), "popover"), trigger, peek_t.heading)
            .placement(Placement::Below)
            .align(Align::End)
            .width(300.)
            .padded(false)
            .initial_focus(InitialFocus::Panel)
            .open(shown)
            .on_open_change(move |open, window, cx| set(open, window, cx))
            .child(peek);
        el(&STYLES, "plan")
            .tag("span")
            .id(id.clone())
            .on(div().id(id))
            .refine(&self.style)
            .element(popover)
    }
}

#[cfg(test)]
mod tests;
