//! The computers work runs on, as several screens read them (the renderer's `shared/computers`), as far as it is ported:
//! how many agents run at once on this one ([`places`]), how hard its computer works ([`load`]), its
//! workspace's workers ([`workers`]), why one isn't connected ([`worker_reach`]) and their updates ([`worker_updates`]).

pub mod load;
pub mod places;
pub mod polled;
pub mod worker_reach;
pub mod worker_updates;
pub mod workers;
