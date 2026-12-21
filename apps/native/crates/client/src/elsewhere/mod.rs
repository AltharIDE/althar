//! Workspaces elsewhere: on a server over SSH, paired over HTTPS, or in a WSL distro on this PC (Electron's
//! apps/desktop/src/main/workspaces/, without its processes). Each saved workspace is one of [`Workspaces`](crate::Workspaces),
//! by its saved id, with one connection of its own however many windows show it, made in this process over the
//! contract's transports; what it says needs the person, its pictures and its files are read through that same
//! connection. What is secret (a device's key, the key a window signs with as a workspace's owner) stays with the
//! shell, which hands a connection only something that signs.
//!
//! - [`attention`]: what a workspace says needs the person, heard on this computer as its own runtime's is.
//! - [`servers`]: this computer's own MCP servers, added to a workspace after the person chooses them in a system dialog.
//! - [`model`]: what the window and the shell share, in the JSON shape Electron's Althar kept.
//! - [`connections`]: one connection for each saved workspace a window follows, and what each window is told of it.
//! - [`dialing`]: a workspace as it is dialed, through Althar's relay only while the account is on.
//! - [`controller`]: which workspace each window follows, and how its connection stands.
//! - [`cancel`]: a cancel the work hears.
//! - [`glances`]: what Manage workspaces draws each workspace by, kept across launches.
//! - [`pairing`]: a workspace paired by its code, its key made and sealed before the exchange.
//! - [`store`]: the workspaces saved on this computer, in homes.json.
//! - [`ports`]: what it needs from outside the client: the shell's keys, the contract's transports, the system.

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
