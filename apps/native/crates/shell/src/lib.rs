//! The shell of Althar's native app: what Electron's main process does today outside the window (docs/plans/native.md,
//! "Processes"). For now, the runtime's host ([`runtime`]): Althar's runtime, started on the Node the app ships, spoken
//! to over a pipe, and each window's connection to its API.

pub mod runtime;
