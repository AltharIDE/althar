//! Althar's git, run as commands: packages/runtime/src/kit/git, and the hooks folder a lead's git runs
//! (packages/runtime/src/policy/rules/pushGuard.ts), ported with the same arguments, environment, answers and words.
//!
//! `Git` runs them, through the kit's spawner. Nothing asks the person anything, no hook of a repository's runs, and in a
//! copy made to read someone else's code no config but the copy's own is read (`environment`). A repository is not to be
//! trusted: what its config, its attributes and its refs' names can make git do is held here, and in the tests by name.

#![warn(missing_docs)]

pub mod address;
pub mod checkouts;
pub mod commits;
pub mod environment;
pub mod failure;
pub mod files;
pub mod forks;
pub mod identity;
pub mod index;
mod js;
pub mod kept;
pub mod mending;
mod paths;
pub mod push_guard;
pub mod redact;
pub mod ref_stamps;
pub mod remotes;
pub mod rules;
mod runner;
pub mod said;
pub mod same_content;
pub mod sign_in;
pub mod ssh_hosts;
pub mod stands_on;
pub mod submodules;
pub mod worktree_links;

pub use failure::{GitFailed, GitFailure};
pub use js::by_language;
pub use paths::resolve;
pub use runner::{Git, Outcome, Parts, RunsAs, git_in};
pub use sign_in::Target;
