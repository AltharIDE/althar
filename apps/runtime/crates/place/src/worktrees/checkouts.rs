//! The person's own checkout, as a Local task finds it, takes it and gives it back
//! (packages/runtime/src/workspace/worktrees/checkouts.ts; ADR-091). Althar reads it before it takes it, and never
//! switches it while it has changes not committed: no stash, reset or clean, ever. What it does to it is two switches: to
//! the task's branch, made at the start it planned, as the task takes it, and back to what it was on, as the task is
//! settled, where it is clean and still on the task's branch.
//!
//! Only files git tracks count as changes (DEV-322). Files it doesn't track hold nothing back: git carries them across a
//! switch as they are, and refuses one that would overwrite one, which is said plainly, with the files.

use std::path::Path;

use althar_git::{Git, GitFailed, GitFailure, by_language};
use althar_kit::js::{self, patterns};

/// A checkout as a task finds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkout {
    /// The branch it is on; none, detached.
    pub branch: Option<String>,
    pub head: String,
    /// Files git tracks, changed, staged or deleted and not committed: the person's work, which nothing switches under.
    pub uncommitted: Vec<String>,
    /// Files git doesn't track, ignored files aside: left as they are, and holding nothing back.
    pub untracked: Vec<String>,
    /// A step of git's the person is in the middle of, which counts as changes not committed.
    pub midway: Option<Midway>,
}

/// A step of git's under way in a checkout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Midway {
    Merge,
    Rebase,
    CherryPick,
    Revert,
    /// Patches being applied (`git am`).
    Am,
}

impl Midway {
    /// Its word, as the contract has it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Merge => "merge",
            Self::Rebase => "rebase",
            Self::CherryPick => "cherry-pick",
            Self::Revert => "revert",
            Self::Am => "am",
        }
    }
}

/// Git's own files for a step under way, by what it is, as `git status` reads them.
const MIDWAY: [(&str, Midway); 6] = [
    ("rebase-merge", Midway::Rebase),
    ("rebase-apply/applying", Midway::Am),
    ("rebase-apply", Midway::Rebase),
    ("MERGE_HEAD", Midway::Merge),
    ("CHERRY_PICK_HEAD", Midway::CherryPick),
    ("REVERT_HEAD", Midway::Revert),
];

/// The step under way in a git directory. A cherry-pick or revert of several commits keeps its sequencer between them,
/// with the current one committed by hand: still under way, by what its next is.
pub(crate) fn midway_in(git_dir: &Path) -> Option<Midway> {
    let found = MIDWAY.iter().find(|(file, _)| git_dir.join(file).exists());
    if let Some((_, midway)) = found {
        return Some(*midway);
    }
    let sequencer = git_dir.join("sequencer");
    if !sequencer.exists() {
        return None;
    }
    let todo = std::fs::read(sequencer.join("todo")).unwrap_or_default();
    let todo = String::from_utf8_lossy(&todo);
    let next = todo.trim_start_matches(js::is_space);
    Some(if next.starts_with("revert") {
        Midway::Revert
    } else {
        Midway::CherryPick
    })
}

/// Reads a checkout without changing anything.
pub async fn read_checkout(git: &Git, path: &Path) -> Result<Checkout, GitFailed> {
    let head = git.git(path, ["rev-parse", "--verify", "HEAD"]).await?;
    let branch = git.current_branch(path).await;
    let uncommitted = git.changed_files(path).await?;
    let untracked = git.untracked_files(path).await?;
    let git_dir = git.git(path, ["rev-parse", "--absolute-git-dir"]).await?;
    Ok(Checkout {
        branch,
        head,
        uncommitted,
        untracked,
        midway: midway_in(Path::new(&git_dir)),
    })
}

impl Checkout {
    /// Whether it may be switched: nothing git tracks not committed, and no step of git's under way. Untracked files don't
    /// count.
    pub fn is_clean(&self) -> bool {
        self.uncommitted.is_empty() && self.midway.is_none()
    }

    /// What it is on, in words: its branch, or the commit it is detached at.
    pub fn on(&self) -> &str {
        self.branch.as_deref().unwrap_or_else(|| short(&self.head))
    }

    /// What it goes back to: its branch or, detached, its commit.
    pub fn returns_to(&self) -> &str {
        self.branch.as_deref().unwrap_or(&self.head)
    }
}

/// A commit, short: its first seven characters.
pub fn short(commit: &str) -> &str {
    commit.get(..7).unwrap_or(commit)
}

/// The most folders a checkout's untracked files are said to be mostly in.
const MOSTLY_IN: usize = 3;

/// A checkout's untracked files as a line's facts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Untracked {
    pub count: usize,
    /// The fewest top-level folders, at most three, that hold more than half of them, the most first; none where no three
    /// do, as where most are at the top.
    pub folders: Vec<String>,
}

/// A checkout's untracked files as a line's facts.
pub fn untracked_of(files: &[String]) -> Untracked {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for file in files {
        let folder = file.split_once('/').map(|(folder, _)| folder);
        let Some(folder) = folder.filter(|folder| !folder.is_empty()) else {
            continue;
        };
        match counts.iter_mut().find(|(known, _)| *known == folder) {
            Some((_, count)) => *count += 1,
            None => counts.push((folder, 1)),
        }
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| by_language(a.0, b.0)));
    let mut folders = Vec::new();
    let mut held = 0;
    for (folder, count) in counts {
        if held * 2 > files.len() || folders.len() == MOSTLY_IN {
            break;
        }
        folders.push(folder.to_owned());
        held += count;
    }
    if held * 2 <= files.len() {
        folders.clear();
    }
    Untracked {
        count: files.len(),
        folders,
    }
}

/// Why a checkout can't be taken as it is, for the person to answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Holdup {
    /// Changes not committed, or a step of git's under way, which counts as them.
    Changes(Vec<String>),
    /// A branch of the person's own, or the commit it is detached at.
    Branch(String),
}

/// What stands between a task and the checkout: its changes not committed, else a branch other than the one tasks start
/// from, which is the person's to give up; nothing, clean on it or detached at it. A task working toward a branch other
/// than the default (ADR-093) starts from it, and the default branch, or any of `also`, isn't the person's own either.
pub fn holdup_of(
    checkout: &Checkout,
    base: &str,
    base_commit: &str,
    also: &[&str],
) -> Option<Holdup> {
    if !checkout.is_clean() {
        return Some(Holdup::Changes(checkout.uncommitted.clone()));
    }
    match checkout.branch.as_deref() {
        Some(branch) if branch == base || also.contains(&branch) => None,
        Some(branch) => Some(Holdup::Branch(branch.to_owned())),
        None if checkout.head == base_commit => None,
        None => Some(Holdup::Branch(short(&checkout.head).to_owned())),
    }
}

/// A free name for a branch: the planned one, else `-2`, `-3`…
async fn free_branch(git: &Git, path: &Path, planned: &str) -> String {
    let mut branch = planned.to_owned();
    let mut n = 2;
    while git.branch_exists(path, &branch).await {
        branch = format!("{planned}-{n}");
        n += 1;
    }
    branch
}

/// Files in a sentence: the first three, and how many more.
pub fn listed(files: &[String]) -> String {
    match files {
        [] => "Files".to_owned(),
        [one] => one.clone(),
        [first, last] => format!("{first} and {last}"),
        [first, second, third] => format!("{first}, {second} and {third}"),
        [first, second, third, more @ ..] => {
            format!("{first}, {second}, {third} and {} more", more.len())
        }
    }
}

patterns! {
    /// What git says as it refuses a switch over files it doesn't track: one the other branch has, or a folder of them
    /// where it has a file. It lists them after, a tab before each.
    OVERWRITES = any_case(r"untracked working tree files would be (?:overwritten|removed)");
    LOSES = any_case(r"would lose untracked files in them");
    /// How `read-tree`'s dry run says the same, one at a time.
    WOULD_OVERWRITE = new(r"Untracked working tree file '(.+)' would be (?:overwritten|removed)");
    WOULD_LOSE = new(r"Updating '(.+)' would lose untracked files in it");
}

/// The untracked files git refused a switch for, as it listed them, a folder of them with its slash; none for any other
/// failure.
pub fn overwritten_by(failure: &GitFailure) -> Vec<String> {
    #[derive(Clone, Copy)]
    enum Under {
        Nothing,
        Files,
        Folders,
    }
    let mut files = Vec::new();
    // Each list under what git said of it: files, or folders.
    let mut under = Under::Nothing;
    for line in failure.stderr.split('\n') {
        if OVERWRITES.test(line) {
            under = Under::Files;
        } else if LOSES.test(line) {
            under = Under::Folders;
        } else if let Some(named) = line.strip_prefix('\t') {
            match under {
                Under::Nothing => {}
                Under::Folders if !named.ends_with('/') => files.push(format!("{named}/")),
                Under::Files | Under::Folders => files.push(named.to_owned()),
            }
        } else {
            under = Under::Nothing;
        }
    }
    files
}

/// Whether git would refuse to switch a clean checkout to `commit` over files it doesn't track, asked of git without
/// changing anything: the first it names, a folder with its slash; none where it wouldn't, or where the dry run itself
/// couldn't say.
pub async fn switch_refused(git: &Git, path: &Path, commit: &str) -> Vec<String> {
    let args = ["read-tree", "-n", "-m", "-u", "HEAD", commit];
    let Err(failed) = git.git(path, args).await else {
        return Vec::new();
    };
    if let Some([_, Some(file)]) = WOULD_OVERWRITE.exec(&failed.stderr) {
        return vec![file.to_owned()];
    }
    match WOULD_LOSE.exec(&failed.stderr) {
        Some([_, Some(folder)]) => vec![format!("{folder}/")],
        _ => Vec::new(),
    }
}

/// A switch git refused over files it doesn't track, said plainly: which, and what the person does. Any other failure as
/// it was.
fn plainly(failed: GitFailed) -> GitFailed {
    let files = overwritten_by(&failed);
    if files.is_empty() {
        return failed;
    }
    let them = if files.len() == 1 { "it" } else { "them" };
    GitFailed::from(GitFailure {
        args: failed.args.clone(),
        cwd: failed.cwd.clone(),
        code: failed.code,
        stderr: format!(
            "error: it would overwrite {}, which git doesn’t track. Move or remove {them}, then try again.",
            listed(&files)
        ),
        ..GitFailure::default()
    })
}

/// A checkout taken for a task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TakenCheckout {
    /// The branch made in it.
    pub branch: String,
    /// What it was on, a branch or, detached, a commit, which it goes back to.
    pub returns_to: String,
}

/// Git refuses a switch over a file it ignores, as over any other it doesn't track, where it would otherwise write over it
/// without a word: an `.env` of the person's is as much theirs, and nothing else has it.
pub(super) const KEEPING_IGNORED: &str = "--no-overwrite-ignore";

/// Takes a clean checkout for a task: makes its branch at `start` and checks it out, with no upstream of its own, as a
/// worktree's is. Read again first, so changes made since it was read stop it. Where `start` has a file the checkout has
/// untracked, git refuses the switch, said plainly, and nothing changes.
pub async fn take_checkout(
    git: &Git,
    path: &Path,
    planned: &str,
    start: &str,
) -> Result<TakenCheckout, GitFailed> {
    let before = read_checkout(git, path).await?;
    if !before.is_clean() {
        return Err(GitFailed::from(GitFailure {
            args: vec!["switch".to_owned()],
            cwd: path.to_owned(),
            stderr: "The checkout has changes not committed.".to_owned(),
            ..GitFailure::default()
        }));
    }
    let commit = git.commit_of(path, start).await?;
    let branch = free_branch(git, path, planned).await;
    let args = [
        "switch",
        "--quiet",
        KEEPING_IGNORED,
        "--no-track",
        "--create",
        &branch,
        &commit,
    ];
    git.git(path, args).await.map_err(plainly)?;
    Ok(TakenCheckout {
        branch,
        returns_to: before.returns_to().to_owned(),
    })
}

/// What giving a checkout back did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GaveBack {
    /// It is on what it was on again.
    Back,
    /// The person had moved it themselves, so it is left where they put it.
    Moved,
    /// It has changes not committed and stays on the task's branch until they are.
    Changes(Vec<String>),
    /// Git won't switch over files it doesn't track, which the branch it goes back to has: it stays until they go.
    Overwrites(Vec<String>),
}

/// Puts a checkout back on what it was on before a task took it, where it is clean and still on the task's branch.
pub async fn give_back(
    git: &Git,
    path: &Path,
    task_branch: &str,
    returns_to: &str,
) -> Result<GaveBack, GitFailed> {
    let now = read_checkout(git, path).await?;
    if now.branch.as_deref() != Some(task_branch) {
        return Ok(GaveBack::Moved);
    }
    if !now.is_clean() {
        return Ok(GaveBack::Changes(now.uncommitted));
    }
    let detached = (!git.branch_exists(path, returns_to).await).then_some("--detach");
    let args = ["switch", "--quiet", KEEPING_IGNORED]
        .into_iter()
        .chain(detached);
    match git.git(path, args.chain([returns_to])).await {
        Ok(_) => Ok(GaveBack::Back),
        Err(failed) => {
            let files = overwritten_by(&failed);
            if files.is_empty() {
                return Err(failed);
            }
            Ok(GaveBack::Overwrites(files))
        }
    }
}
