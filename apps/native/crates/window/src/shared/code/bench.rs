//! How wide the conversation's workbench is (the kit's `Workbench`: what opens beside the thread), as the person last
//! dragged it: this window's own, kept across launches, as the conversation's width beside the board is (the renderer's
//! `shared/code/bench.ts`). It starts at a third of the window, and never leaves the conversation narrower than a readable
//! measure.

use std::cell::Cell;
use std::rc::Rc;

use crate::model::{Scope, State};
use crate::state::Saved;

/// A workbench's own: where its width is kept, and the least it may be and the most it leaves the conversation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bench {
    pub key: &'static str,
    pub min: f64,
    pub talk: f64,
    page: bool,
    /// Where it starts, whatever the window's width.
    start: Option<f64>,
}

pub const BENCH: Bench = Bench {
    key: "althar.bench",
    min: 360.0,
    talk: 420.0,
    page: false,
    start: None,
};

/// A web page beside the conversation has a width of its own (ADR-100): it starts at half the window, a page being wider
/// than a document, and leaves the conversation a little more.
pub const PAGE_BENCH: Bench = Bench {
    key: "althar.bench.page",
    min: 360.0,
    talk: 440.0,
    page: true,
    start: None,
};

/// The conversation beside the board, which keeps at least 480 for its lanes (the project's `useBothWidth`).
pub const TALK_BENCH: Bench = Bench {
    key: "althar.both",
    min: 340.0,
    talk: 480.0,
    page: false,
    start: Some(560.0),
};

/// An artifact's chat beside it (`ArtifactRoom.tsx`): the artifact keeps the most of the window.
pub const ARTIFACT_CHAT: Bench = Bench {
    key: "althar.artifactChat",
    min: 300.0,
    talk: 420.0,
    page: false,
    start: Some(380.0),
};

/// A third of the window, between 400 and 520: room for a file's lines without taking the conversation's; for a page, half
/// of it.
fn start_of(bench: Bench, window: f64) -> f64 {
    if let Some(start) = bench.start {
        start
    } else if bench.page {
        bench
            .min
            .max((window / 2.0).min(window - bench.talk))
            .round()
    } else {
        520f64.min(400f64.max(window / 3.0)).round()
    }
}

/// The width the person left it at, where one is kept.
fn kept_of(saved: &Saved, bench: Bench) -> Option<f64> {
    let kept = saved.get(bench.key)?.trim().parse::<f64>().ok()?;
    (kept.is_finite() && kept >= bench.min).then_some(kept)
}

/// The workbench's width: dragged, kept once a move ends, put back by a double click.
#[derive(Clone)]
pub struct BenchWidth {
    bench: Bench,
    saved: Saved,
    width: State<f64>,
    window: State<f64>,
    /// The window's width isn't known yet: it starts as wide as that says, once it is.
    unmeasured: Rc<Cell<bool>>,
}

impl BenchWidth {
    /// `window` is the window's width as far as it is known: it starts by the first it is told ([`Self::resized`]).
    pub fn new(saved: Saved, bench: Bench, window: f64, scope: &Scope) -> BenchWidth {
        let kept = kept_of(&saved, bench);
        // The screen it is on alone is laid out by it: nothing else in the window is drawn again as it is dragged.
        let scope = scope.clone().apart();
        BenchWidth {
            bench,
            saved,
            width: State::new(kept.unwrap_or_else(|| start_of(bench, window)), &scope),
            window: State::new(window, &scope),
            unmeasured: Rc::default(),
        }
    }

    /// Made before its window is known, as a screen is: it starts as the window it is first drawn in has it.
    pub fn unmeasured(saved: Saved, bench: Bench, scope: &Scope) -> BenchWidth {
        let kept = kept_of(&saved, bench).is_some();
        let made = BenchWidth::new(saved, bench, 1280.0, scope);
        made.unmeasured.set(!kept);
        made
    }

    /// The window is this wide: said by a screen each time it draws, which reads it just after. So no view is told, and none
    /// drawn again for it: a window of another width draws what goes by its size anyway.
    pub fn resized(&self, window: f64) {
        if self.unmeasured.replace(false) {
            (self.width).quietly(|width| *width = start_of(self.bench, window));
        }
        self.window.quietly(|was| *was = window);
    }

    pub fn min(&self) -> f64 {
        self.bench.min
    }

    /// The most it may take of the window; `room` is what it may take, where the screen says.
    pub fn max(&self, room: Option<f64>) -> f64 {
        self.bench
            .min
            .max(room.unwrap_or(*self.window.get() - self.bench.talk))
    }

    pub fn width(&self, room: Option<f64>) -> f64 {
        self.width.cloned().min(self.max(room))
    }

    /// While it is dragged.
    pub fn set(&self, next: f64) {
        self.unmeasured.set(false);
        self.width.set(next);
    }

    /// Once a move ends: the width is kept.
    pub fn keep(&self, next: f64) {
        self.unmeasured.set(false);
        self.width.set(next);
        self.saved.set(self.bench.key, next.to_string());
    }

    /// Put back by a double click.
    pub fn reset(&self) {
        self.saved.remove(self.bench.key);
        self.width.set(start_of(self.bench, *self.window.get()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_at_a_third_of_the_window_between_400_and_520_and_a_pages_at_half() {
        assert_eq!(start_of(BENCH, 900.0), 400.0);
        assert_eq!(start_of(BENCH, 1_350.0), 450.0);
        assert_eq!(start_of(BENCH, 3_000.0), 520.0);
        assert_eq!(start_of(PAGE_BENCH, 1_400.0), 700.0);
        assert_eq!(start_of(PAGE_BENCH, 700.0), 360.0);
    }
}
