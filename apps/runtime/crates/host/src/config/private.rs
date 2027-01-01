//! Files only this account reads (apps/host/src/config/privateFiles.ts), on the kit's own, and where one path is in another.

use std::path::Path;

use althar_kit::files;

use super::error::Hosted;

/// Whether `path` is `root` or anywhere under it, both worked out.
pub(crate) fn is_inside(root: &Path, path: &Path) -> bool {
    path.starts_with(root)
}

/// What a private file holds, of `most` bytes at most; none where there is none.
pub(crate) fn read(path: &Path, most: usize) -> Hosted<Option<Vec<u8>>> {
    // What is missing is none, never a folder that isn't there.
    Ok(files::read_private(path, most)?)
}

/// Work on the disk, off the threads that answer.
pub(crate) async fn on_disk<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    match tokio::task::spawn_blocking(work).await {
        Ok(done) => done,
        Err(failed) => std::panic::resume_unwind(failed.into_panic()),
    }
}
