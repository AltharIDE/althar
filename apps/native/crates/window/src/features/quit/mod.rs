//! Quit with work under way, wherever the window is (the renderer's `features/quit`): round the whole window, as Report a
//! problem is. The app asks it what quitting would stop, and hears quit, keep working in the background, or cancel.

#[cfg(feature = "views")]
pub mod view;

use std::cell::RefCell;

use crate::model::{Scope, State};

/// What quitting would stop, counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WorkUnderWay {
    /// Leads in a turn, and reviewers.
    pub leads: u32,
    pub reviews: u32,
    /// Project runs still going.
    pub runs: u32,
    /// What agents left running in the background.
    pub left: u32,
    /// Terminals running something.
    pub terminals: u32,
}

/// What the app asks before it quits.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuitAsked {
    pub work: WorkUnderWay,
    /// Keeping the work going with the windows closed is on offer.
    pub background: bool,
    /// The version of an update quitting installs.
    pub update: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuitSaid {
    Quit,
    Background,
    Cancel,
}

type Answered = Box<dyn FnOnce(QuitSaid)>;

/// The question asked, until it is answered: once, and as a cancel where another takes its place or the window goes.
pub struct QuitModel {
    asked: State<Option<QuitAsked>>,
    answered: RefCell<Option<Answered>>,
}

impl QuitModel {
    pub fn new(scope: &Scope) -> QuitModel {
        QuitModel {
            asked: State::new(None, scope),
            answered: RefCell::default(),
        }
    }

    pub fn asked(&self) -> Option<QuitAsked> {
        self.asked.cloned()
    }

    pub fn ask(&self, asked: QuitAsked, answered: impl FnOnce(QuitSaid) + 'static) {
        let before = self.answered.replace(Some(Box::new(answered)));
        self.asked.set(Some(asked));
        if let Some(before) = before {
            before(QuitSaid::Cancel);
        }
    }

    pub fn answer(&self, said: QuitSaid) {
        self.asked.set(None);
        let answered = self.answered.take();
        if let Some(answered) = answered {
            answered(said);
        }
    }
}

impl Drop for QuitModel {
    fn drop(&mut self) {
        if let Some(answered) = self.answered.take() {
            answered(QuitSaid::Cancel);
        }
    }
}
