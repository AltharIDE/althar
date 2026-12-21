//! Workspaces elsewhere: on a server over SSH, paired over HTTPS, or in a WSL distro on this PC (Electron's
//! apps/desktop/src/main/workspaces/, without its processes). Each saved workspace is one of [`Workspaces`](crate::Workspaces),
//! by its saved id, with one connection of its own however many windows show it, made in this process over the
//! contract's transports; what it says needs the person, its pictures and its files are read through that same
//! connection. What is secret (a device's key, the key a window signs with as a workspace's owner) stays with the
//! shell, which hands a connection only something that signs.
//!
//! - [`model`]: what the window and the shell share, in the JSON shape Electron's Althar kept.
//! - [`controller`]: which workspace each window follows, and how its connection stands.
//! - [`cancel`]: a cancel the work hears.
//! - [`store`]: the workspaces saved on this computer, in homes.json.
//! - [`ports`]: what it needs from outside the client: the shell's keys, the contract's transports, the system.

pub mod cancel;
pub mod controller;
pub mod model;
pub mod ports;
pub mod store;
