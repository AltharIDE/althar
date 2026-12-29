//! What a task's folder held as a turn began and as it ended, and putting it back
//! (packages/runtime/src/sessions/turns/snapshots.ts). A snapshot is a commit under a private ref, independent of the
//! task's branch and staging; nothing here moves HEAD or touches the person's index.

use std::collections::{BTreeMap, HashSet};
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use althar_git::{Git, GitFailed};
use althar_kit::errors::{ErrorCode, UndoRefusedWhy};
use serde::{Deserialize, Serialize};

/// Why a folder wasn't put back, or kept.
#[derive(Debug, thiserror::Error)]
pub enum RestoreError {
    /// It could lose newer work: why, with the files it concerns.
    #[error("refused: {} {}", .0.as_str(), .1.join(", "))]
    Refused(UndoRefusedWhy, Vec<String>),
    /// Git couldn't.
    #[error(transparent)]
    Git(#[from] GitFailed),
}

impl RestoreError {
    pub(super) fn why(why: UndoRefusedWhy) -> Self {
        Self::Refused(why, Vec::new())
    }

    /// The code a client is told, for a refusal.
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::Refused(why, files) => ErrorCode::UndoRefused {
                why: *why,
                files: files.clone(),
            },
            Self::Git(_) => ErrorCode::GitFailed,
        }
    }
}

type Restored<T> = Result<T, RestoreError>;

/// A folder as it stood: the ref that keeps it, and the commit and branch it was on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnSnapshot {
    #[serde(rename = "ref")]
    pub at: String,
    pub head: String,
    pub branch: String,
}

/// A folder of a turn's, before it and once it ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderCheckpoint {
    pub id: String,
    pub path: String,
    pub before: TurnSnapshot,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<TurnSnapshot>,
}

/// What putting a folder's files back takes, checked: what they go back to, and what they were, to go back from it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestorePlan {
    pub cwd: String,
    pub before: TurnSnapshot,
    pub recovery: TurnSnapshot,
    pub paths: Vec<String>,
}

/// The names in git's output, each ended by a null.
fn names(text: &str) -> Vec<String> {
    let names = text.split('\0').filter(|name| !name.is_empty());
    names.map(str::to_owned).collect()
}

/// How many paths go to one git command.
const BATCH: usize = 100;

/// `args` and then the paths, each only ever a path as it is written.
fn literal<'a>(args: &[&'a str], paths: &'a [String]) -> Vec<&'a str> {
    let args = std::iter::once("--literal-pathspecs").chain(args.iter().copied());
    args.chain(["--"])
        .chain(paths.iter().map(String::as_str))
        .collect()
}

async fn stands(git: &Git, cwd: &Path) -> Result<(String, String), GitFailed> {
    let head = git.git(cwd, ["rev-parse", "HEAD"]).await?;
    let branch = git.git(cwd, ["rev-parse", "--symbolic-full-name", "HEAD"]);
    Ok((head, branch.await?))
}

/// Keeps what a folder holds under `at`: untracked files too, but not ignored output. It never moves HEAD.
pub async fn take_snapshot(git: &Git, cwd: &Path, at: &str) -> Result<TurnSnapshot, GitFailed> {
    let (head, branch) = stands(git, cwd).await?;
    let tree = git.tree_of(cwd).await?;
    let commit = git.commit_tree(cwd, &tree, &head, "Althar chat checkpoint");
    let commit = commit.await?;
    git.git(cwd, ["update-ref", at, &commit]).await?;
    Ok(TurnSnapshot {
        at: at.to_owned(),
        head,
        branch,
    })
}

/// The files that differ from one tree to another, a rename as the two it is; of `paths` alone, where given.
pub async fn changed_paths(
    git: &Git,
    cwd: &Path,
    from: &str,
    to: &str,
    paths: Option<&[String]>,
) -> Result<Vec<String>, GitFailed> {
    let args = ["diff", "--name-only", "--no-renames", "-z", from, to];
    let Some(paths) = paths else {
        return Ok(names(&git.exactly(cwd, literal(&args, &[])).await?));
    };
    let mut found = Vec::new();
    for batch in paths.chunks(BATCH) {
        found.extend(names(&git.exactly(cwd, literal(&args, batch)).await?));
    }
    Ok(found)
}

/// The mode of each of `paths` a tree holds.
async fn entries(
    git: &Git,
    cwd: &Path,
    tree: &str,
    paths: &[String],
) -> Result<BTreeMap<String, String>, GitFailed> {
    let mut found = BTreeMap::new();
    for batch in paths.chunks(BATCH) {
        let listed = git.exactly(cwd, literal(&["ls-tree", "-r", "-z", tree], batch));
        for line in names(&listed.await?) {
            if let Some((entry, path)) = line.split_once('\t') {
                let mode = entry.chars().take(6).collect();
                found.insert(path.to_owned(), mode);
            }
        }
    }
    Ok(found)
}

/// Whether a mode is a plain file's.
fn plain(mode: &str) -> bool {
    matches!(mode, "100644" | "100755")
}

/// Whether a path, as its repository writes it, names something inside the folder it is in, and not the folder itself.
fn inside(path: &str) -> bool {
    let mut depth = 0_usize;
    for part in Path::new(path).components() {
        match part {
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            Component::ParentDir if depth > 0 => depth -= 1,
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return false,
        }
    }
    depth > 0
}

/// What stands at a path itself, a link as a link; none where nothing does. One that can't be read is never written over.
fn at_path(path: &Path) -> Restored<Option<std::fs::FileType>> {
    match std::fs::symlink_metadata(path) {
        Ok(found) => Ok(Some(found.file_type())),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(_) => Err(RestoreError::why(UndoRefusedWhy::Unchecked)),
    }
}

/// That each path is a plain file as `expected` has it, or nothing where it has none: never a link out of the worktree,
/// nor one in a folder above it.
fn check_plain(cwd: &Path, paths: &[String], expected: &BTreeMap<String, String>) -> Restored<()> {
    for path in paths {
        let refused = |why| Err(RestoreError::Refused(why, vec![path.clone()]));
        if !inside(path) {
            return refused(UndoRefusedWhy::Outside);
        }
        let above = Path::new(path).ancestors().skip(1);
        for folder in above.filter(|folder| !folder.as_os_str().is_empty()) {
            if at_path(&cwd.join(folder))?.is_some_and(|found| !found.is_dir()) {
                return refused(UndoRefusedWhy::FolderChanged);
            }
        }
        let found = at_path(&cwd.join(path))?;
        let as_expected = match expected.get(path) {
            Some(mode) => plain(mode) && found.is_none_or(|found| found.is_file()),
            None => found.is_none(),
        };
        if !as_expected {
            return refused(UndoRefusedWhy::FileChanged);
        }
    }
    Ok(())
}

/// Work on files, off the threads that answer; where it was stopped short, `short`.
async fn on_disk(
    short: UndoRefusedWhy,
    work: impl FnOnce() -> Restored<()> + Send + 'static,
) -> Restored<()> {
    let done = tokio::task::spawn_blocking(work).await;
    done.unwrap_or_else(|_| Err(RestoreError::why(short)))
}

async fn plain_paths(
    cwd: &Path,
    paths: &[String],
    expected: BTreeMap<String, String>,
) -> Restored<()> {
    let (cwd, paths) = (cwd.to_owned(), paths.to_vec());
    let check = move || check_plain(&cwd, &paths, &expected);
    on_disk(UndoRefusedWhy::Unchecked, check).await
}

/// That the paths are as `expected` left them: on its commit and branch, unedited since and with none of them staged.
async fn check(git: &Git, cwd: &Path, expected: &TurnSnapshot, paths: &[String]) -> Restored<()> {
    if stands(git, cwd).await? != (expected.head.clone(), expected.branch.clone()) {
        return Err(RestoreError::why(UndoRefusedWhy::BranchChanged));
    }
    let entries = entries(git, cwd, &expected.at, paths).await?;
    plain_paths(cwd, paths, entries).await?;
    let current = git.tree_of(cwd).await?;
    let conflicts = changed_paths(git, cwd, &expected.at, &current, Some(paths)).await?;
    if !conflicts.is_empty() {
        return Err(RestoreError::Refused(UndoRefusedWhy::Edited, conflicts));
    }
    for batch in paths.chunks(BATCH) {
        let args = literal(&["diff", "--cached", "--name-only", "-z"], batch);
        let staged = names(&git.exactly(cwd, args).await?);
        if !staged.is_empty() {
            return Err(RestoreError::Refused(UndoRefusedWhy::Staged, staged));
        }
    }
    Ok(())
}

/// Checks a folder can go from `after` back to `before`, in `affected` or all that changed between them, and keeps what it
/// holds now under `recovery`: before any folder's files are written. The recovery refs outlive a restore that failed.
pub async fn plan_restore(
    git: &Git,
    cwd: &Path,
    (before, after): (&TurnSnapshot, &TurnSnapshot),
    recovery: &str,
    affected: Option<&[String]>,
) -> Restored<RestorePlan> {
    let paths = match affected {
        Some(paths) => paths.to_vec(),
        None => changed_paths(git, cwd, &before.at, &after.at, None).await?,
    };
    check(git, cwd, after, &paths).await?;
    let original = entries(git, cwd, &before.at, &paths).await?;
    if original.values().any(|mode| !plain(mode)) {
        return Err(RestoreError::Refused(UndoRefusedWhy::Link, paths));
    }
    Ok(RestorePlan {
        cwd: cwd.to_string_lossy().into_owned(),
        before: before.clone(),
        recovery: take_snapshot(git, cwd, recovery).await?,
        paths,
    })
}

/// Writes a plan's paths as `snapshot` has them. They have all been checked before the first is written.
async fn put_back(git: &Git, plan: &RestorePlan, snapshot: &TurnSnapshot) -> Restored<()> {
    let cwd = PathBuf::from(&plan.cwd);
    let present = entries(git, &cwd, &snapshot.at, &plan.paths).await?;
    let gone = plan
        .paths
        .iter()
        .filter(|path| !present.contains_key(*path));
    let (gone, from): (Vec<String>, _) = (gone.cloned().collect(), cwd.clone());
    // Each a single checked plain file, never a folder: taking it away is the restore itself.
    let removed = move || {
        for path in gone {
            match std::fs::remove_file(from.join(&path)) {
                Err(error) if error.kind() != ErrorKind::NotFound => {
                    return Err(RestoreError::Refused(
                        UndoRefusedWhy::Unrestored,
                        vec![path],
                    ));
                }
                _ => {}
            }
        }
        Ok(())
    };
    on_disk(UndoRefusedWhy::Unrestored, removed).await?;
    let present: Vec<String> = present.into_keys().collect();
    let (at, inside) = (snapshot.at.as_str(), cwd.as_path());
    // `checkout-index` writes from an index of its own, binary files as they are.
    let written = git.untouched(inside, |git| async move {
        git.git(inside, ["read-tree", at]).await?;
        for batch in present.chunks(BATCH) {
            let args = ["checkout-index", "--force", "--"].into_iter();
            let args = args.chain(batch.iter().map(String::as_str));
            git.git(inside, args).await?;
        }
        Ok::<(), GitFailed>(())
    });
    Ok(written.await??)
}

/// Puts a folder's files back, checked once more first.
pub async fn apply_restore(git: &Git, plan: &RestorePlan) -> Restored<()> {
    check(git, Path::new(&plan.cwd), &plan.recovery, &plan.paths).await?;
    put_back(git, plan, &plan.before).await
}

/// Puts a folder back as it was before a restore that was interrupted, or whose conversation wasn't kept: refused where
/// the folder is on another commit since, or a file is neither as it was nor as the restore writes it.
pub async fn roll_back_restore(git: &Git, plan: &RestorePlan) -> Restored<()> {
    let cwd = Path::new(&plan.cwd);
    let (recovery, paths) = (&plan.recovery, Some(plan.paths.as_slice()));
    if stands(git, cwd).await? != (recovery.head.clone(), recovery.branch.clone()) {
        return Err(RestoreError::why(UndoRefusedWhy::InterruptedBranch));
    }
    let current = git.tree_of(cwd).await?;
    let from_before = changed_paths(git, cwd, &plan.before.at, &current, paths).await?;
    let from_before: HashSet<String> = from_before.into_iter().collect();
    let mut conflicts = changed_paths(git, cwd, &recovery.at, &current, paths).await?;
    conflicts.retain(|path| from_before.contains(path));
    if !conflicts.is_empty() {
        let why = UndoRefusedWhy::InterruptedFiles;
        return Err(RestoreError::Refused(why, conflicts));
    }
    let entries = entries(git, cwd, &current, &plan.paths).await?;
    plain_paths(cwd, &plan.paths, entries).await?;
    put_back(git, plan, recovery).await
}
