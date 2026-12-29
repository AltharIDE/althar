//! A task's card, worked out whole from what the store says of it and what git says of its worktrees (`standingFor`,
//! packages/runtime/src/read/queries/standing.ts).

pub mod asked;
mod branches;
mod card;
mod checks;
mod conflict;
mod errand_words;
mod errands;
pub mod facts;
pub mod line;
mod links;
mod local;
pub mod on_board;
mod on_git;
mod parts;
mod pull_page;
mod reviews;
mod runs;
mod stands;
mod stops;
mod task;
mod team;
mod trees;
mod unshipped;
#[cfg(test)]
mod vectors;

use althar_rt_store::ReadError;
use rusqlite::Connection;

use crate::Reading;

pub use runs::{BeforeStart, before_start};

/// Whether a task without an open or merged pull request has nothing on any of its branches, nor changes not committed:
/// asked of git, so through [`crate::Queries::read_cards`].
pub fn built_nothing(
    connection: &Connection,
    reading: &Reading,
    task_id: &str,
) -> Result<bool, ReadError> {
    let now = reading.clock.now_millis();
    let facts = facts::Facts::new(connection, &reading.instance, now, &reading.asked, true);
    branches::nothing_built(&facts, task_id)
}

/// Whether a task's branches have commits after its last pull request merged or closed, in none yet: asked of git, as
/// [`built_nothing`] is.
pub fn has_unshipped(
    connection: &Connection,
    reading: &Reading,
    task_id: &str,
) -> Result<bool, ReadError> {
    let now = reading.clock.now_millis();
    let facts = facts::Facts::new(connection, &reading.instance, now, &reading.asked, true);
    Ok(branches::unshipped(&facts, task_id)?.commits > 0)
}

/// How long after a turn of a task's ended the next is taken to be starting.
const BETWEEN_AGENTS: i64 = 30_000;
