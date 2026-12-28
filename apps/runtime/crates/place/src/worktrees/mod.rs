//! Tasks' folders in the person's repositories (packages/runtime/src/workspace/worktrees): the person's checkout as a
//! Local task takes it, worktrees made room for and removed, what a task changed, and the code its agent names.
//!
//! Git and the disk are asked here outside any transaction, and nothing here holds one.

pub mod base_again;
pub mod checkouts;
pub mod code;
pub mod coordinator_folder;
pub mod copies;
pub mod diff_lines;
pub mod diffs;
pub mod file_bytes;
pub mod hunks;
pub mod new_files;
pub mod other_tasks;
pub mod other_tasks_words;
pub mod removal;
pub mod review_copy;
pub mod room;
pub mod task_findings;

/// Work on the disk, off the threads that answer; none where it was stopped before it was done.
pub async fn on_disk<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    tokio::task::spawn_blocking(work).await.ok()
}

/// The parts of what git lists with a NUL after each.
fn split(listed: &str) -> impl Iterator<Item = &str> {
    listed.split('\0').filter(|part| !part.is_empty())
}
