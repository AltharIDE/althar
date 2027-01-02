//! A task's use of this computer, as its session says it stands (the renderer's `thread/ComputerUse.tsx`): its one ask,
//! answered in place; then what it does, its last picture, and Take over, Resume and Stop. A press shows at once, and a
//! line says where the session refused it. The session answers at once here, in the app itself, so there is nothing to
//! take back, nor a session that can't be reached.

use althar_client::computer::{Ask, ComputerSessions, ComputerState, Control, Phase};
use althar_words::words;

/// What a task's card shows.
#[derive(Clone, Debug)]
pub struct ComputerCard {
    task_id: String,
    state: Option<ComputerState>,
    /// A press on its way, in words, until the session says what came of it.
    pending: Option<&'static str>,
    /// The person's answer to the ask, until the session goes on from it.
    answered: Option<(String, bool)>,
    error: Option<&'static str>,
}

impl ComputerCard {
    /// The card of a task, as its session stands now, where it has one.
    pub fn new(task_id: &str, sessions: &dyn ComputerSessions) -> ComputerCard {
        ComputerCard {
            task_id: task_id.to_owned(),
            state: (sessions.states().into_iter()).find(|one| one.task_id == task_id),
            pending: None,
            answered: None,
            error: None,
        }
    }

    pub fn task_id(&self) -> &str {
        &self.task_id
    }

    /// A session stands otherwise; whether it is this task's.
    pub fn heard(&mut self, state: &ComputerState) -> bool {
        if state.task_id != self.task_id {
            return false;
        }
        self.state = Some(state.clone());
        self.pending = None;
        self.answered = None;
        true
    }

    /// The person's answer to the ask `id`: it folds to it at once.
    pub fn answer(&mut self, id: &str, allow: bool, sessions: &dyn ComputerSessions) {
        self.error = None;
        if sessions.allow(&self.task_id, id, allow) {
            self.answered = Some((id.to_owned(), allow));
        } else {
            self.error = Some(words().app.task.computer_use.changed);
        }
    }

    pub fn control(&mut self, control: Control, sessions: &dyn ComputerSessions) {
        let said = &words().app.task.computer_use;
        self.error = None;
        if !sessions.control(&self.task_id, control) {
            self.error = Some(said.changed);
            return;
        }
        let (phase, pending) = match control {
            Control::Pause => (Phase::Paused, said.taking_over),
            Control::Resume => (Phase::Active, said.resuming),
            Control::Stop => (Phase::Stopped, said.stopping),
        };
        self.pending = Some(pending);
        if let Some(state) = &mut self.state {
            state.phase = phase;
            state.preview = None;
        }
    }

    pub fn state(&self) -> Option<&ComputerState> {
        self.state.as_ref()
    }

    /// What it asks, while it waits on the person.
    pub fn ask(&self) -> Option<&Ask> {
        let state = self.state.as_ref().filter(|_| self.pending.is_none())?;
        state.request.as_ref()
    }

    pub fn answered(&self) -> Option<&(String, bool)> {
        self.answered.as_ref()
    }

    pub fn pending(&self) -> Option<&'static str> {
        self.pending
    }

    pub fn error(&self) -> Option<&'static str> {
        self.error
    }

    /// What its last picture is of: a window by its app, the display, or the task where it knows no such window.
    pub fn seen(&self) -> Option<&str> {
        let state = self.state.as_ref()?;
        let target = &state.preview.as_ref()?.target;
        if target == "desktop" {
            return Some(words().kit.thread.computer_use.primary_display);
        }
        let window = state.windows.iter().find(|one| one.id == *target);
        Some(window.map_or(&state.title, |one| &one.app))
    }
}
