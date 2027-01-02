//! What repairs a worktree whose link to its repository broke, for the worktrees under a folder (`mendingUnder` in
//! packages/runtime/src/kit/git/git.ts). The runtime sets one for its worktrees, which knows where each one's repository
//! is.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures_util::future::BoxFuture;

use crate::paths;
use crate::runner::Git;

/// Repairs the worktree a folder is in: whether a command that failed `since` (by the clock, in milliseconds) should run
/// again, as one it repaired, or that was repaired after the command started. It repairs with `Git::repair_worktree`,
/// never a command that would come back to it.
pub type Mender = Arc<dyn Fn(PathBuf, i64) -> BoxFuture<'static, bool> + Send + Sync>;

/// Each folder's mender, by the folder its worktrees are under, in the order the folders came.
#[derive(Clone, Default)]
pub(crate) struct Menders(Arc<Mutex<Vec<(PathBuf, Mender)>>>);

impl Menders {
    fn lock(&self) -> MutexGuard<'_, Vec<(PathBuf, Mender)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Repairs the worktree `cwd` is in, where a mender knows it: whether it did.
    pub(crate) async fn mend(&self, cwd: &Path, since: i64) -> bool {
        let at = paths::resolve(cwd, "");
        let mender = self
            .lock()
            .iter()
            .find(|(within, _)| at.starts_with(within))
            .map(|(_, mender)| mender.clone());
        match mender {
            Some(mender) => mender(at, since).await,
            None => false,
        }
    }
}

/// A mender set for a folder's worktrees, until it is dropped.
#[must_use = "the mender goes as this is dropped"]
pub struct Mending {
    menders: Menders,
    within: PathBuf,
    mender: Mender,
}

impl Drop for Mending {
    fn drop(&mut self) {
        self.menders.lock().retain(|(within, mender)| {
            !(*within == self.within && Arc::ptr_eq(mender, &self.mender))
        });
    }
}

impl Git {
    /// Has `mender` repair the worktrees under `within` until what this gives is dropped. A folder has one at a time:
    /// another set for it takes its place.
    pub fn mending_under(&self, within: &Path, mender: Mender) -> Mending {
        let menders = self.shared.menders.clone();
        let within = paths::resolve(within, "");
        {
            let mut all = menders.lock();
            match all.iter_mut().find(|(folder, _)| *folder == within) {
                Some((_, there)) => *there = mender.clone(),
                None => all.push((within.clone(), mender.clone())),
            }
        }
        Mending {
            menders,
            within,
            mender,
        }
    }
}
