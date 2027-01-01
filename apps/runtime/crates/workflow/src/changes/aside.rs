//! Commits Althar makes off to the side of a person's folder, for a branch of its own (`madeAside`, `broughtIn`,
//! `settledByHand`, `pickOnto`, packages/runtime/src/workflow/changes/branchMoves.ts): in a worktree in the clone's own git
//! folder, so the folder and its branch stay as they are until all of it is there.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use althar_agents::processes::clean_up;
use althar_git::environment::Variables;
use althar_git::{Git, GitFailed};
use althar_record::Writing;
use althar_rt_store::content;
use althar_rt_store::items::{At, add_item};

use super::turns::Listening;
use crate::conflicts::base_only::is_clean_merge;
use crate::conflicts::resolution::names;
use crate::failed::Failed;

/// Where Althar makes commits off to the side, in a clone's own git folder: a folder by the worktree each is for.
const ASIDE: &str = "althar-moving";

pub(crate) fn lines(said: &str) -> Vec<String> {
    let lines = said.split('\n').filter(|line| !line.is_empty());
    lines.map(str::to_owned).collect()
}

async fn aside_in(git: &Git, path: &Path) -> Result<PathBuf, GitFailed> {
    let common = git.git(path, ["rev-parse", "--git-common-dir"]).await?;
    Ok(path.join(common).join(ASIDE))
}

/// Clears a worktree made off to the side, whatever a stop left of it: nothing but Althar's own picks is in one.
async fn clear_aside(git: &Git, path: &Path, at: &Path) {
    if !at.exists() {
        return;
    }
    let named = at.to_string_lossy();
    let removing = ["worktree", "remove", "--force", "--force", &named];
    git.outcome(path, removing).await;
    let at = at.to_owned();
    let cleaning = move || clean_up(&at, "where a next branch was made");
    let _ = tokio::task::spawn_blocking(cleaning).await;
}

/// Clears what was being made off to the side for a worktree of a clone, by the name `asides_in` gives it.
pub(super) async fn clear_aside_of(git: &Git, clone: &Path, folder_id: &str) {
    if let Ok(aside) = aside_in(git, clone).await {
        clear_aside(git, clone, &aside.join(folder_id)).await;
    }
}

/// What a stop left off to the side in a clone, each by the worktree it was for.
pub(super) async fn asides_in(git: &Git, clone: &Path) -> Vec<String> {
    let Ok(aside) = aside_in(git, clone).await else {
        return Vec::new();
    };
    let left = std::fs::read_dir(aside).into_iter().flatten().flatten();
    let names = left.map(|one| one.file_name().to_string_lossy().into_owned());
    names.collect()
}

/// How many of the files a pull request changed the commit that landed it is looked for by: it changed at least one of them.
const LANDED_BY: usize = 20;

/// Whether a commit of the default branch, or one before it there, has all of a pull request's head in it, however it was
/// merged: the head itself, or a commit whose files that head changes nothing of.
async fn has_landed(git: &Git, path: &Path, commit: &str, shipped: &str) -> bool {
    if git.is_under(path, shipped, commit).await {
        return true;
    }
    let range = format!("{commit}...{shipped}");
    let changed = git
        .outcome(path, ["diff", "--name-only", "-z", &range])
        .await;
    let files = changed.stdout.split('\0').filter(|file| !file.is_empty());
    let named = files
        .take(LANDED_BY)
        .map(|file| format!(":(top,literal){file}"));
    let range = format!("{shipped}..{commit}");
    let listing = ["rev-list", "--first-parent", "--reverse", &range, "--"];
    let listing = listing.into_iter().map(str::to_owned).chain(named);
    for one in lines(&git.outcome(path, listing).await.stdout) {
        if is_clean_merge(git, path, &one, [&one, shipped]).await {
            return true;
        }
    }
    false
}

/// The commit of the default branch (`tip`, as its host has it now) that a branch has merged in with what merged in it
/// (`shipped`, its last pull request's head); none where it has none, and its commits are to go on the default branch. One
/// merged since is as good as the newest: the branch's own is then all it has beside it, conflicts it settled included.
pub(super) async fn brought_in(
    git: &Git,
    path: &Path,
    (source, tip): (&str, &str),
    shipped: &str,
) -> Option<String> {
    if git.is_under(path, tip, source).await {
        return Some(tip.to_owned());
    }
    let met = git.outcome(path, ["merge-base", tip, source]).await.stdout;
    if met.is_empty() || git.is_under(path, &met, shipped).await {
        return None;
    }
    has_landed(git, path, &met, shipped).await.then_some(met)
}

/// The files a branch's merges settled by hand, beside what git would have made of them by itself: picking its commits would
/// leave that behind. None where every merge is git's own. One git can't make again is taken as settled by hand.
pub(super) async fn settled_by_hand(
    git: &Git,
    path: &Path,
    range: &[&str],
) -> Result<Option<Vec<String>>, GitFailed> {
    const PLAIN: [&str; 2] = ["-c", "core.quotePath=false"];
    let listing = ["rev-list", "--merges", "--parents"];
    let merges = git.git(path, [&listing, range].concat()).await?;
    let mut files = BTreeSet::new();
    let mut any = false;
    for line in lines(&merges) {
        let commits: Vec<&str> = line.split(' ').collect();
        let merge = commits[0];
        let made = match commits[1..] {
            [one, other] => {
                let merging = ["merge-tree", "--write-tree", "--no-messages", one, other];
                let made = git.outcome(path, merging).await;
                // Its conflicts end it with 1, with the tree it made of them.
                (made.code <= 1).then(|| lines(&made.stdout).swap_remove(0))
            }
            _ => None,
        };
        let beside = match &made {
            Some(made) => {
                let tree = format!("{merge}^{{tree}}");
                let beside = ["diff", "--name-only", made, &tree];
                git.git(path, PLAIN.into_iter().chain(beside)).await?
            }
            None => {
                let beside = [
                    "diff-tree",
                    "-c",
                    "-r",
                    "--name-only",
                    "--no-commit-id",
                    merge,
                ];
                git.git(path, PLAIN.into_iter().chain(beside)).await?
            }
        };
        if made.is_some() && beside.is_empty() {
            continue;
        }
        any = true;
        files.extend(lines(&beside));
    }
    Ok(any.then(|| files.into_iter().collect()))
}

/// What came of making commits off to the side: the last of them, or the files one conflicts in.
pub(super) enum Made {
    At(String),
    Conflicts(Vec<String>),
}

impl Listening {
    /// Who what Althar commits in a worktree is written as: the person, as their own git commits, or Althar where git would
    /// write no one or a test, which is said in the task's thread.
    pub(super) async fn committer_in(&self, path: &Path, to: &At) -> Result<Variables, Failed> {
        let git = &self.git;
        let who = git.committer_identity(path, git.environment()).await;
        if let Some(warning) = who.warning {
            let to = to.clone();
            let saying = move |writing: &Writing<'_>| {
                let content = content!(Notice;
                    "source" => "runtime",
                    "severity" => "warning",
                    "title" => warning,
                    "description" => None::<String>,
                );
                add_item(writing, &to, &content).map(|_| ())
            };
            self.ledger.write(None, saying).await?;
        }
        Ok(who.env)
    }

    /// Cherry-picks commits onto the worktree's HEAD, written as `who`, one by one: one whose change is there already is left
    /// out. The files they conflict in, with nothing picked left half done; none once all are on it. One git couldn't commit, as
    /// where the person's signing key is locked, fails in git's words: it is on the branch or it is said, never lost.
    pub(super) async fn pick_onto(
        &self,
        path: &Path,
        commits: &[String],
        who: &Variables,
    ) -> Result<Option<Vec<String>>, Failed> {
        let git = &self.git;
        for commit in commits {
            let picking = ["cherry-pick", commit];
            let Err(failed) = git.git_with(who.clone(), path, picking).await else {
                continue;
            };
            // As they are named, where git's own list would quote what isn't plain.
            let unmerged = ["diff", "--name-only", "--diff-filter=U", "-z"];
            let conflicted = names(&git.outcome(path, unmerged).await.stdout);
            if conflicted.is_empty() && self.picked_nothing(path).await {
                // Picked with nothing of it left to commit: its change is there already. Anything it still holds isn't.
                let skip = ["cherry-pick", "--skip"];
                if git.outcome_with(who.clone(), path, skip).await.is_ok() {
                    continue;
                }
            }
            git.outcome(path, ["cherry-pick", "--abort"]).await;
            if conflicted.is_empty() {
                return Err(failed.into());
            }
            return Ok(Some(conflicted));
        }
        Ok(None)
    }

    /// Whether a pick under way has nothing to commit.
    async fn picked_nothing(&self, path: &Path) -> bool {
        let picking = ["rev-parse", "--verify", "-q", "CHERRY_PICK_HEAD"];
        let held = [
            "diff",
            "--cached",
            "--quiet",
            "--ignore-submodules=none",
            "HEAD",
        ];
        self.git.outcome(path, picking).await.is_ok() && self.git.outcome(path, held).await.is_ok()
    }

    /// Cherry-picks commits onto `start` off to the side of a folder, in a worktree of Althar's own, detached. No file is
    /// written out in it but those a pick changes: git takes one that isn't there as it was.
    pub(super) async fn picked_aside(
        &self,
        (folder_id, path): (&str, &Path),
        start: &str,
        commits: &[String],
        who: &Variables,
    ) -> Result<Made, Failed> {
        let git = &self.git;
        let at = aside_in(git, path).await?.join(folder_id);
        clear_aside(git, path, &at).await;
        let picking = async {
            let named = at.to_string_lossy();
            // Forced, as git may still have one by that name whose folder went.
            let adding = ["worktree", "add", "--force", "--force", "--detach"];
            let adding = adding.into_iter().chain(["--no-checkout", &named, start]);
            git.git(path, adding).await?;
            git.git(&at, ["read-tree", "HEAD"]).await?;
            Ok(match self.pick_onto(&at, commits, who).await? {
                Some(files) => Made::Conflicts(files),
                None => Made::At(git.commit_of(&at, "HEAD").await?),
            })
        };
        let made = picking.await;
        clear_aside(git, path, &at).await;
        made
    }
}
