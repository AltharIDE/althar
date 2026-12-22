//! The workspace a window is on, as the screens that read its computer name it (`windowWorkspace.ts`): this computer by
//! its own name, or a workspace of its own by its name (studio), whose load, agents and workers are that workspace's.
//! What a window on it may do differs too: adding, changing and removing workers is for the workspace's own operator (a
//! window over SSH or through WSL, which reaches it as its operator) or this computer's own window, as pairing a device
//! is; a window on a device paired over the network may not, and isn't offered either.

use althar_client::elsewhere::model::Reach;
use althar_client::{HERE, Workspace};
use althar_contract::{Call, ClientRole, ConnectionInfo, calls};
use althar_words::words;

use super::holds::can_call;
use crate::shared::words::device;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowWorkspace {
    /// As the person knows it: This Mac, or studio.
    pub name: String,
    /// A workspace of its own, set up there with althar-host, rather than the workspace in this app.
    pub standalone: bool,
    /// Whether this window may add the workspace's workers, pick their projects and take them out.
    pub can_manage_workers: bool,
    /// It may not because the workspace runs an older Althar, which lets no window over SSH manage its workers.
    pub older_workspace: bool,
    /// Whether this window may pair phones with the workspace and take them off, as its workspace says.
    pub can_pair: bool,
}

/// A saved workspace elsewhere, as the window's workspace is one: its name, and whether it is reached as its operator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Away {
    pub name: String,
    pub operator: bool,
}

impl Away {
    pub fn of(workspace: &althar_client::elsewhere::model::RemoteWorkspace) -> Away {
        Away {
            name: workspace.name.clone(),
            operator: matches!(workspace.reach, Reach::Ssh { .. } | Reach::Wsl { .. }),
        }
    }
}

/// The window's workspace: this computer's own, else what is saved of the one it is on (`away`, none before the app says
/// which) and what the connection says it may do (`info`).
pub fn window_workspace(
    here: bool,
    away: Option<&Away>,
    info: Option<&ConnectionInfo>,
) -> WindowWorkspace {
    if here {
        return WindowWorkspace {
            name: device().This.to_owned(),
            standalone: false,
            can_manage_workers: true,
            older_workspace: false,
            can_pair: true,
        };
    }
    let removes = calls::RemoveWorker::RULES;
    let socket = info.is_none_or(|info| info.identity.role == ClientRole::Socket);
    let operator = away.is_some_and(|away| away.operator);
    let taken = info
        .and_then(|info| info.calls.as_ref())
        .map_or(removes.socket, |calls| {
            calls.iter().any(|call| call == removes.tag)
        });
    let can_manage_workers = !socket || (operator && taken);
    WindowWorkspace {
        // Before the app says which: never this computer.
        name: away.map_or_else(
            || {
                words()
                    .app
                    .connections
                    .window_workspace
                    .this_workspace
                    .to_owned()
            },
            |away| away.name.clone(),
        ),
        standalone: true,
        can_manage_workers,
        older_workspace: info.is_some() && socket && operator && !can_manage_workers,
        can_pair: info.is_some() && can_call(info, calls::GetPhoneAccess::RULES.tag),
    }
}

/// [`window_workspace`], as the workspace's own connection stands.
pub fn workspace_of(workspace: &Workspace, away: Option<&Away>) -> WindowWorkspace {
    let client = workspace.calls().client();
    let info = client.as_ref().and_then(|client| client.info());
    window_workspace(workspace.id == HERE, away, info)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn info(calls: Option<&[&str]>) -> ConnectionInfo {
        let mut info = json!({
            "apiVersion": 1, "appVersion": "1.0.0", "hostDeviceId": "dev_1", "positions": { "logs": [], "workspaceId": "ws_1" },
            "identity": { "actorId": "p", "deviceId": "d", "role": "socket", "workspaceId": "ws_1" },
        });
        if let Some(calls) = calls {
            info["calls"] = json!(calls);
        }
        serde_json::from_value(info).unwrap()
    }

    fn on(operator: bool, info: &ConnectionInfo) -> WindowWorkspace {
        let away = Away {
            name: "studio".into(),
            operator,
        };
        window_workspace(false, Some(&away), Some(info))
    }

    #[test]
    fn manages_workers_here_and_as_its_operator_never_on_a_paired_device() {
        let here = window_workspace(true, None, None);
        assert!(here.can_manage_workers && here.can_pair && !here.standalone);
        let takes = info(Some(&["RemoveWorker"]));
        assert!(on(true, &takes).can_manage_workers);
        let paired = on(false, &takes);
        assert!(!paired.can_manage_workers && !paired.older_workspace && !paired.can_pair);
        // An older workspace lets no window over SSH manage its workers, and its window says so.
        let older = on(true, &info(Some(&["GetPhoneAccess"])));
        assert!(!older.can_manage_workers && older.older_workspace && older.can_pair);
    }

    #[test]
    fn is_never_this_computer_before_the_app_says_which_it_is() {
        let unnamed = window_workspace(false, None, None);
        assert!(unnamed.standalone && unnamed.name != device().This);
    }
}
