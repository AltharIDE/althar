//! The shell of Althar's native app: what Electron's main process does outside the window (docs/plans/native.md,
//! "Processes"), with no window of its own: the runtime's host ([`runtime`]), Althar's runtime started on the Node the
//! app ships, spoken to over a pipe, and each window's connection to its API; and the system's services the app and its
//! screens call directly: the app's preferences, attention outside the window, the keyring, the runtime's process as
//! main watches it, quitting, updates, diagnostics and Report a problem; and [`services`], which starts them around the
//! runtime as main does.

pub mod attention;
pub mod diagnostics;
pub mod edge;
pub mod links;
pub mod net;
pub mod places;
pub mod preferences;
pub mod quit;
pub mod report;
pub mod runtime;
pub mod runtime_process;
pub mod services;
pub mod system;
pub mod updates;
pub mod windows;
pub mod workspaces;
