//! What an agent may do without asking the person, read from its request: the pure rules of packages/runtime/src/policy,
//! as the TypeScript has them (docs/plans/native/runtime.md, 1.2). [`decide`] answers for a task's lead, [`reader`] for a
//! role that only reads; [`always`] says what an "always" answer keeps, [`irreversible`] what can't be taken back, and
//! [`git_runs`] which git a command runs. [`shell`] reads a command line into what a shell would run, and [`mcp`] what a
//! call to one of the person's own servers does. How a request reads to a person is here too: a line at a glance
//! ([`shell::short_command`]), a tool's name in plain words ([`tools`]) and a question's headline ([`questions`]).
//!
//! Beside a request's: what a lead's sandbox lets through from the start ([`reach`], from the tools' places in
//! [`tool_places`]), the guard its git runs ([`push_guard`]), which paths a push would send ([`repository_guard`]), and
//! what each call of the workspace's API needs from a member of an organization ([`call_access`]).
//!
//! Nothing here runs a process, waits or reads the store. What the rules look up on the disk (where a link leads, whether
//! a folder is there, a stash's record) they ask of a [`system::Disk`], which a test may give; [`system::LocalDisk`] is
//! this computer's. The rest of the computer, its home, its temp folder and the folder it works in, is a
//! [`system::Machine`]. What git says comes through [`push_guard::Git`], or is read from what the caller had it print;
//! the only files written are the guard's own, in the folder a caller gives it.
//!
//! A wrong "allow" here is a hole, so what can't be read is never let through further than the TypeScript lets it. A line
//! that would take hours to read, or the whole stack, runs out of [`effort::Effort`] and is refused, as the TypeScript
//! refuses it, and nothing a person or an agent writes makes the rules panic.
//!
//! JavaScript's own meanings are kept on purpose, in `js`: what is a space or a letter, how case folds, how a text is
//! measured. The TypeScript's regular expressions are written there as it writes them (`js::pattern`), each held to be
//! readable by a test, and those the `regex` crate can't read, with a lookahead or a part made as they run, are scanners
//! where they are met. All of it is held to the TypeScript by vectors, written by its own tests
//! (packages/runtime/tests/support/heldRules.ts).
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod always;
pub mod call_access;
mod code_host;
pub mod commands;
pub mod context;
pub mod decide;
pub mod effort;
mod git;
pub mod git_runs;
pub mod hosts;
pub mod irreversible;
mod js;
pub mod json;
mod kinds;
pub mod mcp;
mod named;
pub mod paths;
mod places;
mod programs;
pub mod push_guard;
pub mod questions;
pub mod reach;
pub mod reader;
pub mod repository_guard;
pub mod request;
pub mod shell;
pub mod system;
pub mod tool_places;
pub mod tools;

pub use kinds::AS_ROOT_REASON;
pub use named::matches_pattern;
pub use places::{SECRET_PLACES, cd_target, sandbox_secrets, secret_command_reason};
