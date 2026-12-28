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
mod step_words;
mod stops;
mod task;
mod team;
mod trees;
mod unshipped;
#[cfg(test)]
mod vectors;

/// How long after a turn of a task's ended the next is taken to be starting.
const BETWEEN_AGENTS: i64 = 30_000;
