//! What makes a screen say how long ago again: told each second while something of it moves by itself, else each minute
//! while it shows, and never while it is hidden, however long the window keeps it.

use std::cell::{Cell, RefCell};

use crate::model::{Scope, Task};

const MINUTE: u64 = 60_000;

/// How often a screen is told to draw again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pace {
    /// Hidden.
    #[default]
    Never,
    /// How long ago each thing was said.
    Minutes,
    /// What moves by itself: a turn, a run.
    Seconds,
}

impl Pace {
    fn every(self) -> Option<u64> {
        match self {
            Pace::Never => None,
            Pace::Minutes => Some(MINUTE),
            Pace::Seconds => Some(1_000),
        }
    }
}

/// A screen's ticks, stopped as it goes.
pub struct Ticks {
    scope: Scope,
    pace: Cell<Pace>,
    ticking: RefCell<Option<Task>>,
}

impl Ticks {
    pub fn new(scope: &Scope) -> Ticks {
        Ticks {
            scope: scope.clone(),
            pace: Cell::default(),
            ticking: RefCell::default(),
        }
    }

    /// Ticks so often from now.
    pub fn at(&self, pace: Pace) {
        if self.pace.replace(pace) == pace {
            return;
        }
        let ticking = pace.every().map(|every| {
            let scope = self.scope.clone();
            self.scope.spawn(async move {
                // Each second it is told alone, as what else is on show moved nothing: a second told to all of it drew the
                // board and its cards again beside a coordinator at work. Each minute is told to all, as ever.
                let alone = scope.clone().apart();
                let mut passed = 0;
                loop {
                    scope.sleep(every).await;
                    passed += every;
                    match passed % MINUTE {
                        0 => scope.ticked(),
                        _ => alone.changed(),
                    }
                }
            })
        });
        *self.ticking.borrow_mut() = ticking;
    }

    /// While it shows, as often as it needs.
    pub fn shown(&self, shown: bool, moves: bool) {
        self.at(match (shown, moves) {
            (false, _) => Pace::Never,
            (true, false) => Pace::Minutes,
            (true, true) => Pace::Seconds,
        });
    }
}

#[cfg(test)]
mod tests {
    use althar_store::testing::TestRuntime;

    use super::*;
    use crate::model::{moved, moved_but_the_clock};

    #[test]
    fn each_second_is_its_screens_alone_and_each_minute_every_ones() {
        let time = TestRuntime::new();
        let (scope, told) = Scope::counted(time.runtime());
        let ticks = Ticks::new(&scope);
        ticks.at(Pace::Seconds);
        time.run();
        let (before, itself) = (moved(), moved_but_the_clock());
        for _ in 0..59 {
            time.adjust(1_000);
        }
        assert_eq!((told.get(), moved() - before), (59, 0));
        time.adjust(1_000);
        assert_eq!((told.get(), moved() - before), (60, 1));
        ticks.at(Pace::Minutes);
        time.run();
        time.adjust(60_000);
        assert_eq!((told.get(), moved() - before), (61, 2));
        assert_eq!(moved_but_the_clock(), itself);
        ticks.at(Pace::Never);
        time.adjust(600_000);
        assert_eq!(told.get(), 61, "hidden, it isn't told");
    }
}
