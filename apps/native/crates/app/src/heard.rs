//! What the shell's services need of Althar's windows, as Electron's main reads its `BrowserWindow`s for them
//! (`AttentionHooks`): which workspace the window in front is on, so a notification isn't shown for what shows
//! already; a notification clicked, which opens its thread in the window; and how many things wait, which the edge's
//! mark shows. The services ask from their own threads; what changes the window goes to the window's thread as a
//! [`Told`], and what they read is kept here as the window's thread last said it.

use std::path::PathBuf;
use std::sync::Mutex;

use althar_client::elsewhere::store::SavedWorkspaces;
use althar_shell::attention::AttentionHooks;
use althar_shell::attention::notify::NotificationsState;

/// What the services tell the window's thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Told {
    /// A notification was clicked: the workspace's window comes forward on the thread.
    OpenThread {
        workspace: String,
        thread_id: String,
    },
    /// What the app said of itself was clicked: its window comes forward.
    Forward,
    /// How many things wait on the person.
    Waiting(u64),
    /// What Settings says of the system changed: whether it shows notifications, or refused to keep this computer awake.
    SystemSaid,
}

/// The window's side of attention.
pub struct WindowHooks {
    /// The workspace the window in front is on; none while no window of Althar's is in front.
    focused: Mutex<Option<String>>,
    told: async_channel::Sender<Told>,
    /// Where the workspaces elsewhere are saved, by the names the person gave them.
    profile: PathBuf,
}

impl WindowHooks {
    pub fn new(told: async_channel::Sender<Told>, profile: PathBuf) -> WindowHooks {
        WindowHooks {
            focused: Mutex::new(None),
            told,
            profile,
        }
    }

    /// The window in front is now on `workspace`, or none of Althar's is in front.
    pub fn focused(&self, workspace: Option<String>) {
        *self
            .focused
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = workspace;
    }
}

impl AttentionHooks for WindowHooks {
    fn focused_workspace(&self) -> Option<String> {
        self.focused
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }
    fn open_thread(&self, workspace: &str, thread_id: &str) {
        let _ = self.told.try_send(Told::OpenThread {
            workspace: workspace.to_owned(),
            thread_id: thread_id.to_owned(),
        });
    }
    fn bring_forward(&self) {
        let _ = self.told.try_send(Told::Forward);
    }
    /// The workspace's name as the person keeps it, read as it is saved now: it may have been renamed since it opened.
    fn workspace_name(&self, workspace_id: &str) -> Option<String> {
        let saved = SavedWorkspaces::new(&self.profile).list().ok()?;
        saved
            .into_iter()
            .find(|one| one.id == workspace_id)
            .map(|one| one.name)
    }
    /// Updates hear it from the services themselves; the window shows nothing of it yet.
    fn working(&self, _now: bool) {}
    fn waiting(&self, count: u64) {
        let _ = self.told.try_send(Told::Waiting(count));
    }
    fn notifications(&self, _state: &NotificationsState) {
        let _ = self.told.try_send(Told::SystemSaid);
    }
    fn awake_refused(&self, _refused: bool) {
        let _ = self.told.try_send(Told::SystemSaid);
    }
}

#[cfg(test)]
mod tests {
    use althar_client::elsewhere::model::{Reach, RemoteWorkspace, SshTarget};

    use super::*;

    #[test]
    fn tells_the_windows_thread_of_a_click_and_of_what_waits_and_reads_what_is_in_front() {
        let (told, hearing) = async_channel::unbounded();
        let hooks = WindowHooks::new(told, PathBuf::new());
        assert_eq!(hooks.focused_workspace(), None);
        hooks.focused(Some("local".into()));
        assert_eq!(hooks.focused_workspace().as_deref(), Some("local"));
        hooks.open_thread("local", "thr_1");
        hooks.waiting(3);
        assert_eq!(
            hearing.try_recv(),
            Ok(Told::OpenThread {
                workspace: "local".into(),
                thread_id: "thr_1".into()
            })
        );
        assert_eq!(hearing.try_recv(), Ok(Told::Waiting(3)));
        // Settings, open on them, says these as they change.
        hooks.awake_refused(true);
        assert_eq!(hearing.try_recv(), Ok(Told::SystemSaid));
    }

    #[test]
    fn names_a_workspace_elsewhere_as_the_person_keeps_it() {
        let (told, _hearing) = async_channel::unbounded();
        let profile = tempfile::tempdir().unwrap();
        let hooks = WindowHooks::new(told, profile.path().to_owned());
        assert_eq!(hooks.workspace_name("1"), None);
        let one = SavedWorkspaces::new(profile.path())
            .save(&RemoteWorkspace {
                id: format!("remote_{}", "1".repeat(32)),
                name: "Mac mini".into(),
                workspace_id: format!("home_{}", "1".repeat(32)),
                reach: Reach::Ssh {
                    ssh: SshTarget {
                        target: "mini.example".into(),
                        ..SshTarget::default()
                    },
                },
            })
            .unwrap();
        assert_eq!(hooks.workspace_name(&one.id).as_deref(), Some("Mac mini"));
    }
}
