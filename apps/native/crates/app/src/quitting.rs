//! What the shell's quitting (althar_shell::quit, as Electron's main/quit/quit.ts) needs of the app: the runtime's
//! count of what is at work, whether Althar's mark is in the tray, its window, and the question asked in it.
//!
//! Quitting runs on threads of its own; what it asks of the window goes to the window's thread as a [`QuitTold`].
//!
//! The question is the window's own dialog (`althar_window::features::quit`), as [`asked_of`] gives it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use althar_shell::quit::{Edge, QuitAnswer, QuitHooks, QuitQuestion};
use althar_shell::runtime::Runtime;
use althar_shell::services::Services;
use althar_window::features::quit::{QuitAsked, QuitSaid, WorkUnderWay};
use serde_json::Value;

use crate::edge::Reach;

/// What quitting asks of the window's thread.
pub enum QuitTold {
    /// Ask the question in Althar's window, brought forward; the answer goes to the second, once.
    Ask(QuitQuestion, Box<dyn FnOnce(QuitAnswer) + Send>),
    BringForward,
    CloseWindows,
    /// Quit now: the runtime stops, then the app.
    Quit,
    /// The system asks Althar to end, and waits for it: a Mac's Dock, a logout, a shutdown.
    EndAsked,
    /// Althar goes on, which a system that asked it to end is told.
    Stays,
}

/// The app's side of quitting, kept as the window's thread says it.
pub struct AppQuit {
    services: Arc<Services>,
    runtime: Arc<Runtime>,
    /// Where Althar stays in reach with its windows closed, as the edge says.
    reach: Arc<Reach>,
    /// How many of Althar's windows are open.
    pub windows: AtomicUsize,
    /// Althar is quitting: its windows closing is not the person closing them.
    pub quitting: AtomicBool,
    told: async_channel::Sender<QuitTold>,
}

impl AppQuit {
    pub fn new(
        services: Arc<Services>,
        runtime: Arc<Runtime>,
        reach: Arc<Reach>,
        told: async_channel::Sender<QuitTold>,
    ) -> AppQuit {
        AppQuit {
            services,
            runtime,
            reach,
            windows: AtomicUsize::new(0),
            quitting: AtomicBool::new(false),
            told,
        }
    }
}

impl QuitHooks for AppQuit {
    fn ask_work(&self, wait: Duration) -> Option<Value> {
        let work = self.services.ask_work(wait)?;
        serde_json::to_value(work).ok()
    }
    fn runtime(&self) -> Option<u32> {
        self.runtime.pid()
    }
    fn unopened(&self) -> bool {
        self.services.unopened()
    }
    fn edge(&self) -> Option<Edge> {
        self.reach.now()
    }
    fn update(&self) -> Option<String> {
        self.services.updates().ready()
    }
    fn ask_in_window(&self, question: &QuitQuestion, answered: Box<dyn FnOnce(QuitAnswer) + Send>) {
        if let Err(error) = self
            .told
            .try_send(QuitTold::Ask(question.clone(), answered))
            && let QuitTold::Ask(_, answered) = error.into_inner()
        {
            // No window's thread to ask on: a Cancel.
            answered(QuitAnswer::Cancel);
        }
    }
    /// The dialog goes as it is answered.
    fn asked(&self) {}
    fn window_count(&self) -> usize {
        self.windows.load(Ordering::SeqCst)
    }
    fn bring_forward(&self) {
        let _ = self.told.try_send(QuitTold::BringForward);
    }
    fn close_windows(&self) {
        let _ = self.told.try_send(QuitTold::CloseWindows);
    }
    fn quit(&self) {
        let _ = self.told.try_send(QuitTold::Quit);
    }
    fn stays(&self) {
        let _ = self.told.try_send(QuitTold::Stays);
    }
    fn quitting(&self) -> bool {
        self.quitting.load(Ordering::SeqCst)
    }
    fn say_in_tray(&self, title: &str, body: &str) {
        #[cfg(feature = "test-hooks")]
        crate::hooks::said_in_tray(title, body);
        self.services.attention().say_quietly(title, body);
    }
}

/// The question as the window asks it (`althar_window::features::quit`).
pub fn asked_of(question: &QuitQuestion) -> QuitAsked {
    // More than the window counts is as many as it counts.
    let count = |of: u64| u32::try_from(of).unwrap_or(u32::MAX);
    let work = &question.work;
    QuitAsked {
        work: WorkUnderWay {
            leads: count(work.leads),
            reviews: count(work.reviews),
            runs: count(work.runs),
            left: count(work.left),
            terminals: count(work.terminals),
        },
        background: question.background,
        update: question.update.clone(),
    }
}

/// The person's answer, as quitting takes it.
pub fn answer_of(said: QuitSaid) -> QuitAnswer {
    match said {
        QuitSaid::Quit => QuitAnswer::Quit,
        QuitSaid::Background => QuitAnswer::Background,
        QuitSaid::Cancel => QuitAnswer::Cancel,
    }
}

#[cfg(test)]
mod tests {
    use althar_shell::quit::Work;

    use super::*;

    #[test]
    fn asks_the_window_what_quitting_would_stop() {
        let asked = asked_of(&QuitQuestion {
            work: Work {
                leads: 2,
                terminals: 1,
                ..Work::default()
            },
            background: true,
            update: Some("0.7.0".into()),
        });
        assert_eq!((asked.work.leads, asked.work.terminals), (2, 1));
        assert_eq!(
            (asked.work.reviews, asked.work.runs, asked.work.left),
            (0, 0, 0)
        );
        assert!(asked.background);
        assert_eq!(asked.update.as_deref(), Some("0.7.0"));
    }
}
