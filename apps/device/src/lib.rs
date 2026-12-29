//! A task's own phone: `althar-device` gives each task a simulator, puts its app there, reads and drives it, and lets
//! go of it. The runtime runs one and asks it over its pipes, a JSON line a request ([`wire`]); which task has which
//! simulator, and how many run at once, are [`devices`]'; what starts and drives one is a [`devices::Platform`], of
//! which [`ios`] is the first.

pub mod devices;
pub mod ios;
pub mod program;
pub mod serve;
pub mod wire;
