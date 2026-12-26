//! Computer use: a task's lead uses this computer's screen and apps for its turn, once the person has allowed it
//! (`apps/desktop/src/main/computer`). The runtime asks over its own process; the driver is a process apart
//! ([`worker`]); who may do what, and when it all stops, are [`sessions`]'; and what stays the person's on the whole
//! display is [`display`]'s.

pub mod away;
pub mod calls;
pub mod channel;
pub mod display;
#[cfg(any(test, feature = "test-hooks"))]
pub mod fake;
pub mod sessions;
#[cfg(target_os = "linux")]
pub mod stop_key;
pub mod worker;
