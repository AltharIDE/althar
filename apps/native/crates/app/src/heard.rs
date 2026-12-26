//! What the shell's services need of Althar's windows, as Electron's main reads its `BrowserWindow`s for them
//! (`AttentionHooks`): which workspace the window in front is on, so a notification isn't shown for what shows
//! already; a notification clicked, which opens its thread in the window; and how many things wait, which the edge's
//! mark shows. The services ask from their own threads; what changes the window goes to the window's thread as a
//! [`Told`], and what they read is kept here as the window's thread last said it.

use std::sync::Mutex;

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
    /// The count on the Dock: every workspace's things waiting, none while the person has it off.
    Badge(u64),
    /// What Settings says of the system changed: whether it shows notifications, or refused to keep this computer awake.
    SystemSaid,
}

/// What names a workspace elsewhere, by the id it is saved under.
type NameOf = Box<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// The window's side of attention.
pub struct WindowHooks {
    /// The workspace the window in front is on; none while no window of Althar's is in front.
    focused: Mutex<Option<String>>,
    told: async_channel::Sender<Told>,
    /// A workspace elsewhere's name, by the id it is saved under.
    name_of: NameOf,
}

impl WindowHooks {
    pub fn new(
        told: async_channel::Sender<Told>,
        name_of: impl Fn(&str) -> Option<String> + Send + Sync + 'static,
    ) -> WindowHooks {
        WindowHooks {
            focused: Mutex::new(None),
            told,
            name_of: Box::new(name_of),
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
        #[cfg(feature = "test-hooks")]
        if althar_shell::caught::away() {
            return None;
        }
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
    fn workspace_name(&self, workspace_id: &str) -> Option<String> {
        (self.name_of)(workspace_id)
    }
    /// Updates hear it from the services themselves; the window shows nothing of it yet.
    fn working(&self, _now: bool) {}
    fn waiting(&self, count: u64) {
        let _ = self.told.try_send(Told::Waiting(count));
    }
    fn badge(&self, count: u64) {
        let _ = self.told.try_send(Told::Badge(count));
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
    use super::*;

    #[test]
    fn tells_the_windows_thread_of_a_click_and_of_what_waits_and_reads_what_is_in_front() {
        let (told, hearing) = async_channel::unbounded();
        let hooks = WindowHooks::new(told, |id| {
            (id == "remote_1").then(|| "hetzner-01".to_owned())
        });
        assert_eq!(
            hooks.workspace_name("remote_1").as_deref(),
            Some("hetzner-01")
        );
        assert_eq!(hooks.workspace_name("remote_2"), None);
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
        hooks.bring_forward();
        assert_eq!(hearing.try_recv(), Ok(Told::Forward));
    }
}
