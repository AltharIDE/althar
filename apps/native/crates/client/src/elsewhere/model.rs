//! What the app knows of workspaces elsewhere, as the window and the shell share it (apps/desktop/src/workspaces/
//! workspaces.ts and workers.ts): the workspaces saved, how each is reached, how its connection stands, what Manage
//! workspaces draws, a workspace being set up and a worker being added. Each keeps the JSON shape Electron's Althar wrote
//! and read, so homes.json, a setup kept across a restart and every value a window is told read the same in both.

use std::collections::BTreeMap;

use althar_contract::ClientIdentity;
use althar_contract::transport::https::HttpsTarget;
use althar_contract::transport::ssh::SshTarget;
use althar_contract::transport::wsl::WslTarget;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// How a saved workspace is reached: a server over SSH, a workspace paired over HTTPS, or a distro in WSL on this PC.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Reach {
    Ssh { ssh: SshTarget },
    Https { https: HttpsTarget },
    Wsl { wsl: WslTarget },
}

/// A workspace saved on this computer (homes.json): its own id here (`remote_` and 32 hex), its name as the person gave
/// it, the workspace's id (`home_…`), and how it's reached. Connection settings only: no key, token or secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteWorkspace {
    pub id: String,
    pub name: String,
    pub workspace_id: String,
    #[serde(flatten)]
    pub reach: Reach,
}

impl RemoteWorkspace {
    pub fn kind(&self) -> WorkspaceKind {
        match self.reach {
            Reach::Ssh { .. } => WorkspaceKind::Ssh,
            Reach::Https { .. } => WorkspaceKind::Https,
            Reach::Wsl { .. } => WorkspaceKind::Wsl,
        }
    }

    pub fn ssh(&self) -> Option<&SshTarget> {
        match &self.reach {
            Reach::Ssh { ssh } => Some(ssh),
            _ => None,
        }
    }

    pub fn https(&self) -> Option<&HttpsTarget> {
        match &self.reach {
            Reach::Https { https } => Some(https),
            _ => None,
        }
    }

    pub fn wsl(&self) -> Option<&WslTarget> {
        match &self.reach {
            Reach::Wsl { wsl } => Some(wsl),
            _ => None,
        }
    }
}

/// How a window reaches its workspace, besides this computer's own runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceKind {
    Ssh,
    Https,
    Wsl,
}

/// The workspace a window is on: this computer's, or one elsewhere.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum WindowWorkspace {
    Local,
    Ssh { workspace: RemoteWorkspace },
    Https { workspace: RemoteWorkspace },
    Wsl { workspace: RemoteWorkspace },
}

impl WindowWorkspace {
    /// A saved workspace, as a window is put on it.
    pub fn of(workspace: RemoteWorkspace) -> WindowWorkspace {
        match workspace.kind() {
            WorkspaceKind::Ssh => WindowWorkspace::Ssh { workspace },
            WorkspaceKind::Https => WindowWorkspace::Https { workspace },
            WorkspaceKind::Wsl => WindowWorkspace::Wsl { workspace },
        }
    }

    /// The saved workspace, where it's one elsewhere.
    pub fn workspace(&self) -> Option<&RemoteWorkspace> {
        match self {
            WindowWorkspace::Local => None,
            WindowWorkspace::Ssh { workspace }
            | WindowWorkspace::Https { workspace }
            | WindowWorkspace::Wsl { workspace } => Some(workspace),
        }
    }

    /// How it's keyed in an overview: `local`, or the workspace's id.
    pub fn key(&self) -> String {
        self.workspace().map_or_else(
            || "local".to_owned(),
            |workspace| workspace.workspace_id.clone(),
        )
    }
}

/// Where a workspace is set up or checked: a server over SSH, or a distro in WSL.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SetupTarget {
    Wsl(WslTarget),
    Ssh(SshTarget),
}

impl SetupTarget {
    /// What a setup or a check says it is at: the SSH target as typed, or the distro's name.
    pub fn name(&self) -> &str {
        match self {
            SetupTarget::Wsl(wsl) => &wsl.distro,
            SetupTarget::Ssh(ssh) => &ssh.target,
        }
    }

    pub fn is_wsl(&self) -> bool {
        matches!(self, SetupTarget::Wsl(_))
    }
}

/// How a workspace's connection stands, as a window shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConnectionState {
    Local,
    Connecting,
    Connected,
    Disconnected,
}

impl ConnectionState {
    /// How it ranks where several windows are on one workspace: the best of them is how the workspace stands.
    pub fn rank(self) -> u8 {
        match self {
            ConnectionState::Local => 3,
            ConnectionState::Connected => 2,
            ConnectionState::Connecting => 1,
            ConnectionState::Disconnected => 0,
        }
    }
}

/// A workspace as a window on it sees it: which it is, how its connection stands, who it took the connection for, and
/// what stopped it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceState {
    pub current: WindowWorkspace,
    pub connection: ConnectionState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<ClientIdentity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

impl WorkspaceState {
    pub fn local() -> WorkspaceState {
        WorkspaceState {
            current: WindowWorkspace::Local,
            connection: ConnectionState::Local,
            identity: None,
            problem: None,
        }
    }
}

/// A distro WSL has on this PC: its name, its WSL version (a workspace needs 2), whether it's running, and whether it's
/// the one `wsl` opens.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WslDistro {
    pub name: String,
    pub version: u8,
    pub running: bool,
    pub default: bool,
}

/// WSL on this PC: whether it's installed, and its distros, the default first; tools' own left out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WslLook {
    pub installed: bool,
    pub distros: Vec<WslDistro>,
}

/// A folder the person picked or dropped that is in a WSL distro, reached through Windows: by an id the app holds its
/// path by, the distro, its name, and where it is in the distro as the person knows the place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WslFolder {
    pub id: String,
    pub distro: String,
    pub name: String,
    #[serde(rename = "where")]
    pub place: String,
}

/// What a pairing code says before it's used: where its workspace is, and whether it's reached away from there too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingInfo {
    pub origin: String,
    pub workspace_id: String,
    pub expires_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relayed: Option<bool>,
}

/// A workspace found where the person pointed, as a check found it, held for a few minutes by its id for the window to
/// save or open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckedWorkspace {
    pub check_id: String,
    pub workspace_id: String,
    pub host_device_id: String,
    pub api_version: i64,
    pub version: String,
    /// Where it was found: the SSH target as typed, or the distro's name.
    pub target: String,
}

/// What `althar-host status --json` says, read over SSH or in a distro: the contract's.
pub use althar_contract::transport::stdio::HostStatus;

/// One of this computer's MCP servers, as a window on a workspace is told of it: its name, and the variables it reads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerHere {
    pub name: String,
    pub reads: Vec<String>,
}

/// A skill the person added on this computer from GitHub: its name, where it came from, the commit they approved, and
/// its files' hash then.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnSkill {
    pub name: String,
    pub repo: String,
    pub subpath: String,
    pub sha: String,
    pub tree_hash: String,
}

/// A project on a workspace, as a window on it last read it: what Manage workspaces draws it by.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceProject {
    pub id: String,
    pub name: String,
    /// Its ink, one of the contract's `Inks`.
    pub ink: String,
    /// Tasks under way there; known only while a window on the workspace is connected, else 0.
    pub working: u32,
    /// What waits on the person there, as its board counts it; the same.
    pub yours: u32,
    /// Where its repositories' code is: told by this computer's own window only, while it's open; never kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remotes: Option<Vec<WorkspaceProjectRemote>>,
}

/// A project's repository on its code host: the host's address and the repository's path on it, the product where
/// Althar knows it, and its page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceProjectRemote {
    pub url: String,
    pub product: Option<String>,
    pub host: String,
    pub path: String,
}

/// Where a workspace's projects stand: read now by a connected window on it (live), or as one last read them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceProjects {
    pub live: bool,
    pub list: Vec<WorkspaceProject>,
}

/// What the app knows of every workspace, for the chip's menu and Manage workspaces: the saved ones, how each that a
/// window is on stands (by `local` or a workspace's id), the projects on each, and when each saved one was last opened
/// (by its saved id, in milliseconds since the epoch).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspacesOverview {
    pub workspaces: Vec<RemoteWorkspace>,
    pub windows: BTreeMap<String, ConnectionState>,
    pub projects: BTreeMap<String, WorkspaceProjects>,
    pub opened: BTreeMap<String, i64>,
}

/// Setting a workspace up over SSH, or in a WSL distro: its steps in order.
pub const SETUP_STEPS: [&str; 6] = ["reach", "look", "get", "setup", "start", "identity"];

/// Going, waiting on the person's word for its host key, stopped on a trouble, paused, reconnecting, or set up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SetupPhase {
    Running,
    Trust,
    Failed,
    Stopped,
    Reconnecting,
    Done,
}

/// Bytes come over so far, of a whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub bytes: u64,
    pub total: u64,
}

/// A server's key seen for the first time, for the person to trust.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostKey {
    pub host: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub fingerprint: String,
}

/// What a server is, as looked over.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupFacts {
    pub arch: String,
    #[serde(rename = "freeKiB")]
    pub free_kib: u64,
    pub git: bool,
}

/// The workspace a setup made, as the server said once it was done.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupIdentity {
    pub workspace_id: String,
    pub host_device_id: String,
}

/// A workspace being set up over SSH or in a WSL distro, one at a time for the whole app, kept across a restart.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceSetup {
    /// Where it's being set up, now: `althar@host` once Althar made that user for a root login, or a distro.
    pub target: SetupTarget,
    pub phase: SetupPhase,
    /// The step it's on, by its index in `SETUP_STEPS`: those before it are done.
    pub at: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<Progress>,
    /// Sent from this computer, as the server couldn't download it.
    pub upload: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_key: Option<HostKey>,
    /// What stopped it: a code the window words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facts: Option<SetupFacts>,
    /// Logged in as root: Althar made the workspace its own user, althar.
    pub made_user: bool,
    /// The command that keeps it running after the last logout, where lingering is off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linger: Option<String>,
    /// The distro was restarted with systemd on, as the person asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub systemd: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<SetupIdentity>,
    /// What it ran and what the server said, to show.
    pub log: Vec<String>,
}

/// What the person does to a setup.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SetupAction {
    Trust,
    Stop,
    Resume,
    Upload,
    Dismiss,
    Systemd,
}

/// What updating a workspace to the newest release changes: nothing but the release, its data's format, or an API this
/// app doesn't speak.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceUpdateCheck {
    pub from: String,
    pub to: String,
    pub change: UpdateChange,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateChange {
    None,
    Data,
    Api,
}

/// A workspace updated from its window: the release it runs now, where it said; or nothing done, with what it changes,
/// to ask first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum WorkspaceUpdated {
    Applied {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<String>,
    },
    Confirm {
        check: WorkspaceUpdateCheck,
    },
}

/// The newest host release published, by its version: none where none is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostReleaseNews {
    pub newest: Option<String>,
}

/// Whether release `left` is newer than `right`, by their major, minor and patch.
pub fn newer(left: &str, right: &str) -> bool {
    let parts = |text: &str| -> Vec<f64> {
        text.split('.')
            .map(|part| part.parse::<f64>().unwrap_or(f64::NAN))
            .collect()
    };
    let (a, b) = (parts(left), parts(right));
    for index in 0..3 {
        let (x, y) = (
            a.get(index).copied().unwrap_or(0.0),
            b.get(index).copied().unwrap_or(0.0),
        );
        if x != y {
            return x > y;
        }
    }
    false
}

/// Adding a worker over SSH: its steps in order.
pub const WORKER_STEPS: [&str; 6] = ["reach", "look", "get", "enroll", "start", "check"];

/// An agent the worker has, and whether it is signed in there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerAgent {
    pub id: String,
    pub name: String,
    pub signed_in: bool,
}

/// The worker's check of itself: whether its agents' sandbox starts, and each signed-in agent started once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerCheck {
    pub sandbox: WorkerSandbox,
    pub agents: Vec<CheckedAgent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed: Option<SandboxAllowed>,
}

/// Whether a worker's sandbox starts, and where not, why, with the command an administrator runs to let it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WorkerSandbox {
    Starts {
        starts: True,
    },
    Fails {
        starts: False,
        problem: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fix: Option<String>,
    },
}

/// `true`, alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct True;
/// `false`, alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct False;

macro_rules! literal_bool {
    ($name:ident, $value:literal) => {
        impl Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_bool($value)
            }
        }
        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                if bool::deserialize(deserializer)? == $value {
                    Ok($name)
                } else {
                    Err(serde::de::Error::custom(concat!(
                        "not ",
                        stringify!($value)
                    )))
                }
            }
        }
    };
}
literal_bool!(True, true);
literal_bool!(False, false);

/// A signed-in agent, as the worker's check started it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckedAgent {
    pub id: String,
    pub name: String,
    pub signed_in: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// What came of allowing the sandbox with sudo, where it was tried.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SandboxAllowed {
    NeedsAdministrator,
    SandboxStillFails,
    SandboxUnfixable,
}

/// What one of the workspace's addresses gave the worker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WorkerReachResult {
    Answered,
    NoAnswer,
    Refused,
    NoRoute,
    NoName,
    NotHome,
    Rejected,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerReachTried {
    pub address: String,
    pub result: WorkerReachResult,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerOwnNetwork {
    pub addresses: Vec<String>,
    pub tailscale: bool,
}

/// Whether a worker reaches its workspace, as the worker found it: each address with what came back, and its network.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerReach {
    pub tried: Vec<WorkerReachTried>,
    pub own: WorkerOwnNetwork,
}

/// What asking a worker over SSH whether it reaches its workspace came to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum WorkerReachFound {
    Reach { reach: WorkerReach },
    Unknown,
    Off,
    Elsewhere,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkerPhase {
    Running,
    Trust,
    Enroll,
    Failed,
    Done,
}

/// What stopped a worker's setup, by its code, with SSH's or the worker's own last words where it said.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerProblem {
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
}

/// The workspace a worker is being added to: the one whose window started its setup, and the only one that signs its key.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupWorkspace {
    /// Which it is, as the app keeps its workspaces (`Workspace::id`).
    pub id: String,
    /// As its window names it.
    pub name: String,
}

/// A worker being added over SSH, one at a time for the whole app.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerSetup {
    pub target: SshTarget,
    pub workspace: SetupWorkspace,
    pub name: String,
    pub phase: WorkerPhase,
    pub at: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<Progress>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_key: Option<HostKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<WorkerProblem>,
    /// The worker's own public key, SPKI DER, base64url: what its workspace signs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facts: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sending: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worker_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agents: Option<Vec<WorkerAgent>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<WorkerCheck>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checking: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reach: Option<WorkerReachFound>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reaching: Option<bool>,
    pub log: Vec<String>,
}

/// What the person, or the window's workspace, does to a worker's setup.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum WorkerSetupAction {
    Trust,
    /// What the window's workspace gave once it signed the worker's key (the contract's `WorkerGrant`).
    Enroll {
        grant: Value,
    },
    Stop,
    Again,
    Unsigned {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        said: Option<String>,
    },
    Dismiss,
    Check,
    Sandbox,
    Reach {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        addresses: Option<Vec<String>>,
    },
}

/// An agent's sign-in on a worker, as its steps come.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum WorkerSignInEvent {
    Browser {
        link: Option<String>,
        paste: bool,
    },
    Getting {
        bytes: u64,
        #[serde(
            rename = "totalBytes",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        total_bytes: Option<u64>,
    },
    Terminal {
        command: String,
    },
    Device {
        code: String,
        page: String,
        minutes: u32,
    },
    Open {
        url: String,
    },
    Refused {
        message: String,
    },
    Done {
        who: Option<String>,
        plan: Option<String>,
    },
    Failed {
        message: String,
    },
    Agents {
        agents: Vec<WorkerAgent>,
    },
    Checked {
        check: WorkerCheck,
    },
}

/// Whether the newest host release can add a worker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum WorkerReleaseState {
    Ready { version: String, base: String },
    None { newest: Option<String> },
}
