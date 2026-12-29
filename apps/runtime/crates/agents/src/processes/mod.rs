//! An agent's process, which Althar owns (`provider-adapters/src/processes`): the environment it is given, a temporary
//! folder of its own, its start in a tree Althar reaches whole, and its stop.

mod command;
mod environment;
mod owned;
mod removal;

pub(crate) use command::{Given, Ran, in_home, run_to_end};
pub(crate) use environment::sha256;
pub use environment::{child_environment, environment_digest};
pub use owned::{
    Capture, CapturedFrame, Direction, Exited, Owned, ProcessExit, Processes, SpawnOptions,
    StderrReading, StderrTail, Told,
};
pub use removal::{RemoveFailed, clean_up, remove_fully};
