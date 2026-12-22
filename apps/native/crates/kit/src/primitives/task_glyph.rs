//! `primitives/TaskGlyph`: where a task stands, as a glyph beside its words.

use std::time::Duration;

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, BoxShadow, ElementId, IntoElement, ParentElement, RenderOnce, Styled, Window,
    div, point, px,
};

use crate::{
    ActiveTheme,
    foundations::{Icon, IconName, Moving, TaskStatus},
    motion::scaled,
    observe::{Looped, ObservePart},
    primitives::looping::{keyframes, looping, posed},
    theme::colour,
};

/// `@keyframes ping` under a running task's dot: 1.6s.
const PING: Duration = Duration::from_millis(1600);
/// The dots: 7px, sized to sit beside 12px words; the glyphs 11px.
const DOT: f32 = 7.;
const GLYPH: f32 = 11.;

/// Where a task stands, as a glyph beside its words: cobalt and pulsing while it runs, violet while it waits on you, a
/// clock while it waits out a usage limit, the mark for after while it waits for a free agent, pause bars once you
/// stopped it, a check once it is done. A stopped task is never a square: that is the composer's, and only interrupts a
/// turn. Decoration: the words beside it say the same. With less motion a running one's wash holds still.
#[derive(IntoElement)]
pub struct TaskGlyph {
    id: ElementId,
    status: TaskStatus,
}

impl TaskGlyph {
    pub fn new(id: impl Into<ElementId>, status: TaskStatus) -> TaskGlyph {
        TaskGlyph {
            id: id.into(),
            status,
        }
    }
}

impl RenderOnce for TaskGlyph {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let glyph = |name: IconName| -> AnyElement {
            Icon::new(name)
                .size(GLYPH)
                .text_color(colour(theme.t_3))
                .into_any_element()
        };
        match self.status {
            TaskStatus::Running => {
                // `.live::after`: a wash 4px out from the dot at a quarter, growing from 0.4 of itself to 1.4 as it
                // fades from 0.35, round after round; with less motion, at a quarter and its size.
                let ping = |at: f32| {
                    let ease = |progress: f32| tokens::EASE.sample(progress);
                    (
                        keyframes(at, &[(0., 0.4), (1., 1.4)], ease),
                        keyframes(at, &[(0., 0.35), (1., 0.)], ease),
                    )
                };
                // The scene moves it, but while the gallery captures.
                let moving = Moving::of(self.id.clone(), PING, posed(ping), window, cx);
                let looping_at = match &moving {
                    Some(_) => None,
                    None => looping(&self.id, PING, window, cx),
                };
                let (scale, opacity) = match (&moving, looping_at) {
                    (Some(_), _) => (1., 1.),
                    (None, Some(at)) => ping(at),
                    (None, None) => (1., 0.25),
                };
                let live = colour(theme.live);
                let wash = DOT + 8.;
                // Sampled as the web samples `::after`: its scale against where its round starts, and its opacity.
                let looped = Looped {
                    scale: Some(scale / 0.4),
                    starts: Some(0.4),
                    opacity: Some(opacity),
                    pseudo: true,
                    ..Looped::default()
                };
                let looping = looping_at.is_some() || moving.is_some();
                div()
                    .relative()
                    .flex_none()
                    .size(px(DOT))
                    .rounded(px(DOT / 2.))
                    .bg(live)
                    .child({
                        let wash = scaled(
                            div()
                                .size(px(wash))
                                .rounded(px(wash / 2.))
                                .bg(live)
                                .opacity(opacity),
                            scale,
                        );
                        let wash = match moving {
                            Some(moving) => moving.draw(wash).into_any_element(),
                            None => wash.into_any_element(),
                        };
                        let wash = div().absolute().top(px(-4.)).left(px(-4.)).child(wash);
                        match looping {
                            true => wash.looping_part("live::after", looped).into_any_element(),
                            false => wash.into_any_element(),
                        }
                    })
                    .into_any_element()
            }
            // `span.you`: violet, with a ring of its own dim violet, 2px either side.
            TaskStatus::Yours => div()
                .flex_none()
                .size(px(DOT))
                .mx(px(2.))
                .rounded(px(DOT / 2.))
                .bg(colour(theme.signal))
                .shadow(vec![BoxShadow {
                    color: colour(theme.signal_dim),
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(0.),
                    spread_radius: px(3.),
                    inset: false,
                }])
                .into_any_element(),
            TaskStatus::Paused => glyph(IconName::Clock),
            TaskStatus::Queued => glyph(IconName::After),
            TaskStatus::Stopped => glyph(IconName::Hold),
            TaskStatus::Done => glyph(IconName::Check),
        }
    }
}
