//! A task's card, worked out whole from what the store says of it and what git says of its worktrees (`standingFor`,
//! packages/runtime/src/read/queries/standing.ts).

pub mod asked;
pub(crate) mod branches;
pub(crate) mod card;
mod checks;
mod conflict;
mod errand_words;
mod errands;
pub mod facts;
pub mod keeping;
pub mod line;
pub(crate) mod links;
mod local;
pub mod on_board;
pub(crate) mod on_git;
mod parts;
mod pictures;
mod pull_page;
pub(crate) mod reviews;
mod runs;
mod stands;
mod stops;
mod task;
mod team;
pub(crate) mod trees;
mod unshipped;
#[cfg(test)]
mod vectors;

use althar_rt_store::ReadError;
use rusqlite::Connection;

use crate::Reading;

pub use branches::Folder;
pub use checks::{FIX_ROUNDS, FixingOn, Hands, OTHERS_WAIT, STUCK_AFTER};
pub use on_git::IN_TARGET;
pub use runs::{BeforeStart, before_start, waiting};
pub use unshipped::{AfterLast, LEFT_OUT, Shipping, after_last, commits_in};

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

/// The worktree a task's pull request is from, the task's first where the record doesn't say, and none where it was switched
/// to another change's branch, but with `left`: whether what is beneath it
/// waits for Ship is asked of git, as [`built_nothing`] is.
pub fn worktree_of(
    connection: &Connection,
    reading: &Reading,
    task_id: &str,
    url: &str,
    left: bool,
) -> Result<Option<Folder>, ReadError> {
    let now = reading.clock.now_millis();
    let facts = facts::Facts::new(connection, &reading.instance, now, &reading.asked, true);
    branches::worktree_of(&facts, task_id, url, left)
}

/// Whether what is beneath one of a task's worktrees waits for Ship, whose commits it carries: asked of git, as
/// [`built_nothing`] is.
pub fn is_held_below(
    connection: &Connection,
    reading: &Reading,
    task_id: &str,
    (folder_id, path): (&str, &std::path::Path),
) -> Result<bool, ReadError> {
    let now = reading.clock.now_millis();
    let facts = facts::Facts::new(connection, &reading.instance, now, &reading.asked, true);
    Ok(branches::held_below(&facts, task_id, folder_id, path, 0)?.is_some())
}

/// A task's worktrees that have had a pull request: how many commits they have after the last, once it merged or closed, is
/// [`commits_in`]'s to say.
pub fn shipped(
    connection: &Connection,
    reading: &Reading,
    task_id: &str,
) -> Result<Vec<Shipping>, ReadError> {
    let now = reading.clock.now_millis();
    let facts = facts::Facts::new(connection, &reading.instance, now, &reading.asked, true);
    branches::shipped(&facts, task_id)
}

/// Every worktree of the task's that writes, one that has had no pull request among them: its commits are all in none.
pub fn shipping(
    connection: &Connection,
    reading: &Reading,
    task_id: &str,
) -> Result<Vec<Shipping>, ReadError> {
    let now = reading.clock.now_millis();
    let facts = facts::Facts::new(connection, &reading.instance, now, &reading.asked, true);
    branches::shipping(&facts, task_id)
}

/// Whether a task's checks are in Althar's hands, and where those that failed stand on each open pull request it listens to,
/// from the record alone.
pub fn checks_on(
    connection: &Connection,
    reading: &Reading,
    task_id: &str,
) -> Result<(Hands, Vec<FixingOn>), ReadError> {
    let now = reading.clock.now_millis();
    let facts = facts::Facts::new(connection, &reading.instance, now, &reading.asked, false);
    Ok((
        checks::hands_of(&facts, task_id)?,
        checks::fixing_each(&facts, task_id)?,
    ))
}
