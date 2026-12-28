//! Where a task's branch starts, found again (packages/runtime/src/workspace/worktrees/baseAgain.ts). A task's worktree
//! records the commit its branch started from, and what it publishes, reviews and counts is read from there. A history
//! rewrite (git filter-repo, say, stripping build output or a leaked secret) gives every commit a new id and prunes the
//! old: the recorded commit is no longer in the repository, and every `base..HEAD` git is asked for fails. Its base is then
//! found again, as the branch's merge base with the branch it works toward, and the thread says so (DEV-312). The branch is
//! left as it is.

use std::path::Path;

use althar_domain::ChangeTarget;
use althar_git::Git;
use althar_git::forks::parent_remote;
use althar_git::remotes::Which;
use althar_kit::js::patterns;

patterns! {
    /// A commit's full hash.
    SHA = new(r"^[0-9a-f]{40,64}$");
}

/// What a worktree's base is found again by.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recorded {
    pub base_commit: String,
    pub base_ref: Option<String>,
    /// The branch its work goes into, by name (`main`).
    pub toward: Option<String>,
    /// For a fork: where its pull requests open, as publishing reads it.
    pub change_target: Option<ChangeTarget>,
}

/// Where a worktree's branch starts now, and toward what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub base: String,
    pub toward: String,
    /// The recorded base isn't in the repository any more.
    pub gone: bool,
}

async fn is_commit(git: &Git, path: &Path, name: &str) -> i64 {
    let commit = format!("{name}^{{commit}}");
    let args = ["rev-parse", "--verify", "-q", &commit];
    git.outcome(path, args).await.code
}

/// The refs the branch a worktree works toward is known by here, on the repository its next pull request opens on, as
/// publishing chooses it: a fork's parent, where the project sends a fork's work there, else the remote it started from
/// (`origin/main`, as its recorded base ref names it); and as Althar last fetched it for a next pull request. The branch
/// here only where neither is. Never another remote's of the same name, such as the fork's where its work goes upstream now,
/// which may hold the task's own commits already.
async fn toward_refs(git: &Git, path: &Path, recorded: &Recorded) -> (String, Vec<String>) {
    let started = recorded.base_ref.as_deref().unwrap_or_default();
    let (remote, branch) = match started.split_once('/') {
        Some((remote, branch)) => (Some(remote), branch),
        None => (None, started),
    };
    let name = recorded.toward.as_deref().unwrap_or(branch);
    if name.is_empty() {
        return (String::new(), Vec::new());
    }
    let named = git.named_remotes(path, Which::Fetch).await;
    let fork = git.forks().fork_of(&named.unwrap_or_default());
    let goes_upstream = matches!(
        recorded.change_target,
        Some(ChangeTarget::Upstream | ChangeTarget::UpstreamBranch)
    );
    let upstream = parent_remote(fork.as_ref()).filter(|_| goes_upstream);
    let theirs = upstream
        .or(remote)
        .map(|remote| format!("refs/remotes/{remote}/{name}"));
    let mut found = Vec::new();
    for there in theirs
        .into_iter()
        .chain([format!("refs/althar/base/{name}")])
    {
        if is_commit(git, path, &there).await == 0 {
            found.push(there);
        }
    }
    let here = format!("refs/heads/{name}");
    if found.is_empty() && is_commit(git, path, &here).await == 0 {
        found.push(here);
    }
    (name.to_owned(), found)
}

/// Where a worktree's branch starts now: its merge base with the branch it works toward, the oldest where its refs say
/// otherwise, so it is never past a commit any of them lacks: counting too much of the branch as its own still opens its
/// pull request, which the host reads against its target, where counting too little would open none. Only where its recorded
/// base is gone, unless `always`. None where it needn't move, or git can't say (it shares no history with any, or failed).
pub async fn base_found_again(
    git: &Git,
    path: &Path,
    recorded: &Recorded,
    always: bool,
) -> Option<Found> {
    // Gone says so by 1; more is git failing, which isn't taken for gone.
    let found = is_commit(git, path, &recorded.base_commit).await;
    if found != 1 && !(always && found == 0) {
        return None;
    }
    let (toward, refs) = toward_refs(git, path, recorded).await;
    let mut met: Vec<String> = Vec::new();
    for there in &refs {
        let one = git.outcome(path, ["merge-base", "HEAD", there]).await;
        if one.is_ok() && SHA.test(&one.stdout) && !met.contains(&one.stdout) {
            met.push(one.stdout);
        }
    }
    let base = match met.as_slice() {
        [] => return None,
        [only] => only.clone(),
        // Where those meet: the oldest, as one is behind the other.
        several => {
            let args = ["merge-base", "--octopus"].into_iter();
            let all = args.chain(several.iter().map(String::as_str));
            let oldest = git.outcome(path, all).await;
            (oldest.is_ok() && SHA.test(&oldest.stdout)).then_some(oldest.stdout)?
        }
    };
    (base != recorded.base_commit).then_some(Found {
        base,
        toward,
        gone: found == 1,
    })
}
