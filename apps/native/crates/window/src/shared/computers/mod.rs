//! The computers work runs on, as several screens read them (the renderer's `shared/computers`), as far as it is ported:
//! how many agents run at once on this one ([`places`]), its workspace's workers ([`workers`]), and their updates
//! ([`worker_updates`]).

pub mod chat_place;
pub mod places;
pub mod project_workers;
pub mod worker_updates;
pub mod workers;
