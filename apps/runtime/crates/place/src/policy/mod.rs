//! What an agent is told and allowed (packages/runtime/src/policy): a project's rules by revision, how its repositories
//! name branches and titles, what their reviewers are told, and the calls an agent asks for.

pub mod answers;
pub mod bots;
pub mod conventions;
pub mod git_says;
pub mod names;
pub mod permissions;
pub mod questions;
pub mod review_instructions;
pub mod revisions;
pub mod rules;
pub mod tally;
pub mod worked_out;
