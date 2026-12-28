//! The runtime's read layer (packages/runtime/src/read; docs/plans/native/runtime.md, 1.2 and 1.4): what each screen
//! reads, a module a screen as the TypeScript has them, and the change feed ([`feed`]).
//!
//! A read is a function on a reader's connection: [`Queries`] runs it on the lane its caller waits on, all its statements
//! in one read transaction, so everything an answer says is of one moment. (The TypeScript's statements each read what
//! was committed by then, and its answers say the feed's place from before the first, which holds here too.) The SQL is
//! the TypeScript's own, but for its parameters; where it isn't, the module says so.

pub mod attention;
pub mod automations;
pub mod board;
pub mod calls;
pub mod canvases;
pub mod card_watcher;
pub mod cards;
pub mod change;
pub mod code;
pub mod collections;
pub mod devices;
pub mod feed;
pub mod files;
pub mod finder;
pub mod home;
pub mod items;
mod json;
pub mod moved;
mod nulls;
pub mod objects;
pub mod output;
pub mod presets;
pub mod project;
pub mod projects;
pub mod rework;
pub mod search;
pub mod sent;
pub mod tasks;
pub mod worktrees;

use std::sync::Arc;

use althar_git::Git;
use althar_kit::clock::SharedClock;
use althar_rt_place::worktrees::file_bytes::HeldFiles;
use althar_rt_store::{Artifacts, Config, Cpu, Instance, Lane, ReadError, Reads};

/// A reader's connection, as a read is given it.
pub use rusqlite::Connection;

/// What a read reads beside the record: whose workspace it is, what the runtime was started with, and the time.
#[derive(Clone)]
pub struct Reading {
    pub instance: Arc<Instance>,
    pub config: Arc<Config>,
    pub clock: SharedClock,
}

/// Every screen's reads (`Queries`, packages/runtime/src/read/queries/queries.ts).
#[derive(Clone)]
pub struct Queries {
    pub reading: Reading,
    reads: Reads,
    /// Where an answer that takes the processor is made.
    pub cpu: Cpu,
    /// What a read of a worktree asks once its reader is given back.
    pub git: Git,
    /// Files read whole for the pieces asked of them.
    pub held: Arc<HeldFiles>,
}

impl Queries {
    pub fn new(reading: Reading, reads: Reads, git: Git) -> Self {
        let held = Arc::new(HeldFiles::new(reading.clock.clone()));
        Self {
            reading,
            reads,
            cpu: Cpu::default(),
            git,
            held,
        }
    }

    /// Runs a read on `lane`'s reader.
    pub async fn read<T: Send + 'static>(
        &self,
        lane: Lane,
        read: impl FnOnce(&Connection, &Reading) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, ReadError> {
        let reading = self.reading.clone();
        self.reads
            .run(lane, move |connection| read(connection, &reading))
            .await
    }

    /// Runs a read, then what reads the artifacts it found: they wait on the disk, so once the reader is given back.
    pub async fn read_kept<F: Send + 'static, T: Send + 'static>(
        &self,
        lane: Lane,
        read: impl FnOnce(&Connection, &Reading) -> Result<F, ReadError> + Send + 'static,
        kept: impl FnOnce(F, &Artifacts) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, ReadError> {
        let found = self.read(lane, read).await?;
        let config = self.reading.config.clone();
        self.cpu
            .run(lane, move || kept(found, &config.artifacts))
            .await
    }
}
