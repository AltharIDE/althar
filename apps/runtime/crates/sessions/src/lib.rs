//! The runtime's sessions layer, as far as it is ported: what a session's agent is told, what is said to it, what of a
//! session needs no agent running, and the sessions themselves.

pub mod briefs;
pub mod goals;
pub mod input;
pub mod lead_choice;
pub mod never_started;
pub mod out_of_usage;
pub mod reading;
pub mod retries;
pub mod sessions;
pub mod siblings;
pub mod stalls;
pub mod stand_in;
pub mod state;
pub mod team_lead;
#[cfg(feature = "testing")]
pub mod testing;
pub mod thread_place;
pub mod turning_off;
pub mod turns;
pub mod worker_wait;
