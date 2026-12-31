//! What of a lead's work resolves a conflict, by the branch rather than by what it said, and what of it Althar may push
//! (`unresolved`, `onlyTheResolution`, `onlyTheFix`, packages/runtime/src/workflow/conflicts/conflicts.ts): the merge, made on
//! the branch as the pull request had it, with at most the one commit the lead makes on top of it to fix what the full tests
//! found; then, should the pull request's checks fail on that, the one commit it makes on top of it when asked to fix them.
//! Anything else on the branch is the person's to push.

use std::path::Path;

use althar_git::{Git, GitFailed};

use super::words::{Conflict, Left};

/// Names git lists with `-z`, each as it is: quoted, one out of the ordinary would be no file git finds again.
pub(crate) fn names(listed: &str) -> Vec<String> {
    let names = listed.split('\0').filter(|name| !name.is_empty());
    names.map(str::to_owned).collect()
}

fn lines(listed: &str) -> Vec<&str> {
    listed.split('\n').filter(|line| !line.is_empty()).collect()
}

/// What stands in the way of a repository's conflict being resolved; none where nothing does.
pub async fn unresolved(
    git: &Git,
    worktree: &Path,
    conflict: &Conflict,
) -> Result<Option<Left>, GitFailed> {
    // Half merged: git still has the merge under way, or files it couldn't merge.
    let merge = ["rev-parse", "-q", "--verify", "MERGE_HEAD"];
    let merging = git.outcome(worktree, merge).await.is_ok();
    let unmerged = ["diff", "--name-only", "-z", "--diff-filter=U"];
    let unmerged = names(&git.git(worktree, unmerged).await?);
    if !unmerged.is_empty() {
        return Ok(Some(Left::unmerged(&unmerged)));
    }
    let of = &conflict.reference;
    if merging {
        return Ok(Some(Left {
            why: format!("The merge of {of} isn't committed."),
            uncommitted: true,
        }));
    }
    let head = git.commit_of(worktree, "HEAD").await.unwrap_or_default();
    if head.is_empty() || !git.is_under(worktree, &conflict.target, &head).await {
        return Ok(Some(Left::why(format!(
            "{of} isn't merged into the branch."
        ))));
    }
    // Committed with its markers left in: the conflict is in the commit, not settled.
    let marked = [
        "--literal-pathspecs",
        "grep",
        "-l",
        "-z",
        "-E",
        "^(<<<<<<<|>>>>>>>)( |$)",
        &head,
        "--",
    ];
    let files = conflict.files.iter().map(String::as_str);
    let looking: Vec<&str> = marked.into_iter().chain(files).collect();
    let marked = git.outcome(worktree, &looking).await;
    // 1 is git's word for none; anything else, that it couldn't look, which says nothing of them.
    if !matches!(marked.code, 0 | 1) {
        git.git(worktree, &looking).await?;
    }
    let of_head = format!("{head}:");
    let file = |name: String| {
        name.strip_prefix(&of_head)
            .map_or(name.clone(), str::to_owned)
    };
    let marked: Vec<String> = names(&marked.stdout).into_iter().map(file).collect();
    Ok((!marked.is_empty()).then(|| Left::marked(&marked)))
}

/// A commit's parents.
async fn parents_of(git: &Git, worktree: &Path, commit: &str) -> Result<Vec<String>, GitFailed> {
    let listed = git
        .git(worktree, ["rev-list", "--parents", "-n", "1", commit])
        .await?;
    Ok(listed
        .split_whitespace()
        .skip(1)
        .map(str::to_owned)
        .collect())
}

/// The resolution alone, as Althar may push it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    Merge,
    /// With the one commit after it, the fix for what the full tests found.
    MergeAndFix,
}

/// What the branch has over what it was, up to `head`, when it is the resolution alone: one merge, made on the branch as it was,
/// of the branch it conflicted with, and nothing before it, with at most one commit after it. A fix the quick checks needed is in
/// the merge, as the lead is asked. Anything else, such as more commits of other work after the merge, or another branch merged
/// in, isn't Althar's to push: none.
pub async fn only_the_resolution(
    git: &Git,
    worktree: &Path,
    conflict: &Conflict,
    head: &str,
) -> Result<Option<Made>, GitFailed> {
    let range = format!("{}..{head}", conflict.from);
    let line = git
        .git(worktree, ["rev-list", "--first-parent", &range])
        .await?;
    let (merge, made) = match lines(&line)[..] {
        [merge] if merge == head => (merge, Made::Merge),
        // The fix is a plain commit made on the merge.
        [fix, merge] if fix == head && parents_of(git, worktree, fix).await? == [merge] => {
            (merge, Made::MergeAndFix)
        }
        _ => return Ok(None),
    };
    let parents = parents_of(git, worktree, merge).await?;
    let [onto, merged] = &parents[..] else {
        return Ok(None);
    };
    // What it merged is the branch it conflicted with, as fetched: nothing of its own.
    if *onto != conflict.from || !git.is_under(worktree, merged, &conflict.target).await {
        return Ok(None);
    }
    // Nothing came in that isn't the merge, the fix, or in the branch it conflicted with.
    let brought = ["rev-list", &range, "--not", &conflict.target];
    let brought = git.git(worktree, brought).await?;
    let (mut brought, mut line) = (lines(&brought), lines(&line));
    brought.sort_unstable();
    line.sort_unstable();
    Ok((brought == line).then_some(made))
}

/// Whether what the branch has over `base`, what Althar pushed, up to `head` is the fix alone: one commit, made on it, as the
/// lead is asked to fix the checks that failed there. More than one, such as other work after the fix, isn't Althar's to push.
pub async fn only_the_fix(
    git: &Git,
    worktree: &Path,
    base: &str,
    head: &str,
) -> Result<bool, GitFailed> {
    let range = format!("{base}..{head}");
    let all = git.git(worktree, ["rev-list", &range]).await?;
    Ok(lines(&all) == [head] && parents_of(git, worktree, head).await? == [base])
}
