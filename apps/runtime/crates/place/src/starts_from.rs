//! Where a task's work starts in a repository (packages/runtime/src/workspace/projects/startsFrom.ts; ADR-093, DEV-171),
//! as making its worktree, its branches and its runs read it.

use std::path::Path;

use althar_domain::ChangeTarget;
use althar_git::Git;
use althar_git::forks::{Fork, parent_remote};
use althar_git::remotes::Which;

/// A remote, and the branch on it, or a branch here by the same name where it has none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Start {
    pub remote: String,
    pub base: String,
}

/// The fork a repository's clone is here, read from its remotes; none where it has no clone here, or isn't one.
pub async fn fork_at(git: &Git, path: Option<&Path>) -> Option<Fork> {
    let remotes = git.named_remotes(path?, Which::Fetch).await.ok()?;
    git.forks().fork_of(&remotes)
}

/// Where a task starts in a repository: the branch it works toward, else its default branch; for a fork whose work goes
/// to the repository it came from, on that repository, its default branch there unless it works toward another.
pub async fn start_of(
    git: &Git,
    repository: &Path,
    base: Option<&str>,
    change_target: Option<ChangeTarget>,
    toward: Option<&str>,
) -> Start {
    // From the repository it was forked from, by whatever name the clone has it; one the clone hasn't as a remote, from
    // origin.
    let upstream = match change_target {
        Some(ChangeTarget::Upstream | ChangeTarget::UpstreamBranch) => {
            let fork = fork_at(git, Some(repository)).await;
            parent_remote(fork.as_ref()).map(str::to_owned)
        }
        _ => None,
    };
    let base = match (toward, &upstream) {
        (Some(toward), _) => toward.to_owned(),
        (None, Some(upstream)) => git.default_branch(repository, upstream).await,
        (None, None) => base.unwrap_or("main").to_owned(),
    };
    let remote = upstream.unwrap_or_else(|| "origin".to_owned());
    Start { remote, base }
}
