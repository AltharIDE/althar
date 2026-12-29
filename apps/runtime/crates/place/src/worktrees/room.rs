//! Room for a task's folder, asked before git makes it or puts it back
//! (packages/runtime/src/workspace/worktrees/room.ts; ADR-056): a disk with less free than the folder's files and what its
//! setup, builds and agent need beside them refuses it with what is free and about what it needs, so the person reads
//! that, never git's "No space left on device" from halfway through a checkout. Where the disk can't be read, git says
//! what it says.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use althar_git::Git;
use althar_kit::errors::ErrorCode;
use althar_kit::files::disk_of;
use althar_kit::js;

/// What a task's folder needs free beside its files: its setup's installs and builds, and room for its agent to work.
pub const KEPT_FREE: u64 = 1024 * 1024 * 1024;

type ReadsFree = dyn Fn(&Path) -> Option<u64> + Send + Sync;

/// Reads what is free on the disk a folder that is there is on, in bytes; none where it can't be read. A test gives a disk
/// of its own.
#[derive(Clone)]
pub struct Room(Arc<ReadsFree>);

impl Default for Room {
    fn default() -> Self {
        Self(Arc::new(|path| disk_of(path).map(|disk| disk.free)))
    }
}

impl std::fmt::Debug for Room {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Room")
    }
}

/// A folder not made yet, as the nearest folder above it that is there: the disk it would be made on.
fn nearest(path: &Path) -> &Path {
    path.ancestors()
        .find(|at| at.exists())
        .unwrap_or_else(|| path.ancestors().last().unwrap_or(path))
}

/// What a commit's files take, in bytes, as a checkout writes them; 0 where git can't say.
pub async fn files_of(git: &Git, repository: &Path, commit: &str) -> u64 {
    let args = ["ls-tree", "-r", "-l", "--full-tree", commit];
    let listed = git.git(repository, args).await.unwrap_or_default();
    listed.split('\n').filter_map(size_of).sum()
}

/// `<mode> blob <object> <size>\t<path>`: a submodule's commit has `-` for its size, and takes nothing here.
fn size_of(line: &str) -> Option<u64> {
    let (about, _) = line.split_once('\t').unwrap_or((line, ""));
    let mut words = js::trim(about)
        .split(js::is_space)
        .filter(|word| !word.is_empty());
    words.nth(3)?.parse().ok()
}

impl Room {
    /// One read by `read`.
    pub fn read_by(read: impl Fn(&Path) -> Option<u64> + Send + Sync + 'static) -> Self {
        Self(Arc::new(read))
    }

    /// Refuses with `NoRoom` where the disk `folder` goes on hasn't the room for `commit`'s files from `repository` and
    /// [`KEPT_FREE`] beside them.
    pub async fn for_folder(
        &self,
        git: &Git,
        folder: &Path,
        repository: &Path,
        commit: &str,
    ) -> Result<(), Box<ErrorCode>> {
        let (read, at): (_, PathBuf) = (self.0.clone(), folder.to_owned());
        let free = tokio::task::spawn_blocking(move || read(nearest(&at))).await;
        let Ok(Some(free)) = free else {
            return Ok(());
        };
        // Measured however much is free: a commit's files can be larger than any disk's figure taken as plenty.
        let needed = files_of(git, repository, commit)
            .await
            .saturating_add(KEPT_FREE);
        if free < needed {
            return Err(Box::new(ErrorCode::NoRoom {
                free: free as f64,
                needed: needed as f64,
            }));
        }
        Ok(())
    }
}
