//! A drawing's beats, in time (`lib/motion/useBeat.ts`): a loop of moments, each starting at its time, played only
//! while the drawing is on screen and motion is allowed. Off screen it holds where it was, and goes on from there when
//! it's back; with motion reduced it rests on one beat, its most telling.
//!
//! It wakes the window only when the next beat starts, as the web's timer does, not every frame.

use std::time::{Duration, Instant};

use gpui_kit::{App, ElementId, Task, Window};

/// A loop's beats: when each starts, in ms from the loop's start; the loop's length; the beat it rests on.
#[derive(Clone, Debug, PartialEq)]
pub struct Timeline {
    pub beats: Vec<f64>,
    pub loop_ms: f64,
    pub rest: usize,
}

impl Timeline {
    /// The beat playing `t` ms into the loop: the last to have started, or the first.
    pub fn beat_at(&self, t: f64) -> usize {
        self.beats
            .iter()
            .rposition(|start| *start <= t)
            .unwrap_or(0)
    }

    /// How long from `t` until the beat after `beat` starts, as the web's timer waits: to the next start, or the
    /// loop's end, and a ms more.
    pub fn wait(&self, beat: usize, t: f64) -> f64 {
        self.beats.get(beat + 1).copied().unwrap_or(self.loop_ms) - t + 1.
    }
}

/// What a drawing keeps between frames: where in the loop it is, kept across a pause off screen, and the timer that
/// wakes it for its next beat.
struct Beating {
    t: f64,
    since: Option<Instant>,
    beat: usize,
    wake: Option<Task<()>>,
}

/// The beat the drawing `id` is on (`useBeat`). It starts on its rest, so nothing jumps when it wakes; it plays while
/// `on_screen` and motion is allowed.
pub fn beat(
    id: impl Into<ElementId>,
    timeline: &Timeline,
    on_screen: bool,
    window: &mut Window,
    cx: &mut App,
) -> usize {
    let still = cx.reduce_motion();
    let now = cx.background_executor().now();
    let state = window.use_keyed_state(id.into(), cx, |_, _| Beating {
        t: timeline.beats.get(timeline.rest).copied().unwrap_or(0.),
        since: None,
        beat: timeline.rest,
        wake: None,
    });
    let playing = !still && on_screen && timeline.loop_ms > 0.;
    let (beat, wait) = state.update(cx, |it, _| {
        let elapsed = |since: Instant| now.saturating_duration_since(since).as_secs_f64() * 1000.;
        if !playing {
            // Paused: it keeps its place in the loop, and no timer runs.
            if let Some(since) = it.since.take() {
                it.t = (it.t + elapsed(since)) % timeline.loop_ms;
            }
            it.wake = None;
            return (it.beat, None);
        }
        if let Some(since) = it.since {
            it.t = (it.t + elapsed(since)) % timeline.loop_ms;
        }
        it.since = Some(now);
        it.beat = timeline.beat_at(it.t);
        (it.beat, Some(timeline.wait(it.beat, it.t)))
    });
    if let Some(wait) = wait {
        let executor = cx.background_executor().clone();
        let timer = executor.timer(Duration::from_secs_f64(wait.max(0.) / 1000.));
        let wake = window.spawn(cx, async move |cx| {
            timer.await;
            cx.update(|window, _| window.refresh()).ok();
        });
        state.update(cx, |it, _| it.wake = Some(wake));
    }
    if still { timeline.rest } else { beat }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use gpui_kit::{
        Context, IntoElement, Render, TestAppContext, TestDispatcher, VisualTestContext, div,
    };

    use super::*;

    struct Probe {
        timeline: Timeline,
        on_screen: bool,
        beat: Rc<Cell<usize>>,
    }

    impl Render for Probe {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.beat
                .set(beat("drawing", &self.timeline, self.on_screen, window, cx));
            div()
        }
    }

    fn frame(cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }

    fn probe(
        timeline: Timeline,
        on_screen: bool,
        reduced: bool,
    ) -> (Rc<Cell<usize>>, &'static mut VisualTestContext) {
        let app = Box::leak(Box::new(TestAppContext::build(
            TestDispatcher::new(0),
            None,
        )));
        let shown = Rc::new(Cell::new(usize::MAX));
        let (_, cx) = app.add_window_view(|_, _| Probe {
            timeline,
            on_screen,
            beat: shown.clone(),
        });
        cx.update(|_, cx| cx.set_reduce_motion(reduced));
        frame(cx);
        (shown, cx)
    }

    #[test]
    fn rests_while_motion_is_reduced_and_while_off_screen() {
        let timeline = Timeline {
            beats: vec![0., 40.],
            loop_ms: 80.,
            rest: 1,
        };
        let (reduced, _) = probe(timeline.clone(), true, true);
        assert_eq!(reduced.get(), 1);
        let (held, cx) = probe(timeline, false, false);
        cx.executor().advance_clock(Duration::from_millis(500));
        cx.run_until_parked();
        frame(cx);
        assert_eq!(held.get(), 1);
    }

    #[test]
    fn advances_through_the_loop_while_on_screen() {
        let (beat, cx) = probe(
            Timeline {
                beats: vec![0., 50.],
                loop_ms: 100.,
                rest: 0,
            },
            true,
            false,
        );
        assert_eq!(beat.get(), 0);
        // Its timer wakes it as the next beat starts.
        cx.executor().advance_clock(Duration::from_millis(51));
        cx.run_until_parked();
        frame(cx);
        assert_eq!(beat.get(), 1);
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
        frame(cx);
        assert_eq!(beat.get(), 0);
    }

    #[test]
    fn starts_at_the_beginning_when_its_rest_has_no_beat() {
        let (beat, _) = probe(
            Timeline {
                beats: vec![40.],
                loop_ms: 80.,
                rest: 3,
            },
            true,
            false,
        );
        assert_eq!(beat.get(), 0);
    }
}
