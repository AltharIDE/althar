//! Whether two histories hold the same work, told by what is in them rather than by their commits' ids
//! (packages/runtime/src/kit/git/sameContent.ts). A task that carries on after its pull request squash-merged has its next
//! one built on the squash's commit, its own commits cherry-picked there; a worker's copy, or a branch a lead moved by hand,
//! may still hold the same work on the history before. Those differ only in history: the same trees, the same patches. A
//! branch rewritten, or a pull request someone pushed to, differs in what it holds. Only git's own answers count: where it
//! can't say, nothing is the same.

use std::path::Path;

use crate::commits::CommitRecord;
use crate::js;
use crate::runner::Git;

/// How far back along a branch's first parents its commits are looked at for one that holds what another does.
const REACH: &str = "-n200";

/// Where a branch holds what another commit does, on another history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SameWork {
    /// The commit on the branch that holds what the other does: its tree that one's, or its patch the other's newest.
    pub from: String,
    /// The branch's commits after it, oldest first, merges and the default branch's left out: its own work past it.
    pub after: Vec<String>,
}

/// A branch's own commits made again on another history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MadeAgain {
    /// What a plain push of it would send.
    pub made: String,
    /// The commits it carries, oldest first.
    pub after: Vec<String>,
}

/// The lines git listed, without any that is empty.
fn rows(listed: &str) -> Vec<String> {
    listed
        .split('\n')
        .filter(|row| !row.is_empty())
        .map(str::to_owned)
        .collect()
}

/// A row without the mark at its start.
fn unmarked(row: &str) -> String {
    js::slice_from(row, 1)
}

impl Git {
    /// Where `head` holds all of `theirs` though `theirs` isn't in its history: the newest commit along its first parents
    /// whose tree is `theirs`'s; else, where `head`'s own commits (past `tips`, the default branch as known here) start with
    /// a copy of each commit `theirs` has of its own, patch for patch and nothing between, the last of those copies, where
    /// they make exactly the files theirs's commits make there, whitespace too. None where `theirs` is in its history
    /// (nothing parted), or `head` doesn't hold it so: something on `theirs` isn't on `head`, its copies differ from it, or
    /// something of `head`'s own sits among the copies, which no plain push could carry.
    pub async fn same_work_on(
        &self,
        cwd: &Path,
        theirs: &str,
        head: &str,
        tips: &[&str],
    ) -> Option<SameWork> {
        let args = ["merge-base", "--is-ancestor", theirs, head];
        if self.outcome(cwd, args).await.is_ok() {
            return None;
        }
        // Not known here, or not a commit: nothing can be said of it.
        let tree = self.tree_named(cwd, theirs).await?;
        let args = ["log", "--first-parent", REACH, "--format=%H %T", head];
        let line = self.outcome(cwd, args).await;
        if !line.is_ok() {
            return None;
        }
        let not: Vec<String> = tips.iter().map(|tip| format!("^{tip}")).collect();
        let not: Vec<&str> = not.iter().map(String::as_str).collect();
        for row in line.stdout.split('\n') {
            let mut words = row.split(' ');
            let (commit, of) = (
                words.next().unwrap_or_default(),
                words.next().unwrap_or_default(),
            );
            if of == tree {
                let range = format!("{commit}..{head}");
                let args = ["rev-list", "--reverse", "--no-merges", &range]
                    .into_iter()
                    .chain(not.iter().copied());
                return Some(SameWork {
                    from: commit.to_owned(),
                    after: rows(&self.git(cwd, args).await.ok()?),
                });
            }
        }
        // By patches: each of theirs's own commits copied on head, and head's own work only after the copies.
        let parted = format!("{theirs}...{head}");
        let listed = async |args: &[&str]| {
            let args = ["rev-list", "--no-merges"]
                .into_iter()
                .chain(args.iter().copied())
                .chain([parted.as_str()])
                .chain(not.iter().copied());
            let said = self.outcome(cwd, args).await;
            said.is_ok().then(|| rows(&said.stdout))
        };
        let of_theirs = listed(&["--left-only", "--topo-order", "--reverse"]).await;
        let uncopied = listed(&["--left-only", "--cherry-pick"]).await;
        let mine = listed(&["--right-only", "--cherry-mark", "--topo-order", "--reverse"]).await;
        let (of_theirs, mine) = (of_theirs?, mine?);
        if of_theirs.is_empty() || !uncopied?.is_empty() {
            return None;
        }
        let copies = mine.iter().rposition(|row| row.starts_with('='))?;
        let (copied, after) = mine.split_at_checked(copies + 1)?;
        if copied.iter().any(|row| !row.starts_with('=')) {
            return None;
        }
        let from = unmarked(copied.last()?);
        // Git's patch ids leave whitespace out: a copy is the same only where theirs's commits, made again where the copies
        // start, make its files exactly, so all that differs from theirs is what the copies were made on.
        let onto = format!("{}^", unmarked(copied.first()?));
        let of_theirs: Vec<&str> = of_theirs.iter().map(String::as_str).collect();
        let exact = self.made_again_on(cwd, &onto, &of_theirs).await?;
        if !self.same_tree(cwd, &exact, &from).await {
            return None;
        }
        Some(SameWork {
            from,
            after: after.iter().map(|row| unmarked(row)).collect(),
        })
    }

    /// A branch that holds `theirs`'s work on another history (`same_work_on`) made again on `theirs`: its own commits
    /// since, each going on cleanly. What a plain push of it would send, and the commits it carries; none where it doesn't
    /// hold it so, or a commit of its own doesn't go on cleanly. The card counts by it, and a push moves the branch to it, so
    /// the two never disagree.
    pub async fn made_onto(
        &self,
        cwd: &Path,
        theirs: &str,
        head: &str,
        tips: &[&str],
    ) -> Option<MadeAgain> {
        let SameWork { after, .. } = self.same_work_on(cwd, theirs, head, tips).await?;
        let commits: Vec<&str> = after.iter().map(String::as_str).collect();
        let made = self.made_again_on(cwd, theirs, &commits).await?;
        Some(MadeAgain { made, after })
    }

    /// `commits` made again on `onto`, in order, each with its own words, author, committer and times, signed where git
    /// signs commits here or it was; a merge as what it brought to its first parent. Nothing in a worktree or its index
    /// moves. The last commit made, or `onto` where there are none; none where one doesn't go on cleanly, so nothing is half
    /// made.
    pub async fn made_again_on(&self, cwd: &Path, onto: &str, commits: &[&str]) -> Option<String> {
        let mut tip = onto.to_owned();
        let sign = self.signs_commits(cwd).await;
        for commit in commits {
            let base = format!("{commit}^");
            let args = [
                "merge-tree",
                "--write-tree",
                "--merge-base",
                &base,
                &tip,
                commit,
            ];
            let merged = self.outcome(cwd, args).await;
            if !merged.is_ok() {
                return None;
            }
            let record = self.commit_record(cwd, commit).await.ok()?;
            if record.keeps {
                return None;
            }
            let tree = merged.stdout.split('\n').next().unwrap_or_default();
            let record = CommitRecord {
                tree: tree.to_owned(),
                ..record
            };
            let sign = sign || record.signed;
            tip = self
                .recommit(cwd, &record, &[&tip], &record.message, sign)
                .await
                .ok()?;
        }
        Some(tip)
    }

    /// The tree a commit has; none where git doesn't know it.
    async fn tree_named(&self, cwd: &Path, commit: &str) -> Option<String> {
        let tree = format!("{commit}^{{tree}}");
        let said = self
            .outcome(cwd, ["rev-parse", "--verify", "--quiet", &tree])
            .await;
        said.is_ok().then_some(said.stdout)
    }

    /// Whether two commits hold the same files: the same tree.
    pub async fn same_tree(&self, cwd: &Path, one: &str, other: &str) -> bool {
        let one = self.tree_named(cwd, one).await;
        let other = self.tree_named(cwd, other).await;
        one.is_some() && one == other
    }
}
