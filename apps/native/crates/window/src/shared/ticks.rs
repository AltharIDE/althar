//! What makes a screen say how long ago again: told each second while something of it moves by itself, else each minute
//! while it shows, and never while it is hidden, however long the window keeps it.

use std::cell::{Cell, RefCell};

use crate::model::{Scope, Task};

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
            Pace::Minutes => Some(60_000),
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
                loop {
                    scope.sleep(every).await;
                    scope.changed();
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
