//! A host's releases, and a worker's own (apps/host/src/updates): authenticated before anything of one is used, got, and
//! unpacked where nothing in one can reach out of its folder. And an installation they are applied to: what it keeps
//! ([`store`]), how it is made ([`setup`]), what it finds ([`stage`]), and how it moves to it and back ([`controller`]).

pub mod archive;
pub mod controller;
pub mod fetch;
pub mod info;
pub mod lock;
pub mod preflight;
pub mod release;
pub mod reservation;
pub mod retention;
pub mod setup;
pub mod stage;
pub mod store;
