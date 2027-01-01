//! A task's folder set up as it is made and torn down as it goes: its words, held to the TypeScript's, and what is on the
//! disk and still runs after, however it ends.

#[path = "../common/mod.rs"]
mod common;

#[cfg(unix)]
mod copies;
#[cfg(unix)]
mod folders;
#[cfg(unix)]
mod recording;
#[cfg(unix)]
mod safely;
mod words;
#[cfg(unix)]
mod yard;
