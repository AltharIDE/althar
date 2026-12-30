//! Commits that only bring a task's base branch in, as a merge of main that settles no conflict does (packages/runtime/src/
//! workflow/conflicts/baseOnly.ts): never the task's work, so they start no review and no round, and go up to its open pull
//! request as they are. New work is measured by the task's change against its base, from where its branch forks off it, not by
//! counting commits since the pull request's head: a merge of main brings a dozen commits and none of them is the task's. A
//! merge that settled a conflict, or any commit of the task's own, is its work. Where git can't say, it is the task's work too.

use std::collections::HashSet;
use std::path::Path;

use althar_git::Git;

fn lines(listed: &str) -> impl Iterator<Item = &str> {
    listed.split('\n').filter(|line| !line.is_empty())
}

/// Each of the base branch's refs this computer has, as a commit, once: as Althar fetched it, as the worktree started, its own.
async fn tips_of(git: &Git, path: &Path, refs: &[String]) -> Vec<String> {
    let mut tips: Vec<String> = Vec::new();
    for named in refs {
        let named = format!("{named}^{{commit}}");
        let found = git
            .outcome(path, ["rev-parse", "--verify", "-q", &named])
            .await;
        if found.is_ok() && !found.stdout.is_empty() && !tips.contains(&found.stdout) {
            tips.push(found.stdout);
        }
    }
    tips
}

/// Whether a commit's tree is git's clean merge of two others.
pub(crate) async fn is_clean_merge(git: &Git, path: &Path, commit: &str, of: [&str; 2]) -> bool {
    let [one, other] = of;
    let merging = ["merge-tree", "--write-tree", "--no-messages", one, other];
    let made = git.outcome(path, merging).await;
    if !made.is_ok() {
        return false;
    }
    let named = format!("{commit}^{{tree}}");
    let tree = git
        .outcome(path, ["rev-parse", "--verify", "-q", &named])
        .await;
    tree.is_ok() && made.stdout.split('\n').next() == Some(tree.stdout.as_str())
}

/// Whether `head` is exactly `from` with the base brought in, as of `tip`: its tree is git's clean merge of `from` and the base
/// commit the branch now forks from. The task's change against its base is then what it was, carried over by git and nothing
/// more. Trees, not diffs: a changed binary, or an edit moved between two like lines, makes another tree.
async fn carried_over(git: &Git, path: &Path, from: &str, head: &str, tip: &str) -> bool {
    let fork = git.outcome(path, ["merge-base", tip, head]).await;
    fork.is_ok()
        && !fork.stdout.is_empty()
        && is_clean_merge(git, path, head, [from, &fork.stdout]).await
}

/// Of the commits from `from` to `head`, the task's own: those the base branch doesn't have, by hash or by patch (one
/// cherry-picked there counts as its), and merges that aren't git's clean merge of their parents, as one that settled a
/// conflict. `tips` are the base branch's; a commit counts only where none has it. None where git can't list them.
async fn own_of(
    git: &Git,
    path: &Path,
    from: &str,
    head: &str,
    tips: &[String],
) -> Option<Vec<String>> {
    let range = format!("{from}..{head}");
    let listed = git.outcome(path, ["rev-list", "--no-merges", &range]).await;
    let merges = git
        .outcome(path, ["rev-list", "--merges", "--parents", &range])
        .await;
    if !listed.is_ok() || !merges.is_ok() {
        return None;
    }
    let mut own: Vec<&str> = lines(&listed.stdout).collect();
    for tip in tips {
        let (range, not) = (format!("{tip}...{head}"), format!("^{from}"));
        let args = [
            "rev-list",
            "--no-merges",
            "--right-only",
            "--cherry-pick",
            &range,
            &not,
        ];
        let lacks = git.outcome(path, args).await;
        if lacks.is_ok() {
            let missing: HashSet<&str> = lines(&lacks.stdout).collect();
            own.retain(|commit| missing.contains(commit));
        }
    }
    let mut own: Vec<String> = own.into_iter().map(str::to_owned).collect();
    for merge in lines(&merges.stdout) {
        let commits: Vec<&str> = merge.split(' ').collect();
        let settled = match commits[..] {
            [merge, one, other] => !is_clean_merge(git, path, merge, [one, other]).await,
            _ => true,
        };
        if settled {
            own.extend(commits.first().map(|&merge| merge.to_owned()));
        }
    }
    Some(own)
}

/// As `own_of`, by the base branch's refs: with none git knows, every commit is the task's own.
pub async fn own_commits(
    git: &Git,
    path: &Path,
    from: &str,
    head: &str,
    refs: &[String],
) -> Option<Vec<String>> {
    own_of(git, path, from, head, &tips_of(git, path, refs).await).await
}

/// Whether the commits from `from` to `head` only bring the base branch in (`refs`), with nothing of the task's own: `head` is
/// git's clean merge of `from` and the base it now forks from, by any of the base's refs, or none of the commits is its own.
/// Not where nothing says so, as where git knows none of the refs.
pub async fn only_base(git: &Git, path: &Path, from: &str, head: &str, refs: &[String]) -> bool {
    if from == head {
        return false;
    }
    let tips = tips_of(git, path, refs).await;
    for tip in &tips {
        if carried_over(git, path, from, head, tip).await {
            return true;
        }
    }
    !tips.is_empty()
        && own_of(git, path, from, head, &tips)
            .await
            .is_some_and(|own| own.is_empty())
}
