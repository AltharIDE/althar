//! Merging a task's branch into its repository's default branch on this computer, where the task has no pull request
//! (docs/architecture/06; packages/runtime/src/workflow/changes/localMerge.ts). It is worked out first, for every repository,
//! and only then done, so a task of several repositories merges all of them or none. The merge is found without any working
//! tree (`git merge-tree`), so nothing on disk changes for a merge that can't happen. The default branch then moves to it: as a
//! ref, where no working tree has it checked out; or, where one does, by a fast-forward there, as strict as git's own: only
//! while no file the merge changes has a change not committed there, and no file git doesn't track, ignored or not, is where the
//! merge puts one.
//! Changes to other files stay as they are, so the person's own work is never touched. A submodule's checkout never moves (the
//! person runs `git submodule update`), so only those whose recorded commit the merge changes are read, and must be clean, at
//! the commit recorded for them: any other is left alone, whatever its state, even one git can't read. Refs move first and
//! checkouts last, since a checkout can still refuse; when one does, what moved is put back. Nothing is pushed.

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use althar_git::checkouts::Submodules;
use althar_git::{Git, GitFailed};
use althar_rt_place::worktrees::checkouts::KEEPING_IGNORED;

use super::cut_short::{AS_LONG_AS_IT_TAKES, put_back};

/// Where the branch goes: to the commit itself, or to a merge commit made for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Move {
    pub to: String,
    /// Where it was.
    pub from: String,
    pub fast_forward: bool,
    /// Where git would have written the merge commit as a test's identity, what to tell the person.
    pub warning: Option<String>,
    /// The working tree that has the branch checked out, which moves with it.
    pub checkout: Option<PathBuf>,
}

/// What stands between a branch and its merge in the working tree that has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InTheWay {
    /// Changes not committed to `files` the merge changes, or files git doesn't track where the merge puts some; or, with
    /// neither, something of git's under way on the branch.
    Busy {
        checkout: PathBuf,
        files: Vec<String>,
        untracked: Vec<String>,
    },
    /// The merge moves the submodule checked out at `submodule`, which has changes not committed or isn't at the commit recorded
    /// for it.
    Submodule {
        checkout: PathBuf,
        submodule: PathBuf,
    },
    /// The checkout, or a submodule the merge moves, that can't be read, with all git said.
    Unreadable { checkout: PathBuf, detail: String },
}

/// What merging a commit into a branch here would do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    /// The branch has it already.
    Already,
    Move(Move),
    /// It can't: the files that conflict.
    Conflicts(Vec<String>),
    /// It can't now.
    Stopped(InTheWay),
    /// It can't: there's no such branch here.
    Missing,
}

/// Why branches planned to move didn't.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The branch isn't where it was planned from, or a working tree has it, or let go of it, since.
    Moved,
    Stopped(InTheWay),
    /// Git wouldn't move it.
    Git,
    /// Git was stopped partway through moving the checkout, which couldn't be put back: these files are neither as they were
    /// nor as the merge has them.
    CutShort {
        checkout: PathBuf,
        files: Vec<String>,
    },
}

/// A branch to move, in the repository at `root`.
#[derive(Clone, Copy)]
pub struct Moving<'a> {
    pub root: &'a Path,
    pub branch: &'a str,
    pub to: &'a Move,
}

fn named(branch: &str) -> String {
    format!("refs/heads/{branch}")
}

fn paths(said: &str) -> impl Iterator<Item = String> + '_ {
    let paths = said.split('\0').filter(|path| !path.is_empty());
    paths.map(str::to_owned)
}

/// The working tree of `root`'s repository that has `branch` checked out, if any. Asked of the branch alone, so nothing is
/// parsed out of a listing where a path could pass for something else.
pub async fn checked_out(
    git: &Git,
    root: &Path,
    branch: &str,
) -> Result<Option<PathBuf>, GitFailed> {
    let branch = named(branch);
    let args = ["for-each-ref", "--format=%(worktreepath)", &branch];
    let said = git.exactly(root, args).await?;
    let path = said.strip_suffix('\n').unwrap_or(&said);
    // Git on Windows writes it with `/`: written as Windows does, it is the path Althar knows the checkout by.
    let path = match cfg!(windows) {
        true => path.replace('/', "\\"),
        false => path.to_owned(),
    };
    Ok((!path.is_empty()).then(|| path.into()))
}

/// The working tree a rebase or a bisect of `branch` is under way in, which has let go of the branch until it ends and then
/// moves it from where it was, or goes back to it: git itself moves none it is at work on.
async fn worked_on(git: &Git, root: &Path, branch: &str) -> Result<Option<PathBuf>, GitFailed> {
    let common = git.git(root, ["rev-parse", "--git-common-dir"]).await?;
    let common = root.join(common);
    let linked = std::fs::read_dir(common.join("worktrees")).into_iter();
    let linked = linked.flatten().flatten().map(|entry| entry.path());
    let full = named(branch);
    for folder in std::iter::once(common.clone()).chain(linked) {
        let said = |file: &str| std::fs::read_to_string(folder.join(file)).unwrap_or_default();
        let rebasing = ["rebase-merge/head-name", "rebase-apply/head-name"];
        let rebased = rebasing.iter().any(|file| said(file).trim() == full);
        if !rebased && said("BISECT_START").trim() != branch {
            continue;
        }
        let at = said("gitdir");
        let at = Path::new(at.trim()).parent().map(Path::to_owned);
        return Ok(Some(match at.filter(|at| at.is_absolute()) {
            Some(linked) => linked,
            None => root.to_owned(),
        }));
    }
    Ok(None)
}

/// The paths moving from `from` to `to` changes, adds or removes.
async fn touched_by(
    git: &Git,
    root: &Path,
    from: &str,
    to: &str,
) -> Result<HashSet<String>, GitFailed> {
    let args = ["diff", "--name-only", "--no-renames", "-z", from, to];
    let said = git.git(root, args).await?;
    Ok(paths(&said).collect())
}

/// Whether `checkout` can move from `from` to `to` as git's fast-forward would: none of the files it changes has a change not
/// committed there, staged or not. Any other file's change stays as it is.
async fn check_checkout(
    git: &Git,
    root: &Path,
    checkout: &Path,
    [from, to]: [&str; 2],
) -> Option<InTheWay> {
    let read = async {
        let touched = touched_by(git, root, from, to).await?;
        // Its status first: it refreshes the index, so a file only touched, its content the same, isn't counted as changed.
        git.tracked_status(checkout, Submodules::LeftOut).await?;
        let args = [
            "diff",
            "--name-only",
            "--no-renames",
            "--ignore-submodules=all",
            "-z",
            "HEAD",
        ];
        let changed = git.git(checkout, args).await?;
        let files = paths(&changed).filter(|path| touched.contains(path));
        Ok::<Vec<String>, GitFailed>(files.collect())
    };
    let checkout = checkout.to_owned();
    match read.await {
        Err(failed) => Some(InTheWay::Unreadable {
            checkout,
            detail: failed.stderr.clone(),
        }),
        Ok(files) if files.is_empty() => None,
        Ok(files) => Some(InTheWay::Busy {
            checkout,
            files,
            untracked: Vec::new(),
        }),
    }
}

/// The paths of the submodules whose recorded commit moving from `from` to `to` changes, adds or removes: the only ones a merge
/// touches.
async fn submodules_moved(
    git: &Git,
    root: &Path,
    from: &str,
    to: &str,
) -> Result<Vec<String>, GitFailed> {
    // Named outright: an `ignore` setting, the repository's or the person's, would leave a submodule out.
    let raw = [
        "diff",
        "--raw",
        "--no-renames",
        "--ignore-submodules=none",
        "-z",
        from,
        to,
    ];
    let raw = git.exactly(root, raw).await?;
    let fields: Vec<&str> = raw.split('\0').collect();
    let moved = fields.as_chunks().0.iter().filter(|[entry, _]| {
        let mut modes = entry.strip_prefix(':').unwrap_or_default().split(' ');
        modes.next() == Some(SUBMODULE) || modes.next() == Some(SUBMODULE)
    });
    Ok(moved.map(|[_, path]| (*path).to_owned()).collect())
}

/// The mode git records a submodule by.
pub(super) const SUBMODULE: &str = "160000";

/// The commit a listing's first entry records for a submodule, its `column`: 2 in `git ls-tree -z`, 1 in `git ls-files -s -z`.
fn recorded_in(listing: &str, column: usize) -> Option<&str> {
    let first = listing.split('\0').next()?;
    let mut fields = first.split([' ', '\t']);
    let mode = fields.next()?;
    let commit = fields.nth(column - 1)?;
    (mode == SUBMODULE).then_some(commit)
}

/// Whether the submodules moving `checkout` from `from` to `to` changes can be left where they are: each checked out there must
/// be at the commit `from` and the index record for it, with no change to a file it tracks: its untracked files stay, as its
/// checkout does, so they don't count. One the merge adds, which `from` has no commit for, is left alone.
async fn check_submodules(
    git: &Git,
    root: &Path,
    checkout: &Path,
    [from, to]: [&str; 2],
) -> Result<Option<InTheWay>, GitFailed> {
    for path in submodules_moved(git, root, from, to).await? {
        let submodule = checkout.join(&path);
        // Not checked out here: there's nothing of it the merge could leave behind.
        if !submodule.join(".git").exists() {
            continue;
        }
        let listed = ["--literal-pathspecs", "ls-tree", "-z", from, "--", &path];
        let listed = git.exactly(root, listed).await?;
        // Added by the merge: the default branch has no commit it could be behind.
        let Some(recorded) = recorded_in(&listed, 2) else {
            continue;
        };
        let indexed = ["--literal-pathspecs", "ls-files", "-s", "-z", "--", &path];
        let indexed = git.exactly(checkout, indexed).await?;
        let read = async {
            let head = git.git(&submodule, ["rev-parse", "HEAD"]).await?;
            let status = git.tracked_status(&submodule, Submodules::AtTheirCommit);
            Ok::<_, GitFailed>((head, status.await?))
        };
        match read.await {
            Err(failed) => {
                return Ok(Some(InTheWay::Unreadable {
                    checkout: submodule,
                    detail: failed.stderr.clone(),
                }));
            }
            Ok((head, changes))
                if head == recorded
                    && recorded_in(&indexed, 1) == Some(recorded)
                    && changes.is_empty() => {}
            Ok(_) => {
                return Ok(Some(InTheWay::Submodule {
                    checkout: checkout.to_owned(),
                    submodule,
                }));
            }
        }
    }
    Ok(None)
}

/// What stands between `checkout` and moving it.
async fn stops(
    git: &Git,
    root: &Path,
    checkout: &Path,
    between: [&str; 2],
) -> Result<Option<InTheWay>, GitFailed> {
    if let Some(stops) = check_checkout(git, root, checkout, between).await {
        return Ok(Some(stops));
    }
    if let Some(stops) = check_submodules(git, root, checkout, between).await? {
        return Ok(Some(stops));
    }
    let untracked = in_the_way(git, root, checkout, between).await?;
    Ok((!untracked.is_empty()).then(|| InTheWay::Busy {
        checkout: checkout.to_owned(),
        files: Vec::new(),
        untracked,
    }))
}

/// What merging `head` into `branch` in the repository at `root` would do, with `message` for a merge commit. Nothing moves.
pub async fn plan_merge(
    git: &Git,
    (root, branch): (&Path, &str),
    head: &str,
    message: &str,
) -> Result<Plan, GitFailed> {
    let Ok(tip) = git.commit_of(root, &named(branch)).await else {
        return Ok(Plan::Missing);
    };
    let has = ["merge-base", "--is-ancestor", head, &tip];
    if git.outcome(root, has).await.is_ok() {
        return Ok(Plan::Already);
    }
    let checkout = checked_out(git, root, branch).await?;
    let mut moving = match merge_of(git, root, (&tip, head), message).await? {
        Ok(moving) => moving,
        Err(files) => return Ok(Plan::Conflicts(files)),
    };
    let between = [tip.as_str(), moving.to.as_str()];
    if let Some(checkout) = &checkout {
        if let Some(stopped) = stops(git, root, checkout, between).await? {
            return Ok(Plan::Stopped(stopped));
        }
    } else if let Some(checkout) = worked_on(git, root, branch).await? {
        return Ok(Plan::Stopped(at_work(checkout)));
    }
    moving.checkout = checkout;
    Ok(Plan::Move(moving))
}

/// A checkout with a rebase or a bisect of the branch under way.
fn at_work(checkout: PathBuf) -> InTheWay {
    InTheWay::Busy {
        checkout,
        files: Vec::new(),
        untracked: Vec::new(),
    }
}

/// `tip` and `head` merged without a working tree: the tree it comes to, or the files that conflict. Git that can't merge them
/// at all fails in its own words.
async fn tree_of(
    git: &Git,
    root: &Path,
    tip: &str,
    head: &str,
) -> Result<Result<String, Vec<String>>, GitFailed> {
    let merging = [
        "merge-tree",
        "--write-tree",
        "--name-only",
        "--no-messages",
        tip,
        head,
    ];
    let merged = git.outcome(root, merging).await;
    let mut lines = merged.stdout.split('\n');
    let tree = lines.next().unwrap_or_default().to_owned();
    if merged.is_ok() {
        return Ok(Ok(tree));
    }
    let files: Vec<String> = lines
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect();
    // 1 is git's word for a merge that conflicts, or for a commit it can't find, which names no file.
    if merged.code == 1 && !files.is_empty() {
        return Ok(Err(files));
    }
    let said = git.git(root, merging).await?;
    Ok(Ok(said.lines().next().unwrap_or_default().to_owned()))
}

/// The files that conflict merging `head` into `branch` in the repository at `root`: none where it merges cleanly or has it
/// already, and `None` where it can't be told, as there's no such branch or git couldn't merge them. Whatever the working tree
/// that has the branch holds, since nothing moves, and no commit is made.
pub async fn conflicts_of(git: &Git, root: &Path, branch: &str, head: &str) -> Option<Vec<String>> {
    let tip = git.commit_of(root, &named(branch)).await.ok()?;
    match tree_of(git, root, &tip, head).await.ok()? {
        Ok(_) => Some(Vec::new()),
        Err(files) => Some(files),
    }
}

/// `head` merged onto `tip`: a fast-forward to it, or a merge commit made without a working tree; or the files that conflict.
async fn merge_of(
    git: &Git,
    root: &Path,
    (tip, head): (&str, &str),
    message: &str,
) -> Result<Result<Move, Vec<String>>, GitFailed> {
    let mut moving = Move {
        to: head.to_owned(),
        from: tip.to_owned(),
        fast_forward: true,
        warning: None,
        checkout: None,
    };
    let forward = ["merge-base", "--is-ancestor", tip, head];
    if git.outcome(root, forward).await.is_ok() {
        return Ok(Ok(moving));
    }
    let tree = match tree_of(git, root, tip, head).await? {
        Ok(tree) => tree,
        Err(files) => return Ok(Err(files)),
    };
    // Written as the person, or as Althar where git here would write a test's identity or no one.
    let who = git.committer_identity(root, git.environment()).await;
    let mut made = vec!["commit-tree", &tree, "-p", tip, "-p", head, "-m", message];
    // Signed where the person's own commits here are: one that can't be is no merge.
    if git.signs_commits(root).await {
        made.push("-S");
    }
    moving.to = git.git_with(who.env, root, made).await?;
    moving.fast_forward = false;
    moving.warning = who.warning;
    Ok(Ok(moving))
}

/// The files git doesn't track in `checkout`, the ones it ignores too, such as an `.env` of the person's, where moving from `from`
/// to `to` puts one.
async fn in_the_way(
    git: &Git,
    root: &Path,
    checkout: &Path,
    [from, to]: [&str; 2],
) -> Result<Vec<String>, GitFailed> {
    let added = [
        "diff",
        "--name-only",
        "--no-renames",
        "--diff-filter=A",
        "--ignore-submodules=all",
        "-z",
        from,
        to,
    ];
    let added = git.exactly(root, added).await?;
    // Only what is there is asked about: a list of all git ignores would be every package installed.
    let there: BTreeSet<String> = paths(&added)
        .filter_map(|path| there_at(checkout, &path))
        .collect();
    let mut found = Vec::new();
    for some in there.into_iter().collect::<Vec<_>>().chunks(100) {
        let mut args = vec!["--literal-pathspecs", "ls-files", "--others", "-z", "--"];
        args.extend(some.iter().map(String::as_str));
        found.extend(paths(&git.exactly(checkout, args).await?));
    }
    // A repository of its own there is left for git to refuse.
    found.retain(|path| !path.ends_with('/'));
    Ok(found)
}

/// What is on disk where a file at `path` goes: something at it, or a file where one of its folders would be.
fn there_at(checkout: &Path, path: &str) -> Option<String> {
    let folders = path.match_indices('/').map(|(at, _)| &path[..at]);
    for folder in folders {
        match std::fs::symlink_metadata(checkout.join(folder)) {
            Err(_) => return None,
            Ok(there) if !there.is_dir() => return Some(folder.to_owned()),
            Ok(_) => {}
        }
    }
    let there = std::fs::symlink_metadata(checkout.join(path));
    there.is_ok().then(|| path.to_owned())
}

/// Moves the branch as planned: as a ref, only from where it was; or by a fast-forward in the working tree that has it.
async fn apply_merge(git: &Git, one: Moving<'_>) -> Result<(), GitFailed> {
    let Move { to, from, .. } = one.to;
    match &one.to.checkout {
        None => {
            let args = ["update-ref", &named(one.branch), to, from];
            git.git(one.root, args).await?;
        }
        Some(checkout) => {
            let args = [
                "-c",
                "submodule.recurse=false",
                "merge",
                "--ff-only",
                // The person's changes stay where they are, never stashed and put back.
                "--no-autostash",
                KEEPING_IGNORED,
                "--quiet",
                to,
            ];
            git.git_within(AS_LONG_AS_IT_TAKES, checkout, args).await?;
        }
    }
    Ok(())
}

/// Whether `checkout` still has `branch` checked out, at `at`: not where its HEAD can't be read now.
async fn still_on(git: &Git, checkout: &Path, branch: &str, at: &str) -> bool {
    let args = ["symbolic-ref", "--quiet", "HEAD"];
    let on = git.outcome(checkout, args).await;
    on.stdout == named(branch)
        && git
            .commit_of(checkout, "HEAD")
            .await
            .is_ok_and(|now| now == at)
}

/// Whether a move git failed at was made all the same: the branch, and the checkout it is in, are where it goes.
async fn is_moved(git: &Git, one: Moving<'_>) -> bool {
    match &one.to.checkout {
        None => {
            let now = git.commit_of(one.root, &named(one.branch)).await;
            now.is_ok_and(|now| now == one.to.to)
        }
        Some(checkout) => still_on(git, checkout, one.branch, &one.to.to).await,
    }
}

/// Puts back the files of a checkout a fast-forward stopped partway through left half moved: the files that are neither as they
/// were nor as it has them, for which none is touched.
pub async fn unhalve(git: &Git, one: Moving<'_>) -> Result<Vec<String>, GitFailed> {
    let Move {
        to, from, checkout, ..
    } = one.to;
    match checkout {
        Some(checkout) if still_on(git, checkout, one.branch, from).await => {
            put_back(git, checkout, [from, to]).await
        }
        _ => Ok(Vec::new()),
    }
}

/// Puts a branch back where its plan found it, only while it's where the merge left it, and, in a checkout, nothing changed
/// since in the files it moves, nor is any git doesn't track where it puts one back. There it goes back as switching commits would, so the person's changes to other files, staged or
/// not, stay exactly as they were.
pub async fn undo_merge(git: &Git, one: Moving<'_>) -> Result<(), GitFailed> {
    let Move { to, from, .. } = one.to;
    let back = ["update-ref", &named(one.branch), from, to];
    let Some(checkout) = &one.to.checkout else {
        git.git(one.root, back).await?;
        return Ok(());
    };
    if !still_on(git, checkout, one.branch, to).await
        || !in_the_way(git, one.root, checkout, [to, from])
            .await?
            .is_empty()
    {
        return Ok(());
    }
    // A file only touched since, its content the same, isn't counted as changed.
    let refresh = ["update-index", "-q", "--refresh"];
    git.outcome(checkout, refresh).await;
    let files = ["read-tree", "-m", "-u", to, from];
    let going = || git.git_within(AS_LONG_AS_IT_TAKES, checkout, files);
    if let Err(failed) = going().await {
        // One stopped partway back is made whole, and goes back from there.
        if !put_back(git, checkout, [to, from]).await?.is_empty() {
            return Err(failed);
        }
        going().await?;
    }
    git.git(checkout, back).await?;
    Ok(())
}

/// Moves each branch as planned, refs first and checkouts last, since a checkout can still refuse (something written there since
/// the plan). When one fails, those already moved are put back, and it is the one given back, by its place in `moves`.
pub async fn apply_merges(
    git: &Git,
    moves: &[Moving<'_>],
) -> Result<Result<(), (usize, Refused)>, GitFailed> {
    // Planning may take time across repositories. Read every checkout again before any ref moves, so one with changes since stops
    // them all, as does a submodule it moves that has some, or can't be read, now; as does one switched to another branch, or its
    // branch moved, since: a fast-forward there would move whatever it has now. A branch checked out nowhere must still be:
    // moving its ref would leave a checkout behind.
    for (at, one) in moves.iter().enumerate() {
        let Some(checkout) = &one.to.checkout else {
            if checked_out(git, one.root, one.branch).await?.is_some() {
                return Ok(Err((at, Refused::Moved)));
            }
            if let Some(checkout) = worked_on(git, one.root, one.branch).await? {
                return Ok(Err((at, Refused::Stopped(at_work(checkout)))));
            }
            continue;
        };
        if !still_on(git, checkout, one.branch, &one.to.from).await {
            return Ok(Err((at, Refused::Moved)));
        }
        let between = [one.to.from.as_str(), one.to.to.as_str()];
        if let Some(stopped) = stops(git, one.root, checkout, between).await? {
            return Ok(Err((at, Refused::Stopped(stopped))));
        }
    }
    let mut order: Vec<usize> = (0..moves.len()).collect();
    order.sort_by_key(|&at| moves[at].to.checkout.is_some());
    for (done, &at) in order.iter().enumerate() {
        if apply_merge(git, moves[at]).await.is_ok() || is_moved(git, moves[at]).await {
            continue;
        }
        let halved = unhalve(git, moves[at]).await;
        for &back in order[..done].iter().rev() {
            if let Err(error) = undo_merge(git, moves[back]).await {
                tracing::warn!(%error, "Could not put a branch back after another couldn’t be merged");
            }
        }
        return Ok(Err((at, cut_short(halved, moves[at]))));
    }
    Ok(Ok(()))
}

/// Why a move git failed at didn't happen: refused, and its checkout as it was; or stopped partway, and left so.
fn cut_short(halved: Result<Vec<String>, GitFailed>, one: Moving<'_>) -> Refused {
    let files = match halved {
        Ok(files) if files.is_empty() => return Refused::Git,
        Ok(files) => files,
        Err(error) => {
            tracing::warn!(%error, "Could not put back a checkout a merge may have half moved");
            Vec::new()
        }
    };
    let checkout = one.to.checkout.clone().unwrap_or_default();
    Refused::CutShort { checkout, files }
}
