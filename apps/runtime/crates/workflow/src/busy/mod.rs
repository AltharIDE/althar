//! The places agents take on this computer, and the line for them (packages/runtime/src/workflow/busy/busy.ts), as far as a
//! run asks for one as it is admitted. The line itself is the runs' next part: until it is here none is free, so an admitted
//! run waits whole in Up next, and nothing of it begins.

mod look;

use althar_record::rusqlite::Connection;
use althar_rt_store::ReadError;

pub use look::Busy;

/// Whether there is room for an agent. Asked inside the transaction that writes what it said, so of two that ask at once
/// only one has the last place.
pub trait Places: Send + Sync {
    /// Whether a task's first step has a place now, or else waits for one.
    fn has_room(&self, connection: &Connection, task_id: &str) -> Result<bool, ReadError>;
}

/// No place is free, as nothing here puts an agent in one yet.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoneFree;

impl Places for NoneFree {
    fn has_room(&self, _: &Connection, _: &str) -> Result<bool, ReadError> {
        Ok(false)
    }
}
