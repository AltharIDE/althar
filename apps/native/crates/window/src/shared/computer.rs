//! Computer use as the app gives it (the renderer's `host.computer`): the port a task's card answers its session by
//! (`althar_client::computer::ComputerSessions`), and how each session stands as it changes. Where none is given, as in
//! a test or a window on another computer's workspace, a task shows none.

use std::rc::Rc;

use althar_client::computer::{ComputerSessions, ComputerState};
use gpui_kit::{App, AppContext as _, Entity, EventEmitter, Global};

/// This computer's sessions, which say how each stands as it changes.
pub struct Computer {
    pub sessions: Rc<dyn ComputerSessions>,
}

impl EventEmitter<ComputerState> for Computer {}

struct Host(Entity<Computer>);

impl Global for Host {}

/// Gives the window this computer's sessions, once as the app starts.
pub fn set_computer(sessions: Rc<dyn ComputerSessions>, cx: &mut App) {
    let computer = cx.new(|_| Computer { sessions });
    cx.set_global(Host(computer));
}

pub fn computer(cx: &App) -> Option<Entity<Computer>> {
    cx.try_global::<Host>().map(|host| host.0.clone())
}

/// Tells every card how a session stands now.
pub fn computer_changed(state: ComputerState, cx: &mut App) {
    if let Some(computer) = computer(cx) {
        computer.update(cx, |_, cx| cx.emit(state));
    }
}
