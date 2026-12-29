//! What a task's branches have that no pull request does (`unshippedIn` and `nothingBuiltOf`,
//! packages/runtime/src/workflow/changes/shipping.ts): commits after its last pull request merged or closed, which a new
//! one would have (ADR-034), and whether anything was built at all.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use althar_git::{Git, Outcome};

use althar_rt_store::ReadError;
use althar_rt_store::evidence::{Handed, handed_as};

use super::keeping::{Owner, Trees};
use super::on_git::IN_TARGET;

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
    pub owner: Owner,
}

/// Commits in none of a task's pull requests yet.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Unshipped {
    pub commits: usize,
    pub add: i64,
    pub del: i64,
}

/// Every worktree's together, as a screen shows them: of one git couldn't read whole, what it could.
pub async fn unshipped(git: &Git, kept: &Trees, worktrees: &[Shipping]) -> Unshipped {
    let mut all = Unshipped::default();
    for worktree in worktrees {
        if !git.notes().there(&worktree.path).await {
            continue;
        }
        if let Some(one) = kept_in(git, kept, worktree).await {
            all.commits += one.commits;
            all.add += one.add;
            all.del += one.del;
        }
    }
    all
}

/// How many commits every worktree has together, for what is done by it: read afresh, and none are taken from what git
/// couldn't read.
pub async fn commits_in(git: &Git, worktrees: &[Shipping]) -> Result<usize, ReadError> {
    let mut commits = 0;
    for worktree in worktrees {
        if git.notes().there(&worktree.path).await {
            let one = after_last(git, worktree).await?;
            commits += one.map_or(0, |one| one.commits.len());
        }
    }
    Ok(commits)
}

/// What a worktree has after its last pull request, read afresh; none where that takes its branch's pushes still, or there is
/// nothing. What git couldn't read fails it.
pub async fn after_last(git: &Git, worktree: &Shipping) -> Result<Option<AfterLast>, ReadError> {
    let cwd = worktree.path.as_path();
    let hosted = worktree.seen.is_some() || on_a_known_host(git, worktree).await;
    let asking = Asking::of(git, cwd);
    let after = after_last_in(&asking, worktree, hosted).await;
    if asking.is_unsure() {
        let of = format!("what is unshipped in {}", cwd.display());
        return Err(ReadError::unreadable(of, "git couldn’t say"));
    }
    Ok(after)
}

/// One worktree's, kept with all it follows from: the store's row, whether Althar knows a code host for it, and the commits
/// its head, what the person left out and its default branch's refs name, which one git process reads. What git couldn't
/// answer in full is worked out again the next time, as is any read where those commits didn't read: a worktree always
/// has a head.
async fn kept_in(git: &Git, kept: &Trees, worktree: &Shipping) -> Option<Unshipped> {
    let cwd = worktree.path.as_path();
    let hosted = worktree.seen.is_some() || on_a_known_host(git, worktree).await;
    let mut revisions = vec![
        "HEAD".to_owned(),
        format!("{LEFT_OUT}{}", worktree.folder_id),
    ];
    revisions.extend(defaults_of(worktree));
    let revisions: Vec<&str> = revisions.iter().map(String::as_str).collect();
    let commits = git.commits_of(cwd, &revisions).await;
    let headless = commits[0].is_none();
    let key = format!("{hosted} {commits:?} {worktree:?}");
    let work = async |git: &Git| {
        let asking = Asking::of(git, cwd);
        let said = unshipped_in(&asking, worktree, hosted).await;
        // Kept only where git answered all of it.
        if headless || asking.is_unsure() {
            Err(said)
        } else {
            Ok(said)
        }
    };
    let of = (cwd, &worktree.owner);
    let said = kept.unshipped.of(git, of, key, false, work).await;
    said.unwrap_or_else(|unsure| unsure)
}

/// Git asked of a worktree, and whether it failed a question on the way, as it does timed out or out of processes: what is
/// made of the rest may say less than there is.
struct Asking<'a> {
    git: &'a Git,
    cwd: &'a Path,
    unsure: AtomicBool,
}

impl<'a> Asking<'a> {
    fn of(git: &'a Git, cwd: &'a Path) -> Self {
        Self {
            git,
            cwd,
            unsure: AtomicBool::new(false),
        }
    }

    fn is_unsure(&self) -> bool {
        self.unsure.load(Ordering::Relaxed)
    }

    /// A command whose exit says no by 1 (a ref or commit git doesn't have, a commit not behind another, a diff), and fails
    /// by more.
    async fn outcome<const N: usize>(&self, args: [&str; N]) -> Outcome {
        let outcome = self.git.outcome(self.cwd, args).await;
        if outcome.code > 1 {
            self.failed();
        }
        outcome
    }

    async fn read(&self, args: Vec<&str>) -> String {
        self.git.git(self.cwd, args).await.unwrap_or_else(|_| {
            self.failed();
            String::new()
        })
    }

    fn failed(&self) {
        self.unsure.store(true, Ordering::Relaxed);
    }

    /// A commit by a name of it; none git doesn't have.
    async fn commit_named(&self, name: &str) -> Option<String> {
        let name = format!("{name}^{{commit}}");
        let found = self.outcome(["rev-parse", "--verify", "-q", &name]).await;
        (found.is_ok() && !found.stdout.is_empty()).then_some(found.stdout)
    }

    async fn is_ancestor(&self, commit: &str, of: &str) -> bool {
        let args = ["merge-base", "--is-ancestor", commit, of];
        match self.git.git(self.cwd, args).await {
            Ok(_) => true,
            Err(failed) => {
                // A history it can't walk whole is no answer either, which it says while it answers no.
                if failed.code != Some(1) || !failed.stderr.is_empty() {
                    self.failed();
                }
                false
            }
        }
    }

    /// Whether a commit is here and on the worktree's head.
    async fn on_head_here(&self, commit: &str) -> bool {
        match self.commit_named(commit).await {
            Some(commit) => self.is_ancestor(&commit, "HEAD").await,
            None => false,
        }
    }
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

async fn after_last_in(git: &Asking<'_>, worktree: &Shipping, hosted: bool) -> Option<AfterLast> {
    let moved = worktree.change_branch.as_deref() != Some(worktree.branch.as_str());
    let head = match &worktree.seen {
        // Open, it takes the branch's pushes: unless the change moved to a branch of its own since, pointed at another to
        // work toward, and Althar follows it no more, whose work goes in a new one.
        Some(seen) if seen.open && (seen.listening || !moved) => return None,
        // None yet: from where its branch started, where it is on a code host Althar knows; one on none merges here.
        None => {
            if !hosted {
                return None;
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
                if git.on_head_here(candidate).await {
                    found = Some(candidate.clone());
                    break;
                }
            }
            found
        }
    };
    let shipped = head?;
    let mut head = shipped.clone();
    // What the person left out after it stays out: the count starts where they did, while the branch still has it.
    let left = git
        .commit_named(&format!("{LEFT_OUT}{}", worktree.folder_id))
        .await;
    if let Some(left) = left.filter(|left| *left != head)
        && git.on_head_here(&left).await
        && git.is_ancestor(&head, &left).await
    {
        head = left;
    }
    let range = format!("{head}..HEAD");
    let listed = git
        .read(vec!["rev-list", "--reverse", "--no-merges", &range])
        .await;
    let all: Vec<&str> = listed.split('\n').filter(|line| !line.is_empty()).collect();
    if all.is_empty() {
        return None;
    }
    let commits = not_on_default(git, worktree, &head, &all).await;
    // Some of them in the default branch already, the diff from that head has its changes too: theirs are counted alone.
    let whole = commits.len() == all.len();
    // Commits that change nothing, all together, have nothing to ship.
    if commits.is_empty()
        || (whole
            && git
                .outcome(["diff", "--quiet", &head, "HEAD"])
                .await
                .is_ok())
    {
        return None;
    }
    Some(AfterLast {
        moved: moved && worktree.seen.is_some(),
        commits: commits.into_iter().map(str::to_owned).collect(),
        head,
        shipped,
        whole,
    })
}

async fn unshipped_in(git: &Asking<'_>, worktree: &Shipping, hosted: bool) -> Option<Unshipped> {
    let after = after_last_in(git, worktree, hosted).await?;
    let AfterLast { head, commits, .. } = &after;
    let mut args = if after.whole {
        vec!["diff", "--numstat", head, "HEAD"]
    } else {
        vec!["show", "--numstat", "--format="]
    };
    if !after.whole {
        args.extend(commits.iter().map(String::as_str));
    }
    // A binary file counts no lines.
    let counted = git.read(args).await;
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
    Some(said)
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

/// Of commits on a worktree's branch after `head`, those its default branch doesn't have: neither the commits
/// themselves, nor their change, as one cherry-picked into another pull request that merged has it under another hash.
/// Each ref of the default branch is read on its own, since any may be behind the rest: a commit counts only where none
/// has it. All of them, where git can't say.
async fn not_on_default<'c>(
    git: &Asking<'_>,
    worktree: &Shipping,
    head: &str,
    commits: &[&'c str],
) -> Vec<&'c str> {
    let mut tips: Vec<String> = Vec::new();
    for name in defaults_of(worktree) {
        if let Some(tip) = git.commit_named(&name).await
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
        let listed = git.outcome(args).await;
        if !listed.is_ok() {
            git.failed();
            continue;
        }
        let lacks: HashSet<&str> = listed.stdout.split('\n').collect();
        kept.retain(|commit| lacks.contains(commit));
    }
    kept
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
    if !git.notes().there(cwd).await {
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
