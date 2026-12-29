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
    /// Whether its first file may have been written: so taken unless an undo that keeps it says not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub begun: Option<bool>,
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

/// Keeps what a folder holds under `at`: untracked files too, but not ignored output, unless it is at one of `paths`. It
/// never moves HEAD. Of a submodule it holds the commit alone: what a turn left uncommitted inside one stays as it is.
pub async fn take_snapshot(
    git: &Git,
    cwd: &Path,
    at: &str,
    paths: &[String],
) -> Result<TurnSnapshot, GitFailed> {
    let (head, branch) = stands(git, cwd).await?;
    let tree = git.tree_with(cwd, paths).await?;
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

/// That each path is a plain file as `expected` has it, or nothing where it has none, or either without it: never a link
/// out of the worktree, nor one in a folder above it.
fn check_plain(
    cwd: &Path,
    paths: &[String],
    expected: Option<&BTreeMap<String, String>>,
) -> Restored<()> {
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
        let file = found.is_none_or(|found| found.is_file());
        let as_expected = match expected.map(|expected| expected.get(path)) {
            Some(Some(mode)) => plain(mode) && file,
            Some(None) => found.is_none(),
            None => file,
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
    expected: Option<BTreeMap<String, String>>,
) -> Restored<()> {
    let (cwd, paths) = (cwd.to_owned(), paths.to_vec());
    let check = move || check_plain(&cwd, &paths, expected.as_ref());
    on_disk(UndoRefusedWhy::Unchecked, check).await
}

/// That the paths are as `expected` left them: on its commit and branch, unedited since and with none of them staged.
async fn check(git: &Git, cwd: &Path, expected: &TurnSnapshot, paths: &[String]) -> Restored<()> {
    if stands(git, cwd).await? != (expected.head.clone(), expected.branch.clone()) {
        return Err(RestoreError::why(UndoRefusedWhy::BranchChanged));
    }
    let entries = entries(git, cwd, &expected.at, paths).await?;
    plain_paths(cwd, paths, Some(entries)).await?;
    // Whatever is ignored now: the turn, or another part of this undo, may have written the rules.
    let current = git.tree_with(cwd, paths).await?;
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
    let mut paths = match affected {
        Some(paths) => paths.to_vec(),
        None => changed_paths(git, cwd, &before.at, &after.at, None).await?,
    };
    // A name that isn't UTF-8 reads as another, which nothing is at: it would count as put back and stay as it is.
    let unread = paths
        .iter()
        .filter(|path| path.contains(char::REPLACEMENT_CHARACTER));
    let unread: Vec<String> = unread.cloned().collect();
    if !unread.is_empty() {
        return Err(RestoreError::Refused(UndoRefusedWhy::Unchecked, unread));
    }
    let original = entries(git, cwd, &before.at, &paths).await?;
    // One the ignore rules left out as the turn began may have been there, a `.env` say, and comes up as new only because
    // the turn took its line out of a `.gitignore`: it is nobody's turn's, so no undo removes it.
    let new = paths.iter().filter(|path| !original.contains_key(*path));
    let new: Vec<String> = new.cloned().collect();
    let left_out = git.ignored_at(cwd, &before.at, &new).await?;
    let left_out: HashSet<String> = left_out.into_iter().collect();
    paths.retain(|path| !left_out.contains(path));
    check(git, cwd, after, &paths).await?;
    if original.values().any(|mode| !plain(mode)) {
        return Err(RestoreError::Refused(UndoRefusedWhy::Link, paths));
    }
    Ok(RestorePlan {
        cwd: cwd.to_string_lossy().into_owned(),
        before: before.clone(),
        recovery: take_snapshot(git, cwd, recovery, &paths).await?,
        paths,
        begun: None,
    })
}

/// Who may read and write each file now: git writes a file anew as anyone's to read.
#[cfg(unix)]
fn permissions(cwd: &Path, present: &BTreeMap<String, String>) -> Vec<(PathBuf, u32)> {
    use std::os::unix::fs::PermissionsExt as _;
    let kept = present.iter().filter_map(|(path, mode)| {
        let path = cwd.join(path);
        let now = std::fs::symlink_metadata(&path).ok()?.permissions().mode() & 0o666;
        // Run by whoever may read it, where git has it run.
        let runs = if mode == "100755" {
            (now & 0o444) >> 2
        } else {
            0
        };
        Some((path, now | runs))
    });
    kept.collect()
}

#[cfg(unix)]
fn permit(kept: Vec<(PathBuf, u32)>) -> Restored<()> {
    use std::os::unix::fs::PermissionsExt as _;
    for (path, mode) in kept {
        if std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).is_err() {
            return Err(RestoreError::why(UndoRefusedWhy::Unrestored));
        }
    }
    Ok(())
}

#[cfg(not(unix))]
fn permissions(_: &Path, _: &BTreeMap<String, String>) -> Vec<(PathBuf, u32)> {
    Vec::new()
}

#[cfg(not(unix))]
fn permit(_: Vec<(PathBuf, u32)>) -> Restored<()> {
    Ok(())
}

/// Writes a plan's paths as `snapshot` has them. They have all been checked before the first is written.
async fn put_back(git: &Git, plan: &RestorePlan, snapshot: &TurnSnapshot) -> Restored<()> {
    let cwd = PathBuf::from(&plan.cwd);
    let present = entries(git, &cwd, &snapshot.at, &plan.paths).await?;
    let allowed = {
        let (cwd, present) = (cwd.clone(), present.clone());
        let read = tokio::task::spawn_blocking(move || permissions(&cwd, &present)).await;
        read.map_err(|_| RestoreError::why(UndoRefusedWhy::Unrestored))?
    };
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
    written.await??;
    on_disk(UndoRefusedWhy::Unrestored, move || permit(allowed)).await
}

/// Puts a folder's files back, checked once more first. `begins` is told before the first is written.
pub async fn apply_restore<E: From<RestoreError>>(
    git: &Git,
    plan: &RestorePlan,
    begins: impl Future<Output = Result<(), E>>,
) -> Result<(), E> {
    check(git, Path::new(&plan.cwd), &plan.recovery, &plan.paths).await?;
    begins.await?;
    Ok(put_back(git, plan, &plan.before).await?)
}

/// Puts a folder back as it was before a restore that was interrupted, or whose conversation wasn't kept: refused where
/// the folder is on another commit since, or a file is neither as it was nor as the restore writes it.
pub async fn roll_back_restore(git: &Git, plan: &RestorePlan) -> Restored<()> {
    let cwd = Path::new(&plan.cwd);
    let (recovery, paths) = (&plan.recovery, Some(plan.paths.as_slice()));
    if stands(git, cwd).await? != (recovery.head.clone(), recovery.branch.clone()) {
        return Err(RestoreError::why(UndoRefusedWhy::InterruptedBranch));
    }
    plain_paths(cwd, &plan.paths, None).await?;
    let current = git.tree_with(cwd, &plan.paths).await?;
    let from_before = changed_paths(git, cwd, &plan.before.at, &current, paths).await?;
    let from_before: HashSet<String> = from_before.into_iter().collect();
    let mut conflicts = changed_paths(git, cwd, &recovery.at, &current, paths).await?;
    conflicts.retain(|path| from_before.contains(path));
    if !conflicts.is_empty() {
        let why = UndoRefusedWhy::InterruptedFiles;
        return Err(RestoreError::Refused(why, conflicts));
    }
    put_back(git, plan, recovery).await
}
