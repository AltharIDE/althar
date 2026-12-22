//! What the shell's quitting (althar_shell::quit, as Electron's main/quit/quit.ts) needs of the app: the runtime's
//! count of what is at work, whether Althar's mark is in the tray, its window, and the question asked in it.
//!
//! Quitting runs on threads of its own; what it asks of the window goes to the window's thread as a [`QuitTold`].
//!
//! The question is the kit's `QuitWork` in Electron (a dialog round the window: what quitting stops, Cancel, Keep working
//! in the background where Althar stays in reach, Quit). The kit hasn't ported it, so it is asked in GPUI's prompt
//! with the same words and the same answers in the same order ([`question`]): the system's alert on a Mac, GPUI's own
//! drawn over the window elsewhere. Its look is GPUI's, not the kit's, until the kit's dialog is ported.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use althar_shell::quit::{Edge, QuitAnswer, QuitHooks, QuitQuestion, Work};
use althar_shell::runtime::Runtime;
use althar_shell::services::Services;
use althar_words::words;
use serde_json::Value;

/// What quitting asks of the window's thread.
pub enum QuitTold {
    /// Ask the question in Althar's window, brought forward; the answer goes to the second, once.
    Ask(QuitQuestion, Box<dyn FnOnce(QuitAnswer) + Send>),
    BringForward,
    CloseWindows,
    /// Quit now: the runtime stops, then the app.
    Quit,
}

/// The app's side of quitting, kept as the window's thread says it.
pub struct AppQuit {
    services: Arc<Services>,
    runtime: Arc<Runtime>,
    /// Whether Althar's mark is in the tray, as the edge put it.
    pub in_tray: Arc<AtomicBool>,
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
        in_tray: Arc<AtomicBool>,
        told: async_channel::Sender<QuitTold>,
    ) -> AppQuit {
        AppQuit {
            services,
            runtime,
            in_tray,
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
    fn runtime_running(&self) -> bool {
        self.runtime.pid().is_some()
    }
    /// The island is a Mac's alone, where closing the last window never quits: elsewhere the tray keeps Althar in reach.
    fn edge(&self) -> Option<Edge> {
        Some(Edge {
            notch_island: false,
            tray: self.in_tray.load(Ordering::SeqCst),
        })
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
    /// The prompt goes as it is answered.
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
    fn quitting(&self) -> bool {
        self.quitting.load(Ordering::SeqCst)
    }
    fn say_in_tray(&self, title: &str, body: &str) {
        self.services.attention().say_quietly(title, body);
    }
}

/// The question as the kit's `QuitWork` says it: its title, what quitting stops (each part there is, in the order a
/// person thinks of them, or that it may stop work where nothing could be counted), the update quitting installs, and
/// its answers in its order: Cancel, Keep working in the background where on offer, Quit.
pub fn question(asked: &QuitQuestion) -> (String, String, Vec<(String, QuitAnswer)>) {
    let said = &words().kit.chrome.quit_work;
    let parts = stopping_parts(&asked.work);
    let mut detail = if parts.is_empty() {
        said.may_stop.to_owned()
    } else {
        said.stops(&parts.iter().map(String::as_str).collect::<Vec<_>>())
    };
    if let Some(version) = &asked.update {
        detail.push_str("\n\n");
        detail.push_str(&said.update(version));
    }
    let mut answers = vec![(said.cancel.to_owned(), QuitAnswer::Cancel)];
    if asked.background {
        answers.push((said.background.to_owned(), QuitAnswer::Background));
    }
    answers.push((said.quit.to_owned(), QuitAnswer::Quit));
    (said.title.to_owned(), detail, answers)
}

/// The parts of what stops, those there are none of left out (`stoppingParts`).
fn stopping_parts(work: &Work) -> Vec<String> {
    let said = &words().kit.chrome.quit_work;
    [
        (work.leads, said.leads(work.leads as f64)),
        (work.reviews, said.reviews(work.reviews as f64)),
        (work.runs, said.runs(work.runs as f64)),
        (work.left, said.left(work.left as f64)),
        (work.terminals, said.terminals(work.terminals as f64)),
    ]
    .into_iter()
    .filter(|(count, _)| *count > 0)
    .map(|(_, part)| part)
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(work: Work, background: bool, update: Option<&str>) -> QuitQuestion {
        QuitQuestion {
            work,
            background,
            update: update.map(str::to_owned),
        }
    }

    #[test]
    fn names_what_quitting_stops_in_the_order_a_person_thinks_of_them() {
        let said = &words().kit.chrome.quit_work;
        let (title, detail, _) = question(&asked(
            Work {
                leads: 2,
                terminals: 1,
                ..Work::default()
            },
            false,
            None,
        ));
        assert_eq!(title, said.title);
        assert_eq!(
            detail,
            said.stops(&[&said.leads(2.0), &said.terminals(1.0)])
        );
    }

    #[test]
    fn says_it_may_stop_work_where_nothing_could_be_counted_and_the_update_it_installs() {
        let said = &words().kit.chrome.quit_work;
        let (_, detail, _) = question(&asked(Work::default(), false, Some("0.7.0")));
        assert_eq!(
            detail,
            format!("{}\n\n{}", said.may_stop, said.update("0.7.0"))
        );
    }

    #[test]
    fn offers_to_keep_working_only_where_althar_stays_in_reach_with_cancel_first() {
        let answers = |background| {
            question(&asked(Work::default(), background, None))
                .2
                .into_iter()
                .map(|(_, answer)| answer)
                .collect::<Vec<_>>()
        };
        assert_eq!(answers(false), [QuitAnswer::Cancel, QuitAnswer::Quit]);
        assert_eq!(
            answers(true),
            [QuitAnswer::Cancel, QuitAnswer::Background, QuitAnswer::Quit]
        );
    }
}
