//! Althar's store in Rust: a profile's SQLite database, opened as the TypeScript runtime opens it
//! (`packages/persistence-sqlite`), so either runtime opens a profile the other made, and never one the other holds.
//!
//! - **Opening** ([`Store::open`]): the maintenance marker, the database's canonical path (a regular file with one
//!   link), the exclusive lock on its `.owner` file for the store's whole life ([`OpenError::DatabaseInUse`] while
//!   another runtime, in either language, holds it), then the database itself, held in exclusive locking mode while it
//!   migrates.
//! - **Migrations** ([`migrations`]): the TypeScript store's own, embedded as the SQL its generator writes
//!   (`packages/persistence-sqlite/sql`), run in one transaction with foreign keys off, then `foreign_key_check`, then
//!   on, and recorded in `schema_migrations` as `@effect/sql`'s migrator records them. A copy comes first
//!   ([`backups`]), and a store whose schema is newer than this build's is refused.
//! - **The writer** ([`Store::write`]): one thread, one connection, each transaction a synchronous closure, so nothing
//!   awaits inside one.
//! - **The readers** ([`Store::read`]): two lanes, one for what the person waits on and one for the rest, each a thread
//!   with a read-only connection of its own, eight statements in flight and thirty-two held.
//!
//! - **The ledger** ([`ledger`]): what every write goes through: rows and their revisions, facts, the client feed with
//!   what caused each change, commands' receipts and their digests ([`json`]).
//! - **States** ([`states`]): each state with a lifecycle, written by its own module and nowhere else.
//!
//! No work logic lives here: the cloud's sync service can link it as the runtime does (the plan's 1.10).
#![deny(unsafe_code)]
#![warn(missing_docs)]

pub mod backups;
pub mod dump;
mod error;
mod files;
#[cfg(feature = "heard")]
pub mod heard;
pub mod json;
pub mod ledger;
mod maintenance;
pub mod migrations;
mod open;
mod owner;
mod readers;
pub mod states;
mod writer;

pub use error::{OpenError, StoreError};
pub use ledger::{Cause, Change, Envelope, Fact, Ledger, Making, Set, WriteError, Writing};
pub use maintenance::MAINTENANCE_SUFFIX;
pub use migrations::{MIGRATIONS_TABLE, Migration};
pub use open::{Clock, Location, Options, PREPARED, Store};
pub use readers::{Lane, Version};
pub use rusqlite;
