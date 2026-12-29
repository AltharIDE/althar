//! What a task's branches have that no pull request does (`unshippedIn` and `nothingBuiltOf`,
//! packages/runtime/src/workflow/changes/shipping.ts): commits after its last pull request merged or closed, which a new
//! one would have (ADR-034), and whether anything was built at all.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use althar_git::Git;

use althar_rt_store::ReadError;
use althar_rt_store::evidence::{Handed, handed_as};

use super::on_git::{IN_TARGET, there};

/// Where Althar keeps, by worktree, the commit the person left out what came before: only what comes after counts.
pub const LEFT_OUT: &str = "refs/althar/left-out/";

/// A pull request as Althar last saw it, as far as what is unshipped after it is told by.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Seen {
    pub open: bool,
    pub head: Option<String>,
    pub listening: bool,
}

/// A worktree of a task that writes, with its last pull request.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Shipping {
    pub folder_id: String,
    pub path: PathBuf,
    pub branch: String,
    pub base_commit: Option<String>,
    pub base_ref: Option<String>,
    /// The branch it goes into.
    pub default_base: Option<String>,
    /// The commit Althar last pushed to its pull request, and the branch that is on.
    pub sent: Option<String>,
    pub change_branch: Option<String>,
    pub seen: Option<Seen>,
    /// Where none was opened yet, its remotes: only on a code host Althar knows is anything to ship.
    pub remotes: Vec<String>,
    /// The code hosts this device's connections are to, besides those everyone shares.
    pub hosts: Vec<String>,
}

/// Commits in none of a task's pull requests yet.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Unshipped {
    pub commits: usize,
    pub add: i64,
    pub del: i64,
}

/// Every worktree's together, as a screen shows them: one git couldn't read has none.
pub async fn unshipped(git: &Git, worktrees: &[Shipping]) -> Unshipped {
    let mut all = Unshipped::default();
    for worktree in worktrees {
        if !there(&worktree.path).await {
            continue;
        }
        if let Ok(Some(one)) = unshipped_in(git, worktree).await {
            all.commits += one.commits;
            all.add += one.add;
            all.del += one.del;
        }
    }
    all
}

/// How many commits every worktree has together, for what is done by it: none are taken from what git couldn't read.
pub async fn commits_in(git: &Git, worktrees: &[Shipping]) -> Result<usize, ReadError> {
    let mut commits = 0;
    for worktree in worktrees {
        if there(&worktree.path).await {
            let one = unshipped_in(git, worktree).await?;
            commits += one.map_or(0, |one| one.commits);
        }
    }
    Ok(commits)
}

/// Git couldn't say something of a folder.
fn unread(cwd: &Path) -> ReadError {
    let of = format!("what is unshipped in {}", cwd.display());
    ReadError::unreadable(of, "git couldn’t say")
}

/// The default branch's refs a worktree is read against: as Althar fetched it, as the worktree started, and its own.
fn defaults_of(worktree: &Shipping) -> Vec<String> {
    let base_ref = worktree.base_ref.as_deref().unwrap_or_default();
    let default = worktree.default_base.as_deref();
    let target = Some(base_ref.strip_prefix("origin/").unwrap_or(base_ref))
        .filter(|target| !target.is_empty())
        .or(default)
        .filter(|target| !target.is_empty());
    let mut refs: Vec<String> = Vec::new();
    refs.extend(target.map(|target| format!("refs/althar/base/{target}")));
    refs.extend(
        Some(base_ref)
            .filter(|from| !from.is_empty())
            .map(str::to_owned),
    );
    refs.extend(default.map(|default| format!("refs/heads/{default}")));
    refs
}

/// A worktree's commits after its last pull request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AfterLast {
    /// Where they are counted from: that pull request's head, as the branch has it, or, `moved` or with none, where its
    /// branch started; or, where the person left out what came after that, where they did.
    pub head: String,
    /// That head, or where its branch started, before what the person left out: `head`, where they left out nothing.
    pub shipped: String,
    /// The worktree is on a branch made for its next pull request already, which didn't open: it goes on that one.
    pub moved: bool,
    /// The commits after it, oldest first: neither merges nor those the default branch has already.
    pub commits: Vec<String>,
    /// Whether that is all of them, but merges.
    whole: bool,
}

/// What a worktree has after its last pull request; none where that takes its branch's pushes still, or there is nothing.
pub async fn after_last(git: &Git, worktree: &Shipping) -> Result<Option<AfterLast>, ReadError> {
    let cwd = worktree.path.as_path();
    let moved = worktree.change_branch.as_deref() != Some(worktree.branch.as_str());
    let head = match &worktree.seen {
        // Open, it takes the branch's pushes: unless the change moved to a branch of its own since, pointed at another to
        // work toward, and Althar follows it no more, whose work goes in a new one.
        Some(seen) if seen.open && (seen.listening || !moved) => return Ok(None),
        // None yet: from where its branch started, where it is on a code host Althar knows; one on none merges here.
        None => {
            if !on_a_known_host(git, worktree).await {
                return Ok(None);
            }
            worktree
                .base_commit
                .clone()
                .or_else(|| worktree.base_ref.clone())
        }
        // Its head as the host has it, else as Althar pushed it: the first the branch has. A worktree on a branch of its own
        // since, made for its next pull request that didn't open, counts from where that branch started.
        Some(_) if moved => worktree.base_commit.clone(),
        Some(seen) => {
            let mut found = None;
            for candidate in [&seen.head, &worktree.sent].into_iter().flatten() {
                if on_head_here(git, cwd, candidate).await? {
                    found = Some(candidate.clone());
                    break;
                }
            }
            found
        }
    };
    let Some(shipped) = head else {
        return Ok(None);
    };
    let mut head = shipped.clone();
    // What the person left out after it stays out: the count starts where they did, while the branch still has it.
    let left = commit_named(git, cwd, &format!("{LEFT_OUT}{}", worktree.folder_id)).await?;
    if let Some(left) = left.filter(|left| *left != head)
        && on_head_here(git, cwd, &left).await?
        && is_ancestor(git, cwd, &head, &left).await?
    {
        head = left;
    }
    let range = format!("{head}..HEAD");
    let listed = git
        .git(cwd, ["rev-list", "--reverse", "--no-merges", &range])
        .await;
    let listed = listed.map_err(|_| unread(cwd))?;
    let all: Vec<&str> = listed.split('\n').filter(|line| !line.is_empty()).collect();
    if all.is_empty() {
        return Ok(None);
    }
    let commits = not_on_default(git, worktree, &head, &all).await?;
    // Some of them in the default branch already, the diff from that head has its changes too: theirs are counted alone.
    let whole = commits.len() == all.len();
    // Commits that change nothing, all together, have nothing to ship.
    if commits.is_empty()
        || (whole
            && git
                .outcome(cwd, ["diff", "--quiet", &head, "HEAD"])
                .await
                .is_ok())
    {
        return Ok(None);
    }
    Ok(Some(AfterLast {
        moved: moved && worktree.seen.is_some(),
        commits: commits.into_iter().map(str::to_owned).collect(),
        head,
        shipped,
        whole,
    }))
}

async fn unshipped_in(git: &Git, worktree: &Shipping) -> Result<Option<Unshipped>, ReadError> {
    let cwd = worktree.path.as_path();
    let Some(after) = after_last(git, worktree).await? else {
        return Ok(None);
    };
    let AfterLast { head, commits, .. } = &after;
    let whole = after.whole;
    let mut args = if whole {
        vec!["diff", "--numstat", head, "HEAD"]
    } else {
        vec!["show", "--numstat", "--format="]
    };
    if !whole {
        args.extend(commits.iter().map(String::as_str));
    }
    // A binary file counts no lines.
    let counted = git.git(cwd, args).await.unwrap_or_default();
    let mut said = Unshipped {
        commits: commits.len(),
        ..Unshipped::default()
    };
    for line in counted.split('\n') {
        let mut parts = line
            .split('\t')
            .map(|part| part.parse::<i64>().unwrap_or(0));
        said.add += parts.next().unwrap_or(0);
        said.del += parts.next().unwrap_or(0);
    }
    Ok(Some(said))
}

async fn on_a_known_host(git: &Git, worktree: &Shipping) -> bool {
    let known = |host: &str| {
        super::pull_page::hosted(host).is_some() || worktree.hosts.iter().any(|one| one == host)
    };
    for remote in &worktree.remotes {
        let reached = git.reached_remote(remote, known).await;
        if althar_git::address::parse_remote(&reached).is_some_and(|at| known(&at.host)) {
            return true;
        }
    }
    false
}

/// A commit by a name of it; none git doesn't have.
async fn commit_named(git: &Git, cwd: &Path, name: &str) -> Result<Option<String>, ReadError> {
    let name = format!("{name}^{{commit}}");
    let found = git
        .outcome(cwd, ["rev-parse", "--verify", "-q", &name])
        .await;
    match found.code {
        0 => Ok(Some(found.stdout).filter(|commit| !commit.is_empty())),
        1 => Ok(None),
        _ => Err(unread(cwd)),
    }
}

async fn is_ancestor(git: &Git, cwd: &Path, commit: &str, of: &str) -> Result<bool, ReadError> {
    let args = ["merge-base", "--is-ancestor", commit, of];
    match git.git(cwd, args).await {
        Ok(_) => Ok(true),
        // A history it can't walk whole is no answer either, which it says while it answers no.
        Err(failed) if failed.code == Some(1) && failed.stderr.is_empty() => Ok(false),
        Err(_) => Err(unread(cwd)),
    }
}

/// Whether a commit is here and on the worktree's head.
async fn on_head_here(git: &Git, cwd: &Path, commit: &str) -> Result<bool, ReadError> {
    match commit_named(git, cwd, commit).await? {
        Some(commit) => is_ancestor(git, cwd, &commit, "HEAD").await,
        None => Ok(false),
    }
}

/// Of commits on a worktree's branch after `head`, those its default branch doesn't have: neither the commits
/// themselves, nor their change, as one cherry-picked into another pull request that merged has it under another hash.
/// Each ref of the default branch is read on its own, since any may be behind the rest: a commit counts only where none
/// has it. All of them, where git can't say.
async fn not_on_default<'c>(
    git: &Git,
    worktree: &Shipping,
    head: &str,
    commits: &[&'c str],
) -> Result<Vec<&'c str>, ReadError> {
    let cwd = worktree.path.as_path();
    let mut tips: Vec<String> = Vec::new();
    for name in defaults_of(worktree) {
        if let Some(tip) = commit_named(git, cwd, &name).await?
            && !tips.contains(&tip)
        {
            tips.push(tip);
        }
    }
    let mut kept = commits.to_vec();
    for tip in tips {
        let (range, not) = (format!("{tip}...HEAD"), format!("^{head}"));
        let args = [
            "rev-list",
            "--no-merges",
            "--right-only",
            "--cherry-pick",
            &range,
            &not,
        ];
        let listed = git.outcome(cwd, args).await;
        if !listed.is_ok() {
            continue;
        }
        let lacks: HashSet<&str> = listed.stdout.split('\n').collect();
        kept.retain(|commit| lacks.contains(commit));
    }
    Ok(kept)
}

/// A task's worktrees that write, to be told empty.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Building {
    pub path: PathBuf,
    pub branch: String,
    pub base_commit: Option<String>,
    pub base_ref: Option<String>,
    pub root: Option<PathBuf>,
    pub default_base: Option<String>,
}

/// Whether a task without an open or merged pull request has nothing on any of its branches, nor changes not committed:
/// what Done would settle. Not where git can't tell, or a folder is gone.
pub async fn nothing_built(git: &Git, worktrees: &[Building], pictures: &[Handed]) -> bool {
    for worktree in worktrees {
        if !is_empty(git, worktree, pictures).await {
            return false;
        }
    }
    !worktrees.is_empty()
}

async fn is_empty(git: &Git, worktree: &Building, pictures: &[Handed]) -> bool {
    let cwd = worktree.path.as_path();
    if !there(cwd).await {
        return false;
    }
    let Some(base) = worktree.base_commit.as_ref().or(worktree.base_ref.as_ref()) else {
        return false;
    };
    // Anything it changed and didn't commit is work, whatever its branch holds.
    let Ok(files) = git.uncommitted_files(cwd).await else {
        return false;
    };
    if files.iter().any(|file| !handed_as(pictures, cwd, file)) {
        return false;
    }
    if let Ok(head) = git.commit_of(cwd, "HEAD").await {
        // Its branch is in the default branch already, here or on its remote, so it has nothing of its own.
        if let (Some(root), Some(into)) = (&worktree.root, &worktree.default_base)
            && git.in_branch_or_its_remote(root, &head, into).await
        {
            return true;
        }
        // Its head as publishing found it, wholly in the branch it goes into as the host had it: nothing to merge.
        let target = format!("{IN_TARGET}{}", worktree.branch);
        if git
            .commit_of(cwd, &target)
            .await
            .is_ok_and(|kept| kept == head)
        {
            return true;
        }
    }
    git.commits_ahead(cwd, base, "HEAD").await == Ok(0)
}
