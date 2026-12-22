//! What the shell's quitting (althar_shell::quit, as Electron's main/quit/quit.ts) needs of the app: the runtime's
//! count of what is at work, whether Althar's mark is in the tray, its window, and the question asked in it.
//!
//! Quitting runs on threads of its own; what it asks of the window goes to the window's thread as a [`QuitTold`].
//!
//! The question is the kit's `QuitWork`, over the window whatever it shows (reports.rs).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use althar_shell::quit::{Edge, QuitAnswer, QuitHooks, QuitQuestion};
use althar_shell::runtime::Runtime;
use althar_shell::services::Services;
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
