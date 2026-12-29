//! The agents the person runs and what they have at each (packages/runtime/src/agents). What an agent is, how its command
//! is started and what it says is `althar-agents`'; here is what Althar keeps of it, and what it makes of the two.

pub mod reaching;

/// Work that waits on the disk, off the threads that answer. It isn't background work: whoever asked waits for it.
pub(crate) async fn off_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    match tokio::task::spawn_blocking(work).await {
        Ok(done) => done,
        Err(failed) => std::panic::resume_unwind(failed.into_panic()),
    }
}
