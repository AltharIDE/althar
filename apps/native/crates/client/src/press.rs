//! A press (docs/plans/native.md, "The data layer"; docs/decisions/foundations.md, "The UI is instant"): a command the
//! window sends, and what it shows of the store until what the command caused arrives. It is the only way a screen
//! sends a command (`Workspace::press`), so every command a screen sends shows its result in the frame it is pressed,
//! as the renderer's `synced.press({ commandId, edits }, send)` does.
//!
//! The window names what it makes: a press's command id is made with it, and both its command and what it shows are
//! made from that id, so the change that names the command lets go of exactly what it showed.

use althar_contract::Call;
use althar_store::store::{Edit, Press as StorePress};

/// A press of the command `C`: what it sends, and what it shows until what it caused arrives.
pub struct Press<C: Call> {
    command_id: String,
    command: C::Payload,
    edits: Vec<Edit>,
}

impl<C: Call> Press<C> {
    /// A press: its command and what it shows, each made with the id the window names the command by.
    pub fn new(
        command: impl FnOnce(&str) -> C::Payload,
        edits: impl FnOnce(&str) -> Vec<Edit>,
    ) -> Press<C> {
        let command_id = command_id();
        Press {
            command: command(&command_id),
            edits: edits(&command_id),
            command_id,
        }
    }

    pub fn command_id(&self) -> &str {
        &self.command_id
    }

    pub fn command(&self) -> &C::Payload {
        &self.command
    }

    /// What the store holds of it, and what goes to the workspace.
    pub(crate) fn into_parts(self) -> (StorePress, C::Payload) {
        (
            StorePress {
                command_id: self.command_id,
                edits: self.edits,
            },
            self.command,
        )
    }
}

/// A command's id, as the window's client makes one (`newCommandId`): `cmd_` and a random UUID without its dashes.
pub fn command_id() -> String {
    format!("cmd_{}", uuid::Uuid::new_v4().simple())
}

/// A project's id made before the project is (`newProjectId`): `proj_` and a UUIDv7 of 32 hex digits, so ids sort by when
/// they were made, and the mark drawn from it is the mark it gets.
pub fn new_project_id() -> String {
    format!("proj_{}", uuid::Uuid::now_v7().simple())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_a_command_as_the_window_does() {
        let id = command_id();
        assert!(id.starts_with("cmd_"));
        assert_eq!(id.len(), 4 + 32);
        assert!(id[4..].chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(id, command_id());
    }
}
