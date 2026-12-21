//! A workspace reached through a program's stdio, OpenSSH's or wsl.exe's (`@althar/transport-node`'s `ssh/ssh.ts` and
//! `ssh/bridgeProtocol.ts`): what its `althar-host status --json` says, and its `connect-stdio` bridge, whose first frame
//! says who the workspace took the connection for, or that it opened the way for the owner's window to sign in itself.

use serde::{Deserialize, Serialize};

/// What `althar-host status --json` says, as a host of any release prints it: its workspace's id under the key it had
/// before, `homeId`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostStatus {
    #[serde(rename = "homeId")]
    pub workspace_id: String,
    pub host_device_id: String,
    pub api_version: i64,
    pub version: String,
}
