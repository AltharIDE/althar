//! Computer use as the window has it (the renderer's `Host.computer`), a port the shell answers
//! (`althar_shell::computer`) and a test fakes: how each task's session on this computer stands, and the person's
//! answers to it.

use std::sync::Arc;

use serde::Serialize;

/// What a task last saw: of which target (`desktop`, or a window's id), and the picture's file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub target: String,
    pub mime_type: String,
    pub file: Arc<[u8]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Asking,
    Active,
    Paused,
    Stopped,
}

/// A window as the task knows it: by an id Althar gave it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ComputerWindow {
    pub id: String,
    pub app: String,
    pub title: String,
}

/// One ask, whether the task may use this computer for its turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub id: String,
    pub reason: String,
    /// Yes would take in the primary display.
    pub primary_display: bool,
}

/// How a task's session stands, as its card in the conversation shows it (`ComputerState`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComputerState {
    pub task_id: String,
    pub thread_id: String,
    pub title: String,
    pub phase: Phase,
    pub windows: Vec<ComputerWindow>,
    pub desktop: bool,
    pub foreground: bool,
    /// What it is doing, or why it stopped, in words.
    pub action: String,
    pub request: Option<Ask>,
    pub preview: Option<Seen>,
}

/// What the person does with a session under way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Pause,
    Resume,
    Stop,
}

/// This computer's sessions, answered at once: each says whether the session took it.
pub trait ComputerSessions {
    fn states(&self) -> Vec<ComputerState>;
    /// The person's answer to the ask `request_id`.
    fn allow(&self, task_id: &str, request_id: &str, allow: bool) -> bool;
    fn control(&self, task_id: &str, control: Control) -> bool;
}
