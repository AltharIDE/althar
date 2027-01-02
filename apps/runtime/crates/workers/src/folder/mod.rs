//! What of a task's checkout goes to a worker and comes back from one (packages/runtime/src/api/workerWorkspace/workerFolder.ts).

pub mod canvases;
pub mod copy;
mod landing;
mod sends;

pub use landing::{GitState, Sent, accept_patch, changes_in, held_commits, keep_aside};
pub use sends::{From, Limits, Prepared, prepare_folder, prepare_refs, published_of};

use std::path::Path;
use std::time::Duration;

use althar_git::{GitFailed, GitFailure};

/// Long enough to bundle a large project's whole history, as a worker's first send of it does.
const BUNDLES_WITHIN: Duration = Duration::from_mins(30);
/// Long enough to take in a large checkpoint from a worker: its commits, or a patch of large files.
const APPLIES_WITHIN: Duration = Duration::from_mins(10);

/// A refusal of Althar's own, in words to show.
fn refused(cwd: &Path, args: &[&str], reason: impl Into<String>) -> GitFailed {
    GitFailed::from(GitFailure {
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        cwd: cwd.to_owned(),
        reason: Some(reason.into()),
        ..GitFailure::default()
    })
}

/// What git listed, each ending in NUL.
fn listed(raw: &str) -> Vec<String> {
    let paths = raw.split('\0').filter(|path| !path.is_empty());
    paths.map(str::to_owned).collect()
}

/// A path as an argument of git's.
fn said(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}
