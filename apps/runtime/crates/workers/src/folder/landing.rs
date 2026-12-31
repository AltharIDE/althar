//! What comes back: a worker's changes landed on the exact tree and commit the workspace last sent or received, all of them or none;
//! or kept beside a checkout that moved on meanwhile.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use althar_git::files::clean_up;
use althar_git::{Git, GitFailed};

use super::{APPLIES_WITHIN, listed, refused, said};
use crate::runs::brought::CheckoutBrought;
use crate::runs::checkout::MOST_HELD;
use crate::runs::process::Patch;
use crate::runs::received::Part;

const COMMITS_REF: &str = "refs/althar/worker-head";
const LOST: &str = "The worker no longer owns this run. Its changes are still on the worker.";
const UNMATCHED: &str = "The worker’s commit transfer does not match its checkout.";
const UNPATCHED: &str = "The worker reported a new tree without a patch.";
const MISPATCHED: &str = "The worker’s patch does not match its reported checkout.";

/// Where a worker's checkout stands, and the workspace's copy of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitState {
    pub head: String,
    pub tree: String,
    /// The workspace's own tree for the same files, where it differs from the worker's: without what the workspace ignores and the
    /// worker sends, as a task's canvases. Where none is given, the two are one.
    pub workspace: Option<String>,
}

/// What a worker sent of its changes since a base.
#[derive(Clone, Copy, Debug)]
pub struct Sent<'a> {
    pub head: &'a str,
    pub tree: &'a str,
    pub patch: &'a Part,
    /// None where its head is the base's, or a commit the workspace holds already ([`held_commits`]).
    pub commits: &'a Part,
    /// Its patch is against its head's tree, not the base's, as a worker sends it once its head is new.
    pub from_head: bool,
}

impl<'a> From<&'a Patch> for Sent<'a> {
    fn from(patch: &'a Patch) -> Self {
        Self {
            head: &patch.head,
            tree: &patch.tree,
            patch: &patch.patch,
            commits: &patch.commits,
            from_head: patch.from_head,
        }
    }
}

impl<'a> From<&'a CheckoutBrought> for Sent<'a> {
    fn from(brought: &'a CheckoutBrought) -> Self {
        Self {
            head: &brought.head,
            tree: &brought.tree,
            patch: &brought.patch,
            commits: &brought.commits,
            from_head: brought.from_head,
        }
    }
}

/// The commits the workspace holds with all their history, which a worker's checkpoint leaves out of what it sends: the project's
/// main as each remote names it first, which a task far behind it merges in, then the heads of its branches and remote-tracking
/// branches, the latest first. None from a shallow repository, whose history isn't all here, or where they can't be read: the worker
/// then sends all it has since its base.
pub async fn held_commits(git: &Git, worktree: &Path) -> Vec<String> {
    let read = async {
        let shallow = ["rev-parse", "--is-shallow-repository"];
        if git.git(worktree, shallow).await? != "false" {
            return Ok(Vec::new());
        }
        // First, so that a repository of many branches newer than its main still names it.
        let format = "--format=%(objectname)";
        let mains = ["for-each-ref", format, "refs/remotes/*/HEAD"];
        let mains = git.git(worktree, mains).await?;
        let most = format!("--count={MOST_HELD}");
        let latest = ["for-each-ref", "--sort=-committerdate", &most, format];
        let latest = latest.into_iter().chain(["refs/remotes/", "refs/heads/"]);
        let latest = git.git(worktree, latest).await?;
        let mut held: Vec<String> = Vec::new();
        for commit in mains.split('\n').chain(latest.split('\n')) {
            if !commit.is_empty() && !held.iter().any(|one| one == commit) {
                held.push(commit.to_owned());
            }
        }
        held.truncate(MOST_HELD);
        Ok::<_, GitFailed>(held)
    };
    read.await.unwrap_or_default()
}

/// The paths two trees have apart.
async fn between(
    git: &Git,
    worktree: &Path,
    from: &str,
    to: &str,
) -> Result<Vec<String>, GitFailed> {
    let asked = [
        "diff-tree",
        "-r",
        "--no-renames",
        "--name-only",
        "-z",
        from,
        to,
    ];
    Ok(listed(&git.exactly(worktree, asked).await?))
}

/// Of the files between two trees, at most a few, said: the last words of a refusal.
async fn said_between(git: &Git, worktree: &Path, from: &str, to: &str) -> String {
    let paths = between(git, worktree, from, to).await.unwrap_or_default();
    let shown = paths.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
    match paths.len() {
        0 => String::new(),
        more @ 6.. => format!(" ({shown} and {} more)", more - 5),
        _ => format!(" ({shown})"),
    }
}

/// Takes a worker's commits into the workspace's objects, fetched from their bundle as `refspec` says, and says the tree its patch is
/// against: its head's, where it says so, or the base's. Its head is the base's, or a commit after it, which it sent or the workspace
/// holds already; none where it is neither, as a worker that rewrote the history the workspace had.
async fn commits_in(
    git: &Git,
    worktree: &Path,
    base: &GitState,
    sent: &Sent<'_>,
    refspec: &str,
) -> Result<Option<String>, GitFailed> {
    if let Some(bundle) = sent.commits.path() {
        let bundle = said(bundle);
        let heads = git.git(worktree, ["bundle", "list-heads", &bundle]).await?;
        if heads != format!("{} {COMMITS_REF}", sent.head) {
            let why = "The worker sent a different commit than the one it reported.";
            return Err(refused(worktree, &["bundle"], why));
        }
        let fetch = [
            "-c",
            "protocol.file.allow=always",
            "fetch",
            "--no-write-fetch-head",
        ];
        let what = ["--no-tags", "--no-recurse-submodules", &bundle, refspec];
        let fetch = fetch.into_iter().chain(what);
        git.git_within(APPLIES_WITHIN, worktree, fetch).await?;
    }
    if sent.head != base.head {
        // None sent: the workspace holds it, on a branch of its own, as `held_commits` reads them.
        if sent.commits.path().is_none() {
            let find = [
                "for-each-ref",
                "--count=1",
                "--format=%(refname)",
                "--contains",
            ];
            let find = find
                .into_iter()
                .chain([sent.head, "refs/remotes/", "refs/heads/"]);
            let held = git.outcome(worktree, find).await;
            if !held.is_ok() || held.stdout.trim().is_empty() {
                return Ok(None);
            }
        }
        let after = ["merge-base", "--is-ancestor", &base.head, sent.head];
        if !git.outcome(worktree, after).await.is_ok() {
            return Ok(None);
        }
    }
    if !sent.from_head {
        return Ok(Some(base.tree.clone()));
    }
    let tree = format!("{}^{{tree}}", sent.head);
    let tree = git.git(worktree, ["rev-parse", "--verify", &tree]).await?;
    Ok(Some(tree))
}

/// Proves that a patch makes the tree its worker reported, in a private index, before anything is written.
async fn proven(
    git: &Git,
    worktree: &Path,
    from: &str,
    sent: &Sent<'_>,
    args: &[&str],
) -> Result<(), GitFailed> {
    let Some(patch) = sent.patch.path().map(said) else {
        return match sent.tree == from {
            true => Ok(()),
            false => Err(refused(worktree, args, UNPATCHED)),
        };
    };
    let made = git.untouched(worktree, |git| async move {
        git.git(worktree, ["read-tree", from]).await?;
        let apply = ["apply", "--cached", "--whitespace=nowarn", "--", &patch];
        git.git_within(APPLIES_WITHIN, worktree, apply).await?;
        git.git(worktree, ["write-tree"]).await
    });
    match made.await?? == sent.tree {
        true => Ok(()),
        false => Err(refused(worktree, args, MISPATCHED)),
    }
}

/// Lands a worker's changes on the exact tree and commit the workspace last sent or received, all of them or none: what the workspace
/// ignores and the worker sent (a task's canvases, the person's own ignores) is taken as the worker has it, and left out of the
/// workspace's own tree. The workspace's tree after, to check it against next time. `owns` is whether the run is the worker's still,
/// asked before anything is written.
pub async fn accept_patch(
    git: &Git,
    worktree: &Path,
    base: &GitState,
    sent: Sent<'_>,
    owns: &(dyn Fn() -> bool + Send + Sync),
) -> Result<String, GitFailed> {
    let refuse = |why: String| Err(refused(worktree, &["apply"], why));
    let workspace = base.workspace.as_deref().unwrap_or(&base.tree);
    if !owns() {
        return refuse(LOST.to_owned());
    }
    let head = git.git(worktree, ["rev-parse", "--verify", "HEAD"]).await?;
    let now = git.tree_of(worktree).await?;
    if head != base.head {
        let why = "This task’s checkout moved to another commit on the workspace. The worker’s changes are still on the worker.";
        return refuse(why.to_owned());
    }
    let changed = async |now: &str| {
        let what = said_between(git, worktree, workspace, now).await;
        refuse(format!(
            "This task’s checkout changed on the workspace{what}. The worker’s changes are still on the worker."
        ))
    };
    if now != workspace {
        return changed(&now).await;
    }
    if sent.head == base.head && sent.commits.size > 0 {
        return refuse(UNMATCHED.to_owned());
    }
    if sent.head == base.head && sent.patch.size == 0 && !sent.from_head {
        return match sent.tree == base.tree {
            true => Ok(workspace.to_owned()),
            false => refuse(UNPATCHED.to_owned()),
        };
    }
    // Its commits first, into the workspace's objects alone: its patch may be against its head's tree.
    let Some(from) = commits_in(git, worktree, base, &sent, COMMITS_REF).await? else {
        return refuse(UNMATCHED.to_owned());
    };
    proven(git, worktree, &from, &sent, &["apply"]).await?;
    // What it changed that the workspace ignores: the workspace's own copy of each (a canvas it put there, say) gives way to the
    // worker's, so the patch lands on what it was made from.
    let paths = between(git, worktree, &base.tree, sent.tree).await?;
    let ignored = git.ignored_among(worktree, &paths).await?;
    if !owns() {
        return refuse(LOST.to_owned());
    }
    if !ignored.is_empty() {
        give_way(git, worktree, &base.tree, &ignored).await?;
    }
    if sent.tree != base.tree {
        if let Some(why) = folded(git, worktree, sent.tree).await? {
            return refuse(why);
        }
        // The worker's files, written as Git checks out a tree: from the base to the worker's tree, which the patch was proven to make
        // above, in a private index, so the workspace's own staging stays as it was. Git checks every file first, against an edit made
        // on the workspace since the base was read, and then writes: all of them or none. Never the patch on the files themselves: on
        // a disk that doesn't tell cases apart, as a Mac's, it refuses a rename that changes only a name's case ("already exists"), and
        // a checkout doesn't.
        let (before, after) = (base.tree.as_str(), sent.tree);
        let written = git.untouched(worktree, |git| async move {
            // Kept where it matches, the index's own record of each file spares reading them all again.
            if git
                .git(worktree, ["read-tree", "-m", before])
                .await
                .is_err()
            {
                git.git(worktree, ["read-tree", before]).await?;
            }
            // It says by its code that a file needs an update, which the checkout itself finds.
            let _ = git.git(worktree, ["update-index", "-q", "--refresh"]).await;
            let checks_out = ["read-tree", "-m", "-u", before, after];
            git.git_within(APPLIES_WITHIN, worktree, checks_out).await
        });
        if let Err(error) = written.await? {
            let after = git.tree_of(worktree).await?;
            if after != workspace {
                return changed(&after).await;
            }
            return Err(error);
        }
    }
    if sent.head != base.head {
        // The worker's original commits, with their author and object IDs intact. Setting the index alone keeps its remaining edits.
        git.git(worktree, ["update-ref", "HEAD", sent.head, &base.head])
            .await?;
        git.git(worktree, ["read-tree", sent.head]).await?;
    }
    let expected = without(git, worktree, sent.tree, &ignored).await?;
    let landed = git.tree_of(worktree).await?;
    // Landed, but not as the worker has it (an edit on the workspace in the moment between): what landed is kept as the workspace's, so
    // the next checkpoint goes on from there, and this one says what differs.
    if landed != expected {
        let what = said_between(git, worktree, &expected, &landed).await;
        tracing::warn!("The workspace’s copy of a worker task landed unlike the worker’s{what}");
    }
    Ok(landed)
}

/// Makes the workspace's own copy of each file it ignores what the base has of it, or gone where the base has none.
async fn give_way(
    git: &Git,
    worktree: &Path,
    tree: &str,
    ignored: &[String],
) -> Result<(), GitFailed> {
    let asked: String = ignored
        .iter()
        .map(|path| format!("{tree}:{path}\n"))
        .collect();
    let known = git
        .with_input(worktree, asked, ["cat-file", "--batch-check"])
        .await?;
    let known = known.split('\n').map(|line| !line.ends_with(" missing"));
    let (mut before, mut gone) = (String::new(), Vec::new());
    for (path, is_known) in ignored.iter().zip(known) {
        if is_known {
            before.push_str(path);
            before.push('\0');
        } else {
            gone.push(path);
        }
    }
    for path in gone {
        clean_up(
            worktree.join(path),
            "an ignored file the worker has its own of",
        )
        .await;
    }
    if before.is_empty() {
        return Ok(());
    }
    let restored = git.untouched(worktree, |git| async move {
        git.git(worktree, ["read-tree", tree]).await?;
        let writes = ["checkout-index", "-f", "-z", "--stdin"];
        git.with_input(worktree, before, writes).await
    });
    restored.await?.map(drop)
}

/// Why a tree can't be checked out on a disk that doesn't tell cases apart, as a Mac's: two of its names that differ only by case.
/// Refused before anything is written, so the worker's work stays whole there until one is renamed.
async fn folded(git: &Git, worktree: &Path, tree: &str) -> Result<Option<String>, GitFailed> {
    let config = ["config", "--bool", "core.ignorecase"];
    // Unset, it says so by failing.
    if !git
        .git(worktree, config)
        .await
        .is_ok_and(|folds| folds == "true")
    {
        return Ok(None);
    }
    let names = ["ls-tree", "-r", "--name-only", "-z", tree];
    let mut seen: HashMap<String, String> = HashMap::new();
    for path in listed(&git.exactly(worktree, names).await?) {
        if let Some(other) = seen.insert(path.to_lowercase(), path.clone()) {
            return Ok(Some(format!(
                "The worker’s work has two files whose names differ only by case, {other} and {path}, and this computer’s disk can’t keep them apart. Rename one of them on the worker: its work comes back once it has."
            )));
        }
    }
    Ok(None)
}

/// A tree without what the workspace ignores: its own.
async fn without(
    git: &Git,
    worktree: &Path,
    tree: &str,
    ignored: &[String],
) -> Result<String, GitFailed> {
    if ignored.is_empty() {
        return Ok(tree.to_owned());
    }
    let removes: String = ignored.iter().flat_map(|path| [path, "\0"]).collect();
    let made = git.untouched(worktree, |git| async move {
        git.git(worktree, ["read-tree", tree]).await?;
        let update = ["update-index", "--force-remove", "-z", "--stdin"];
        git.with_input(worktree, removes, update).await?;
        git.git(worktree, ["write-tree"]).await
    });
    made.await?
}

/// Whether a worker's changes from tree `from` to tree `to` are in a checkout here, whose tree is `now`: each path they change, but
/// what the workspace ignores, as `to` has it. How far a landing a restart cut short got, told from the checkout itself: an edit here
/// since, or a landing that never began, isn't taken for it.
pub async fn changes_in(
    git: &Git,
    worktree: &Path,
    from: &str,
    to: &str,
    now: &str,
) -> Result<bool, GitFailed> {
    let changed = between(git, worktree, from, to).await?;
    if changed.is_empty() {
        return Ok(true);
    }
    let differ: HashSet<String> = between(git, worktree, now, to).await?.into_iter().collect();
    let ignored: HashSet<String> = git
        .ignored_among(worktree, &changed)
        .await?
        .into_iter()
        .collect();
    let is_in = |path: &String| ignored.contains(path) || !differ.contains(path);
    Ok(changed.iter().all(is_in))
}

/// Keeps a worker's changes beside a task's checkout, in its repository, where they can't land in it because it moved on from where
/// they start: its commits, and on them a commit of its other changes, at `at`. The checkout stays as it is. Fails where what came
/// doesn't hold together, as [`accept_patch`] checks it.
pub async fn keep_aside(
    git: &Git,
    worktree: &Path,
    base: &GitState,
    sent: Sent<'_>,
    at: &str,
) -> Result<(), GitFailed> {
    let args = ["update-ref", at];
    if sent.head == base.head && sent.commits.size > 0 {
        return Err(refused(worktree, &args, UNMATCHED));
    }
    let refspec = format!("+{COMMITS_REF}:{at}");
    let from = commits_in(git, worktree, base, &sent, &refspec).await?;
    let from = from.ok_or_else(|| refused(worktree, &args, UNMATCHED))?;
    proven(git, worktree, &from, &sent, &args).await?;
    let head_tree = format!("{}^{{tree}}", sent.head);
    let head_tree = git
        .git(worktree, ["rev-parse", "--verify", &head_tree])
        .await?;
    let kept = if head_tree == sent.tree {
        sent.head.to_owned()
    } else {
        let why = "The task’s last changes on its worker, kept beside its checkout";
        git.commit_tree(worktree, sent.tree, &[sent.head], why)
            .await?
    };
    git.git(worktree, ["update-ref", at, &kept]).await.map(drop)
}
