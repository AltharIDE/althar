//! What the welcome keeps (the renderer's `features/start/welcome.ts`). Whether its tour has been seen on this computer,
//! so a first screen shown again, once every project is gone, starts at the agents; and whether the door before it has
//! been passed: used here with no account, or signed in.
//!
//! Whether it is on show, over the project made on its way, is the screen's own (`screen::StartScreen`): it lives as long
//! as the window does.

use crate::state::Saved;

const TOURED: &str = "althar.toured";
const DOOR: &str = "althar.door";

/// Whether the tour has been seen on this computer.
pub fn toured(saved: &Saved) -> bool {
    saved.get(TOURED).as_deref() == Some("1")
}

/// The tour is over, finished or skipped: it is left out from now on.
pub fn mark_toured(saved: &Saved) {
    saved.set(TOURED, "1");
}

/// Whether the door before the welcome has been passed on this computer. Once it has, a first screen shown again starts at
/// the welcome; the account is in Settings.
pub fn door_passed(saved: &Saved) -> bool {
    saved.get(DOOR).as_deref() == Some("1")
}

/// The door is passed: the welcome goes on, and the door is left out from now on.
pub fn mark_door_passed(saved: &Saved) {
    saved.set(DOOR, "1");
}
