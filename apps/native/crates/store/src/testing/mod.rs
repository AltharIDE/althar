//! What the tests of a client stand on (`@althar/client-store/testing`, ported): a workspace in small
//! (`FakeWorkspace`), objects in its shape, the store kept in memory as a test reads it, random numbers from a seed,
//! and an executor and a clock the test steps.

mod fake_workspace;
mod memory_kept;
mod objects;
mod random;
mod runtime;

pub use fake_workspace::{ChangeOptions, FakeWorkspace, Fault, Gate};
pub use memory_kept::MemoryKept;
pub use objects::{
    BoardTask, board_task, kept_object, listed_project, message, object, own_card, question,
    task_card, words_of,
};
pub use random::Random;
pub use runtime::{Handle, TestRuntime};
