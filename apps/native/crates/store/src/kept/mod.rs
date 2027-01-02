//! Where a client keeps the store between runs: the port a client gives it, and the store kept in memory.

mod in_memory;
#[allow(clippy::module_inception)]
mod kept;

pub use in_memory::KeptInMemory;
pub use kept::{Kept, KeptError};
