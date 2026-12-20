//! What the app does around the runtime's process beside hosting it (apps/desktop/src/main/runtimeProcess/): whether the
//! computer is online, said to it as that changes ([`online`]); what needs the person, heard over a connection of the
//! app's own ([`attention`]); the app's asks and their answers ([`asks`]); and a store it can't serve, as each window
//! shows it ([`store_failure`]). Starting it, restarting it after a crash (at most three times a minute) and stopping it
//! are the runtime host's ([`crate::runtime`]).

pub mod asks;
#[cfg(unix)]
pub mod attention;
pub mod online;
pub mod store_failure;
