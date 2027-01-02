//! What a trackpad scrolls, moved with the display. The pad says how far its fingers went at a beat of its own, some eight
//! ms apart and none quite on time, and a display shows frames at another: added as they were heard, two came in one frame
//! and none in the next, and what was scrolled went by jumps under fingers that moved evenly. So what is heard is held for
//! the frame, which goes to where the fingers were at one moment, as long before each frame is seen: between what the pad
//! said before and after it, or a little on from the last, as Chromium does for a touchscreen (`LinearResampling`). What
//! was scrolled in all is what the pad said.

use std::{collections::VecDeque, time::Duration};

use gpui_scheduler::Instant;

use crate::{Pixels, Point, ScrollDelta, ScrollEvent, ScrollSource, TouchPhase, point, px};

/// How long before a display's beat the fingers are looked for: about as long ago as the pad last said, so that it is hardly
/// ever guessed.
const BEFORE: Duration = Duration::from_millis(8);
/// It is guessed no further than this after the last the pad said, nor than half as long as lay between its last two.
const GUESSED: Duration = Duration::from_millis(8);
/// The pad has said nothing for so long: the fingers rest, or are gone.
const RESTS: Duration = Duration::from_millis(40);
/// How long before the first of them the fingers are taken to have begun to move.
const BEAT: Duration = Duration::from_millis(8);
/// Two said closer together than this say nothing of how fast they went.
const LEAST: Duration = Duration::from_millis(2);
/// How many are kept: more than a frame at the slowest rate hears.
const KEPT: usize = 32;

/// Where the fingers had scrolled to in all, and when.
#[derive(Clone, Copy, Debug)]
struct Felt {
    at: Instant,
    to: Point<f64>,
}

/// What was scrolled and the elements have yet to hear.
#[derive(Default)]
pub(crate) struct HeldScroll {
    felt: VecDeque<Felt>,
    /// How far the elements have heard it go.
    gone: Point<f64>,
    /// Which way it was guessed on from the last the pad had said, where its last step was: what may have gone too far.
    guessed: Point<f64>,
    /// The last heard, whose place and keys are its next step's.
    last: Option<ScrollEvent>,
    /// The fingers were lifted: said once what they did before has been.
    lifted: Option<(Instant, ScrollEvent)>,
}

/// The moment of the pad's a frame shows, seen at `seen` by a display that shows each for `every`.
pub(crate) fn moment(seen: Instant, every: Duration) -> Instant {
    seen.checked_sub(every + BEFORE).unwrap_or(seen)
}

fn sum(one: Point<f64>, other: Point<f64>, times: f64) -> Point<f64> {
    point(one.x + other.x * times, one.y + other.y * times)
}

impl HeldScroll {
    /// Whether there is some of it to hear.
    pub(crate) fn is_moving(&self) -> bool {
        !self.felt.is_empty()
    }

    /// Whether `event` is held: a trackpad's that says when it was felt, while its fingers move or run on. How they come down is
    /// said at once, and so is how they are lifted where nothing is held.
    pub(crate) fn holds(&self, event: &ScrollEvent) -> bool {
        let moves = match event.touch_phase {
            TouchPhase::Moved => true,
            TouchPhase::Ended => self.is_moving(),
            _ => false,
        };
        let same = (self.last.as_ref()).is_none_or(|last| last.modifiers == event.modifiers);
        moves
            && same
            && event.felt.is_some()
            && event.source == ScrollSource::Pointer
            && event.delta.precise()
    }

    /// Holds one that it [holds](Self::holds).
    pub(crate) fn hears(&mut self, event: ScrollEvent) {
        let Some(at) = event.felt else {
            return;
        };
        let by = event.delta.pixel_delta(px(0.));
        let by = point(f64::from(by.x.0), f64::from(by.y.0));
        let was = self.felt.back().copied();
        let from = match was {
            // Never before the one it came after.
            Some(was) if at.saturating_duration_since(was.at) <= RESTS => was,
            Some(was) => Felt {
                at: at - BEAT,
                to: was.to,
            },
            None => {
                self.gone = point(0., 0.);
                Felt {
                    at: at - BEAT,
                    to: point(0., 0.),
                }
            }
        };
        if was.is_none_or(|was| was.at != from.at) {
            self.felt.push_back(from);
        }
        self.felt.push_back(Felt {
            at: at.max(from.at),
            to: sum(from.to, by, 1.),
        });
        while self.felt.len() > KEPT {
            self.felt.pop_front();
        }
        match event.touch_phase {
            TouchPhase::Ended => self.lifted = Some((at, event)),
            _ => self.last = Some(event),
        }
    }

    /// Where the fingers were at `moment`, and which way they went; and whether that is where they rest.
    fn place(&self, moment: Instant) -> Option<(Point<f64>, Point<f64>, bool)> {
        let last = *self.felt.back()?;
        let before = |index: usize| self.felt.get(index.checked_sub(1)?).copied();
        let mut after = self.felt.len() - 1;
        if moment < last.at {
            while after > 1 && self.felt[after - 1].at > moment {
                after -= 1;
            }
        }
        let to = self.felt[after];
        let Some(from) = before(after) else {
            return Some((last.to, point(0., 0.), true));
        };
        let way = sum(to.to, from.to, -1.);
        let apart = to.at.saturating_duration_since(from.at);
        if moment >= last.at {
            let ahead = moment - last.at;
            if ahead > RESTS {
                return Some((last.to, way, true));
            }
            let guessed = match apart < LEAST {
                true => 0.,
                false => ahead.min(GUESSED).min(apart / 2).as_secs_f64() / apart.as_secs_f64(),
            };
            return Some((sum(last.to, way, guessed), way, false));
        }
        let along = match apart.is_zero() {
            true => 1.,
            false => moment.saturating_duration_since(from.at).as_secs_f64() / apart.as_secs_f64(),
        };
        Some((sum(from.to, way, along), way, false))
    }

    /// What the elements hear for a frame of that `moment`: the step to where the fingers were then, and that they were
    /// lifted, where they were by then.
    pub(crate) fn step(&mut self, moment: Instant) -> Vec<ScrollEvent> {
        let Some((to, way, rests)) = self.place(moment) else {
            return Vec::new();
        };
        let step = sum(to, self.gone, -1.);
        // What was guessed too far is waited for while the fingers go on that way, and not taken back but as they rest. Where
        // they turned, it is gone after at once: to the turn first, where that is still to be seen.
        let waits = |step: f64, guessed: f64, way: f64| {
            !rests && step * guessed < 0. && way * guessed >= 0.
        };
        let (x, y) = (
            waits(step.x, self.guessed.x, way.x),
            waits(step.y, self.guessed.y, way.y),
        );
        let ahead = self.felt.back().is_some_and(|last| moment > last.at);
        let guess = |waits: bool, was: f64, way: f64| match (waits, ahead) {
            (true, _) => was,
            (false, true) => way,
            (false, false) => 0.,
        };
        self.guessed = point(
            guess(x, self.guessed.x, way.x),
            guess(y, self.guessed.y, way.y),
        );
        let step = point(if x { 0. } else { step.x }, if y { 0. } else { step.y });
        self.gone = sum(self.gone, step, 1.);
        let mut heard = Vec::new();
        if (step.x != 0. || step.y != 0.)
            && let Some(last) = self
                .last
                .as_ref()
                .or(self.lifted.as_ref().map(|(_, up)| up))
        {
            heard.push(ScrollEvent {
                delta: ScrollDelta::Pixels(step.map(|step| px(step as f32))),
                touch_phase: TouchPhase::Moved,
                felt: None,
                ..last.clone()
            });
        }
        if let Some((_, lifted)) = self.lifted.take_if(|(at, _)| rests || *at <= moment) {
            heard.push(ScrollEvent {
                delta: ScrollDelta::Pixels(Point::<Pixels>::default()),
                felt: None,
                ..lifted
            });
        }
        if rests {
            *self = Self::default();
        }
        heard
    }

    /// All that is left of it at once: something else is to be heard, and after it.
    pub(crate) fn rest(&mut self) -> Vec<ScrollEvent> {
        match self.felt.back() {
            Some(last) => self.step(last.at + RESTS * 2),
            None => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LASTS: f64 = 1_400.;

    /// Where fingers that quicken for 240 ms and let go have what they scroll, in px, at `ms`.
    fn hand(ms: f64) -> f64 {
        let ms = ms.clamp(0., LASTS);
        match ms <= 240. {
            true => 2.4 * ms * ms / 480.,
            false => 288. + 2.4 * 325. * (1. - (-(ms - 240.) / 325.).exp()),
        }
    }

    fn after(start: Instant, ms: f64) -> Instant {
        start + Duration::from_secs_f64(ms / 1000.)
    }

    fn scroll(felt: Instant, by: f64, touch_phase: TouchPhase) -> ScrollEvent {
        ScrollEvent {
            delta: ScrollDelta::Pixels(point(px(0.), px(by as f32))),
            touch_phase,
            felt: Some(felt),
            ..ScrollEvent::default()
        }
    }

    fn down(heard: &[ScrollEvent]) -> f64 {
        heard
            .iter()
            .map(|event| f64::from(event.delta.pixel_delta(px(0.)).y.0))
            .sum()
    }

    /// `hand` on a pad of a beat of `pad` ms, seen on a display of `every` ms: how far each frame is from where the fingers were
    /// 8 ms before its tick, in px, with each going there, or adding what was heard by it.
    fn off(hand: impl Fn(f64) -> f64, pad: f64, every: f64, held: bool) -> Vec<f64> {
        let start = Instant::now();
        let mut shakes = 7_u32;
        let mut shake = move || {
            shakes = shakes.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            f64::from((shakes >> 16) % 1000) / 1000.
        };
        let mut was = 0.;
        let mut pads = Vec::new();
        let mut ms = pad;
        while ms < LASTS {
            let felt = ms + (shake() - 0.5) * 3.;
            let by = hand(felt) - was;
            was += by;
            pads.push((felt, felt + 1. + shake() * 1.5, by));
            ms += pad;
        }
        let mut scrolls = HeldScroll::default();
        let (mut heard, mut to) = (0, 0.);
        let mut off = Vec::new();
        for frame in 1.. {
            let tick = 3. + every * f64::from(frame);
            while let Some((felt, by_then, by)) = pads.get(heard)
                && *by_then <= tick
            {
                match held {
                    true => scrolls.hears(scroll(after(start, *felt), *by, TouchPhase::Moved)),
                    false => to += by,
                }
                heard += 1;
            }
            if held {
                let seen = Duration::from_secs_f64(every / 1000.);
                to += down(&scrolls.step(moment(after(start, tick) + seen, seen)));
            }
            if tick > 1_000. {
                break;
            }
            if tick > 60. {
                off.push(to - hand(tick - 8.));
            }
        }
        off
    }

    /// How uneven the worst step of a flick is, in px.
    fn worst_step(pad: f64, every: f64, held: bool) -> f64 {
        off(hand, pad, every, held)
            .windows(2)
            .map(|two| (two[1] - two[0]).abs())
            .fold(0., f64::max)
    }

    /// Fingers that turn round between two words of the pad's are followed to where they turned, and back at once.
    #[test]
    fn a_shake_is_followed_through_its_turns() {
        for every in [1000. / 60., 1000. / 120.] {
            for shakes in [4., 5., 6.] {
                let turn = std::f64::consts::TAU * shakes / 1000.;
                let shake = |ms: f64| 60. * (1. - (ms * turn).cos());
                // As far as the fingers go in a ms at their quickest.
                let quickest = 60. * turn;
                let most = off(shake, 8., every, true)
                    .into_iter()
                    .fold(0., |most: f64, off| most.max(off.abs()));
                assert!(most / quickest < 1., "{most:.1} px off, {shakes} a second");
            }
        }
    }

    #[test]
    fn what_is_scrolled_goes_as_evenly_as_the_fingers() {
        for every in [1000. / 60., 1000. / 120.] {
            for pad in [8., 11.1] {
                let (raw, even) = (worst_step(pad, every, false), worst_step(pad, every, true));
                assert!(raw > 8., "added as heard it goes by jumps: {raw:.1} px");
                assert!(
                    even < 2.5,
                    "{even:.1} px, by a pad of {pad} ms at {every:.1}"
                );
            }
        }
    }

    #[test]
    fn it_goes_as_far_as_the_pad_said_and_says_they_were_lifted_after() {
        let start = Instant::now();
        let mut scrolls = HeldScroll::default();
        for n in 1..=5_u32 {
            let felt = start + Duration::from_millis(8) * n;
            let event = scroll(felt, 20., TouchPhase::Moved);
            assert!(scrolls.holds(&event));
            scrolls.hears(event);
        }
        let lifted = scroll(after(start, 44.), 0., TouchPhase::Ended);
        assert!(scrolls.holds(&lifted));
        scrolls.hears(lifted);
        let early = scrolls.step(after(start, 36.));
        assert!((down(&early) - 90.).abs() < 0.01, "{}", down(&early));
        assert!(
            early
                .iter()
                .all(|event| event.touch_phase == TouchPhase::Moved)
        );
        let then = scrolls.step(after(start, 47.));
        assert_eq!(then.last().unwrap().touch_phase, TouchPhase::Ended);
        assert!(scrolls.is_moving());
        let rest = scrolls.step(after(start, 90.));
        let all = down(&early) + down(&then) + down(&rest);
        assert!((all - 100.).abs() < 0.001, "{all}");
        assert!(!scrolls.is_moving(), "and nothing is asked for after");
    }

    #[test]
    fn what_is_guessed_is_not_taken_back_and_what_turns_does() {
        let start = Instant::now();
        let mut scrolls = HeldScroll::default();
        for (ms, by) in [(8., 16.), (16., 16.)] {
            scrolls.hears(scroll(after(start, ms), by, TouchPhase::Moved));
        }
        let guessed = down(&scrolls.step(after(start, 20.)));
        assert!((guessed - 40.).abs() < 0.01, "{guessed}");
        // They had slowed.
        scrolls.hears(scroll(after(start, 24.), 1., TouchPhase::Moved));
        assert!(scrolls.step(after(start, 24.)).is_empty());
        scrolls.hears(scroll(after(start, 32.), -30., TouchPhase::Moved));
        let back = down(&scrolls.step(after(start, 28.)));
        assert!(back < 0., "{back}");
        let all = guessed + back + down(&scrolls.rest());
        assert!((all - 3.).abs() < 0.001, "{all}");
    }

    #[test]
    fn a_wheel_and_what_says_no_time_are_heard_at_once() {
        let scrolls = HeldScroll::default();
        let now = Instant::now();
        let notch = ScrollEvent {
            delta: ScrollDelta::Lines(point(0., 3.)),
            felt: Some(now),
            ..ScrollEvent::default()
        };
        assert!(!scrolls.holds(&notch));
        let untimed = ScrollEvent {
            felt: None,
            ..scroll(now, 4., TouchPhase::Moved)
        };
        assert!(!scrolls.holds(&untimed));
        assert!(!scrolls.holds(&scroll(now, 4., TouchPhase::Started)));
        assert!(!scrolls.holds(&scroll(now, 0., TouchPhase::Ended)));
    }
}
