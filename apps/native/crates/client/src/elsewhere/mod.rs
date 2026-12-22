//! Workspaces elsewhere: on a server over SSH, paired over HTTPS, or in a WSL distro on this PC (Electron's
//! apps/desktop/src/main/workspaces/). Each saved workspace is one of [`Workspaces`](crate::Workspaces), by its saved
//! id, with one connection of its own however many windows show it, made in this process over the contract's
//! transports; what it says needs the person is heard through that same connection, and its windows read its pictures
//! and files through it as they read anything else. What is secret (a device's key, the key a window signs with as a
//! workspace's owner) stays with the shell, which hands a connection only something that signs.
//!
//! Not ported, as nothing here needs them: the utility process each connection ran in (`process.ts`'s forking and its
//! messages), the custom protocol a window read pictures and files by (`pictures.ts`), and Electron's IPC for a
//! worker's preview and a copy of its files (`workerMain.ts`, `workerSnapshot.ts`, `workerWorkspace.ts`), which the
//! window's own screens will do through its workspace's client.
//!
//! - [`attention`]: what a workspace says needs the person, heard on this computer as its own runtime's is.
//! - [`servers`]: this computer's own MCP servers, added to a workspace after the person chooses them in a system dialog.
//! - [`model`]: what the window and the shell share, in the JSON shape Electron's Althar kept.
//! - [`connections`]: one connection for each saved workspace a window follows, and what each window is told of it.
//! - [`dialing`]: a workspace as it is dialed, through Althar's relay only while the account is on.
//! - [`controller`]: which workspace each window follows, and how its connection stands.
//! - [`approvals`]: a paired workspace's security-key confirmations, on a page in the person's browser.
//! - [`cancel`]: a cancel the work hears.
//! - [`glances`]: what Manage workspaces draws each workspace by, kept across launches.
//! - [`pairing`]: a workspace paired by its code, its key made and sealed before the exchange.
//! - [`store`]: the workspaces saved on this computer, in homes.json.
//! - [`ports`]: what it needs from outside the client: the shell's keys, the contract's transports, the system.

pub mod approvals;
pub mod attention;
pub mod cancel;
pub mod connections;
pub mod controller;
pub mod dialing;
pub mod glances;
pub mod model;
pub mod pairing;
pub mod ports;
pub mod servers;
pub mod store;
