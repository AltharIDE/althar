//! A workspace in a WSL distro on this PC, as Electron's main and its transport have it (`main/workspaces/wsl`,
//! `packages/transport-node/src/wsl`): `wsl.exe` runs the distro's althar-host as its user, whose stdio is the bridge
//! to the workspace, as OpenSSH's is for a server. No key, no host key, no network: WSL itself is the way in, and only
//! this Windows user's `wsl.exe` reaches their distros.
//!
//! - [`arguments`]: `wsl.exe`'s literal arguments, the environment it is run in, and what it says read as text and as
//!   WSL's own troubles.
//! - [`bridge`]: `wsl.exe` started on them, its stdio the workspace's.
//! - [`distros`]: the distros on this PC, from the registry, and which run.
//! - [`paths`]: a Windows path (`\\wsl.localhost\Ubuntu\home\you`) named as a folder in a distro.
//! - [`keeper`]: one quiet process a distro, so WSL doesn't stop it under a workspace while Althar is open.
//! - [`setup`]: the setup's pieces that touch the distro's own files and scripts.
//!
//! Everything but starting `wsl.exe` is held by tests on every platform. No test reaches a real distro: CI's Windows
//! has none, so the bridge is held as far as a stand-in for `wsl.exe`.

pub mod arguments;
pub mod bridge;
pub mod distros;
pub mod keeper;
pub mod paths;
pub mod setup;
