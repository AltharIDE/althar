//! A checkout git was stopped in the middle of moving, as a fast-forward its computer or Althar went down in: some files as the
//! move has them, some as they were, and the branch where it was. It goes back to how the branch has it, only while every file
//! the move changes is exactly as one side or the other has it, so nothing anyone wrote is lost.

use std::fs;
use std::path::Path;
use std::time::Duration;

use althar_git::{Git, GitFailed};

use super::local_merge::SUBMODULE;

/// How long git has to move a checkout's files: as long as it takes, since one stopped partway leaves them half moved. A day
/// is only so that one that hangs isn't waited for until Althar quits.
pub const AS_LONG_AS_IT_TAKES: Duration = Duration::from_secs(24 * 60 * 60);

/// A file as a commit has it: its mode and its blob, both of zeros where it has none.
#[derive(PartialEq, Eq)]
struct Side {
    mode: String,
    id: String,
}

impl Side {
    fn is_there(&self) -> bool {
        self.mode.bytes().any(|digit| digit != b'0')
    }
}

/// A path two commits have differently, as each has it.
struct Touched {
    path: String,
    sides: [Side; 2],
    /// A merge is under way on it.
    unmerged: bool,
}

/// What `git diff --raw --no-abbrev -z` lists.
fn listed(raw: &str) -> Vec<Touched> {
    let fields: Vec<&str> = raw.split('\0').collect();
    let entries = fields.as_chunks().0.iter();
    let read = entries.filter_map(|[entry, path]| {
        let mut said = entry.strip_prefix(':')?.split(' ');
        let mut next = || said.next().unwrap_or_default();
        let (modes, ids) = ([next(), next()], [next(), next()]);
        let side = |at: usize| Side {
            mode: modes[at].to_owned(),
            id: ids[at].to_owned(),
        };
        Some(Touched {
            path: (*path).to_owned(),
            sides: [side(0), side(1)],
            unmerged: next().starts_with('U'),
        })
    });
    read.collect()
}

async fn differing(
    git: &Git,
    checkout: &Path,
    between: &[&str],
) -> Result<Vec<Touched>, GitFailed> {
    let mut args = vec!["diff", "--raw", "--no-abbrev", "--no-renames"];
    args.extend(["--ignore-submodules=none", "-z"]);
    args.extend(between);
    Ok(listed(&git.exactly(checkout, args).await?))
}

/// Lines for `git update-index -z --index-info`: a path's one side, or that it goes.
fn info<'a>(of: impl Iterator<Item = (&'a str, &'a Side)>) -> String {
    let line = |(path, side): (&str, &Side)| format!("{} {}\t{path}\0", side.mode, side.id);
    of.map(line).collect()
}

/// Whether a file is at `path`, a link too; a folder there is none of git's own.
fn is_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|there| !there.is_dir())
}

/// Removes a file a move made, and the folders it leaves empty.
fn remove(checkout: &Path, path: &str) -> std::io::Result<()> {
    let file = checkout.join(path);
    fs::remove_file(&file)?;
    let folders = file.ancestors().skip(1);
    for folder in folders.take_while(|folder| *folder != checkout) {
        if fs::remove_dir(folder).is_err() {
            break;
        }
    }
    Ok(())
}

/// Puts a checkout back as `at`, the commit its branch is at, has it, where a move between that and `other` stopped partway:
/// the files that are neither one's, for which all stays as it is. Nothing is done where nothing of the move was.
pub async fn put_back(
    git: &Git,
    checkout: &Path,
    [at, other]: [&str; 2],
) -> Result<Vec<String>, GitFailed> {
    let touched = differing(git, checkout, &[at, other]).await?;
    let staged = differing(git, checkout, &["--cached", at]).await?;
    let is_staged = |path: &str| staged.iter().find(|one| one.path == path);
    // A submodule's checkout never moves with it, so only its commit in the index does.
    let is_submodule = |one: &Touched| one.sides.iter().any(|side| side.mode == SUBMODULE);
    let files: Vec<&Touched> = touched.iter().filter(|one| !is_submodule(one)).collect();
    let mut unlike = Vec::new();
    for side in 0..2 {
        let there = files.iter().filter(|one| one.sides[side].is_there());
        let there = info(there.map(|one| (one.path.as_str(), &one.sides[side])));
        unlike.push(git.unlike(checkout, there).await?);
    }
    let is_as = |one: &Touched, side: usize| match one.sides[side].is_there() {
        true => !unlike[side].contains(&one.path),
        false => !is_file(&checkout.join(&one.path)),
    };
    let mut neither: Vec<String> = Vec::new();
    for one in &touched {
        let index = is_staged(&one.path);
        let staged_else = index.is_some_and(|is| is.unmerged || is.sides[1] != one.sides[1]);
        let written_else = !is_submodule(one) && !is_as(one, 0) && !is_as(one, 1);
        if staged_else || written_else {
            neither.push(one.path.clone());
        }
    }
    if neither.iter().any(|path| !checkout.join(path).exists()) {
        // One a sparse checkout leaves out is nowhere, as it should be.
        let marked = git.exactly(checkout, ["ls-files", "-t", "-z"]).await?;
        let left_out: Vec<&str> = marked
            .split('\0')
            .filter_map(|entry| entry.strip_prefix("S "))
            .collect();
        neither.retain(|path| checkout.join(path).exists() || !left_out.contains(&path.as_str()));
    }
    if !neither.is_empty() {
        return Ok(neither);
    }
    let moved: Vec<&&Touched> = files
        .iter()
        .filter(|one| !is_as(one, 0) && is_as(one, 1))
        .collect();
    let indexed = touched.iter().filter(|one| {
        is_staged(&one.path).is_some() || moved.iter().any(|moved| moved.path == one.path)
    });
    let indexed = info(indexed.map(|one| (one.path.as_str(), &one.sides[0])));
    if indexed.is_empty() {
        return Ok(neither);
    }
    // The index first: while another git holds it, this fails, and no file is touched.
    let index = ["update-index", "-z", "--index-info"];
    git.with_input(checkout, indexed, index).await?;
    for one in moved.iter().filter(|one| !one.sides[0].is_there()) {
        remove(checkout, &one.path).map_err(|error| {
            GitFailed::telling(&["checkout-index"], checkout, error.to_string())
        })?;
    }
    // One that went by another name's removal, where a disk takes both for one, comes back too.
    let written = files.iter().filter(|one| {
        let is_there = is_file(&checkout.join(&one.path));
        one.sides[0].is_there() && (!is_as(one, 0) || !is_there)
    });
    let written: String = written.flat_map(|one| [one.path.as_str(), "\0"]).collect();
    let write = ["checkout-index", "--force", "-z", "--stdin"];
    git.with_input(checkout, written, write).await?;
    let refresh = ["update-index", "-q", "--refresh"];
    git.outcome(checkout, refresh).await;
    Ok(neither)
}
