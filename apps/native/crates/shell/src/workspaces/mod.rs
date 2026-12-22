//! Workspaces elsewhere, as the shell serves them (Electron's apps/desktop/src/main/workspaces/): what is secret, a
//! device's key and the key the person's window signs with as a workspace's owner, sealed with the keyring; and what
//! runs programs or reaches the network for them: setting a workspace up over SSH or in WSL, updating it, making the
//! window its owner, finding and checking a release, adding a worker, and WSL's distros on this PC. The connections
//! themselves, and what the app knows of each workspace, are the client's (`althar_client::elsewhere`).
//!
//! - [`run`]: OpenSSH's programs and wsl.exe run to their end, deadline or cancel, on the thread that asks.
//! - [`credentials`]: the connection-keys folder, each key sealed with the keyring (`althar_client::elsewhere::ports::Keys`).
//! - [`release`]: the althar-host release a workspace or a worker is set up from, checked against the pinned keys.
//! - [`owner`]: the person's window made the owner of a workspace it sets up or updates over SSH (`claim-owner`).
//! - [`update`]: a workspace updated from its window, over SSH or through wsl.exe.
//! - [`wsl`]: WSL's distros on this PC, the keepers that keep one running, and its folders as Windows reaches them.
//! - [`transports`]: what reaches a workspace elsewhere: OpenSSH's bridge, as the SSH account's socket or as the
//!   workspace's owner, and a paired workspace's TLS and WebSocket, each run off the window's thread.
//! - [`setup`]: a workspace set up over SSH, or in a WSL distro, one at a time for the whole app.
//! - [`editors`]: this computer's editors opening a workspace's files over SSH or WSL, by their links.
//! - [`workers`]: a worker added over SSH from Settings › Computers, and an agent's sign-in there.
//! - [`worker_snapshot`]: a task's files copied from its worker to a folder here.

pub mod credentials;
pub mod editors;
pub mod owner;
pub mod release;
pub mod run;
pub mod setup;
pub mod transports;
pub mod update;
pub mod worker_snapshot;
pub mod workers;
pub mod wsl;
