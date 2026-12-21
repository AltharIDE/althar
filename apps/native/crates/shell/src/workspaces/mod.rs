//! Workspaces elsewhere than this computer's own runtime, as Electron's main reaches them (`main/workspaces`). So far
//! the ones in a WSL distro on this PC ([`wsl`]); a server's, over SSH, and pairing come with the workspaces' port.

pub mod wsl;
