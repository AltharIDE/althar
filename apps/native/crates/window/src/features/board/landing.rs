//! Where something flying to the board comes down (`Asides.tsx`' `fly`): one task's card, which says where it is as it is
//! drawn, and is ringed as it is arrived at (`data-arrived`, Asides.module.css).

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use althar_kit::ActiveTheme;
use althar_kit::motion::Timing;
use althar_kit::theme::colour;
use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, Bounds, BoxShadow, IntoElement, ParentElement as _, Pixels, RenderOnce,
    Styled as _, Window, canvas_again, div, point, px,
};

/// The ring round a card just arrived at, going (`arrived 1.4s var(--ease-out)`).
const ARRIVED: Timing = Timing {
    duration: Duration::from_millis(1400),
    easing: tokens::EASE_OUT,
};

#[derive(Default)]
struct At {
    card: Cell<Option<Bounds<Pixels>>>,
    landed: Cell<Option<Instant>>,
}

/// A task's card, for what flies to it. Clones are the same.
#[derive(Clone)]
pub struct Landing {
    task_id: Rc<str>,
    at: Rc<At>,
}

impl Landing {
    pub fn on(task_id: &str) -> Landing {
        Landing {
            task_id: task_id.into(),
            at: Rc::default(),
        }
    }

    pub fn is(&self, task_id: &str) -> bool {
        &*self.task_id == task_id
    }

    /// Where its card was last drawn: none before it is.
    pub fn place(&self) -> Option<Bounds<Pixels>> {
        self.at.card.get()
    }

    /// What was flying has come down.
    pub fn land(&self) {
        self.at.landed.set(Some(Instant::now()));
    }

    pub fn landed(&self) -> bool {
        self.at.landed.get().is_some()
    }

    /// It has come down, and the ring has gone.
    pub fn over(&self) -> bool {
        (self.at.landed.get()).is_some_and(|landed| ARRIVED.done(landed.elapsed()))
    }

    /// Its card, which says where it is, ringed as it is arrived at.
    pub fn holding(&self, card: AnyElement) -> AnyElement {
        Landed {
            landing: self.clone(),
            card,
        }
        .into_any_element()
    }
}

#[derive(IntoElement)]
struct Landed {
    landing: Landing,
    card: AnyElement,
}

impl RenderOnce for Landed {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let at = self.landing.at.clone();
        let ring = (at.landed.get())
            .map(|landed| ARRIVED.progress(landed.elapsed()))
            .filter(|gone| *gone < 1.);
        if ring.is_some() {
            window.request_animation_frame();
        }
        let live = colour(cx.theme().tokens.live);
        div()
            .relative()
            .child(self.card)
            .child(
                canvas_again(
                    move |bounds, _, _| at.card.set(Some(bounds)),
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .children(ring.map(|gone| {
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(tokens::R_LG))
                    .shadow(vec![BoxShadow {
                        color: live.opacity(1. - gone),
                        offset: point(px(0.), px(0.)),
                        blur_radius: px(0.),
                        spread_radius: px(3.),
                        inset: false,
                    }])
            }))
    }
}
