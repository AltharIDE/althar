//! Tasks' folders in the person's repositories (packages/runtime/src/workspace/worktrees): the person's checkout as a
//! Local task takes it, worktrees made room for and removed, what a task changed, and the code its agent names.
//!
//! Git and the disk are asked here outside any transaction, and nothing here holds one.

use std::path::{Path, PathBuf};

use althar_agents::paths::normalize;
use althar_agents::system::System;

pub mod base_again;
pub mod bases_found;
pub mod bring_back;
pub mod checkouts;
pub mod code;
pub mod coordinator_folder;
pub mod copies;
pub mod cut_short;
pub mod diff_lines;
pub mod diffs;
pub mod file_bytes;
pub mod first_write;
pub mod hunks;
pub mod line_comments;
pub mod local;
pub mod making;
pub mod new_files;
pub mod other_tasks;
pub mod other_tasks_words;
pub mod removal;
pub mod repair;
pub mod repair_words;
pub mod restored;
pub mod review_copy;
pub mod room;
pub mod task_findings;

/// A path named from a folder, whole, as `path.resolve` says it.
fn resolved(from: &Path, named: &str) -> PathBuf {
    let whole = normalize(System::here(), &from.join(named).to_string_lossy());
    // Only the root ends in its slash.
    Path::new(&whole).components().collect()
}

/// Work on the disk, off the threads that answer; none where it was stopped before it was done.
pub async fn on_disk<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    tokio::task::spawn_blocking(work).await.ok()
}

/// The parts of what git lists with a NUL after each.
fn split(listed: &str) -> impl Iterator<Item = &str> {
    listed.split('\0').filter(|part| !part.is_empty())
}
