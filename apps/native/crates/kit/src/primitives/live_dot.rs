//! `primitives/LiveDot`: something live: running, or listening.

use std::time::Duration;

use althar_tokens as tokens;
use gpui_kit::{
    App, ElementId, IntoElement, ParentElement, Refineable, RenderOnce, StyleRefinement, Styled,
    Window, div, px,
};
use serde::Deserialize;

use crate::{
    ActiveTheme,
    foundations::Moving,
    motion::scaled,
    observe::{Looped, ObservePart},
    primitives::looping::{keyframes, looping, posed},
    theme::colour,
};

/// `@keyframes ping` over 2.8s, 0.9s when urgent; `@keyframes pulse` over 2s.
const PING: Duration = Duration::from_millis(2800);
const URGENT: Duration = Duration::from_millis(900);
const PULSE: Duration = Duration::from_millis(2000);

/// What a story's JSON gives a live dot.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LiveDotProps {
    /// A ring goes out from it, slowly. For something listening or running.
    pub ping: bool,
    /// Faster, for a moment: something just arrived.
    pub urgent: bool,
    /// Breathing and a size smaller: new things waiting, below.
    pub pulse: bool,
    /// Violet, not cobalt: something waits on you. The only dot that asks to be seen.
    pub signal: bool,
}

/// Something live: running, or listening. Cobalt, and decoration only: the words beside it say what is live. Running
/// stays still, so it doesn't pull the eye; one that pings sends a ring out from it, and a violet one, for what waits
/// on you, rings only where asked. With less motion nothing rings, and a breathing dot holds still, a little faint.
#[derive(IntoElement)]
pub struct LiveDot {
    id: ElementId,
    props: LiveDotProps,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl LiveDot {
    pub fn new(id: impl Into<ElementId>) -> LiveDot {
        LiveDot {
            id: id.into(),
            props: LiveDotProps::default(),
            style: StyleRefinement::default(),
        }
    }

    pub fn props(mut self, props: LiveDotProps) -> LiveDot {
        self.props = props;
        self
    }

    pub fn ping(mut self, ping: bool) -> LiveDot {
        self.props.ping = ping;
        self
    }

    pub fn urgent(mut self, urgent: bool) -> LiveDot {
        self.props.urgent = urgent;
        self
    }

    pub fn pulse(mut self, pulse: bool) -> LiveDot {
        self.props.pulse = pulse;
        self
    }

    pub fn signal(mut self, signal: bool) -> LiveDot {
        self.props.signal = signal;
        self
    }
}

impl Styled for LiveDot {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for LiveDot {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let LiveDotProps {
            ping,
            urgent,
            pulse,
            signal,
        } = self.props;
        let ink = match signal {
            true => crate::css::colour_here("--signal", colour(theme.signal), window, cx),
            false => crate::css::colour_here("--live", colour(theme.live), window, cx),
        };
        let ease = |progress: f32| tokens::EASE.sample(progress);
        let side = if pulse { 5. } else { 6. };
        let mut dot = div()
            .relative()
            .flex_none()
            .size(px(side))
            .rounded(px(side / 2.))
            .bg(ink);
        dot.style().refine(&self.style);
        // `.ping::after`: a ring 3px out (2px for a violet one), a hairline outside it, growing from 0.6 of itself to
        // 1.7 (1.35) and fading, over the first 70% of each round; with less motion, not there.
        let grown = if signal { 1.35 } else { 1.7 };
        let ringing = move |at: f32| {
            let scale = keyframes(at, &[(0., 0.6), (0.7, grown), (1., grown)], ease);
            let opacity = keyframes(at, &[(0., 0.55), (0.7, 0.), (1., 0.)], ease);
            (scale, opacity)
        };
        let ping_id = ElementId::from((self.id.clone(), "ping"));
        let round = if urgent { URGENT } else { PING };
        // The scene moves what loops, but while the gallery captures.
        let ring_moving = match ping {
            true => Moving::of(ping_id.clone(), round, posed(ringing), window, cx),
            false => None,
        };
        let ring = match (ping, &ring_moving) {
            (false, _) => None,
            (true, Some(_)) => Some((1., 1.)),
            (true, None) => looping(&ping_id, round, window, cx).map(ringing),
        }
        .map(|(scale, opacity)| {
            let out = if signal { 2. } else { 3. } + 1.;
            let ring = scaled(
                div()
                    .size(px(side + out * 2.))
                    .rounded(px(side / 2. + out))
                    .border(px(1.))
                    .border_color(ink)
                    .opacity(opacity),
                scale,
            );
            // Sampled as the web samples `::after`: its scale against where its round starts, and its opacity.
            let looped = Looped {
                scale: Some(scale / 0.6),
                starts: Some(0.6),
                opacity: Some(opacity),
                pseudo: true,
                ..Looped::default()
            };
            (ring, looped)
        });
        let dot = match ring {
            Some((ring, looped)) => {
                let out = if signal { 3. } else { 4. };
                let ring = match ring_moving {
                    Some(moving) => moving.draw(ring).into_any_element(),
                    None => ring.into_any_element(),
                };
                dot.child(
                    div()
                        .absolute()
                        .top(px(-out))
                        .left(px(-out))
                        .child(ring)
                        .looping_part("dot::after", looped),
                )
            }
            None => dot,
        };
        // `.pulse`: breathing between 0.35 at 0.82 of its size and whole, round and back; with less motion still,
        // at 0.85.
        if !pulse {
            return dot.into_any_element();
        }
        let breathing = move |at: f32| {
            let frames = |low: f32| [(0., low), (0.5, 1.), (1., low)];
            let scale = keyframes(at, &frames(0.82), ease);
            (scale, keyframes(at, &frames(0.35), ease))
        };
        let pulse_id = ElementId::from((self.id.clone(), "pulse"));
        if let Some(moving) = Moving::of(pulse_id.clone(), PULSE, posed(breathing), window, cx) {
            let dot = dot.looping_part("dot", Looped::default());
            return moving.draw(dot).into_any_element();
        }
        match looping(&pulse_id, PULSE, window, cx).map(breathing) {
            Some((scale, opacity)) => scaled(
                dot.opacity(opacity).looping_part("dot", Looped::default()),
                scale,
            )
            .into_any_element(),
            None => dot.opacity(0.85).into_any_element(),
        }
    }
}
