//! The computers work runs on, as several screens read them (the renderer's `shared/computers`), as far as it is ported:
//! how hard the workspace's works ([`load`]), how many agents run at once on it ([`places`]), its workers
//! ([`workers`]), what the person changes of them ([`worker_presses`]) and their updates ([`worker_updates`]); each read
//! again while something shows it ([`polled`]). What the app asks one over SSH ([`worker_host`]): its check and whether
//! it reaches its workspace ([`worker_check`], in words [`worker_reach`]), and an agent's sign-in there
//! ([`worker_sign_in`]).

#[cfg(feature = "views")]
pub mod load;
pub mod places;
pub mod polled;
pub mod worker_check;
pub mod worker_host;
pub mod worker_presses;
#[cfg(feature = "views")]
pub mod worker_reach;
pub mod worker_sign_in;
pub mod worker_updates;
#[cfg(feature = "views")]
pub mod workers;
