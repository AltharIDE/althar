//! Whether a linked worktree still reaches its repository, read from the files git keeps, without running git
//! (packages/runtime/src/kit/git/worktreeLinks.ts): its `.git` file names the folder in the repository's
//! `.git/worktrees/` that is its git directory, and that folder's `gitdir` file names the worktree's `.git` back. Either
//! path may be relative (`worktree.useRelativePaths`). Moving the repository, the worktrees or the folders above them, as a
//! profile moved from a Flatpak to a native build does, leaves one side naming where things were.

use std::fs;
use std::path::{Path, PathBuf};

use crate::files::text_of;
use crate::js;
use crate::paths;

/// Why a worktree's link is broken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrokenWhy {
    /// Its `.git` file names no git directory.
    Gitfile,
    /// It names one that isn't there.
    Gitdir,
    /// It names one whose back-link names another place.
    BackLink,
}

impl BrokenWhy {
    /// Its word, as it is kept.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gitfile => "gitfile",
            Self::Gitdir => "gitdir",
            Self::BackLink => "back_link",
        }
    }
}

/// The state of the link between a folder and the repository it is a worktree of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// It reaches its repository, and its repository it.
    Fine,
    /// Its folder isn't there: nothing to repair here ("its folder isn't on this computer").
    Missing,
    /// Not a linked worktree: no `.git`, or a `.git` folder of its own, a repository's main checkout.
    NotLinked,
    /// It doesn't reach its repository, or its repository it.
    Broken {
        /// Which side broke.
        why: BrokenWhy,
        /// The git directory its `.git` names, where it names one.
        gitdir: Option<PathBuf>,
    },
}

/// Which branch a broken folder is on, as Althar knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OnBranch {
    /// Not known.
    Unknown,
    /// None, ever: a review's copy.
    Never,
    /// This one.
    Named(String),
}

/// Why repairing a broken folder would take a record that is another's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Taken {
    /// The folder that has it.
    Folder(PathBuf),
    /// The branch it is on.
    Branch(String),
}

fn same(one: &Path, other: &Path) -> bool {
    match (fs::canonicalize(one), fs::canonicalize(other)) {
        (Ok(one), Ok(other)) => one == other,
        _ => paths::resolve(one, "") == paths::resolve(other, ""),
    }
}

/// The git directory a `.git` file names: `^gitdir:\s*(.+?)\s*$`, line by line. The space after its name may be a line's
/// end, and where nothing but space follows, the last of it that ends no line is what it names.
fn gitdir_named(text: &str) -> Option<&str> {
    js::lines(text).find_map(|line| {
        let after = line.strip_prefix("gitdir:")?;
        let named = js::trim_start(after);
        if named.is_empty() {
            let (at, last) = after.char_indices().rfind(|(_, c)| !js::is_line_end(*c))?;
            return after.get(at..at + last.len_utf8());
        }
        Some(js::trim_end(js::line(named)))
    })
}

/// Whether a path is a folder itself, not a link to one; none where it isn't there.
fn is_folder(path: &Path) -> Option<bool> {
    fs::symlink_metadata(path).ok().map(|found| found.is_dir())
}

/// The state of the link between a folder and the repository it is a worktree of.
pub fn link_of(folder: &Path) -> Link {
    if !folder.exists() {
        return Link::Missing;
    }
    let dot_git = paths::join(folder, ".git");
    let file = match is_folder(&dot_git) {
        Some(false) => text_of(&dot_git),
        _ => None,
    };
    let Some(file) = file else {
        return Link::NotLinked;
    };
    let Some(named) = gitdir_named(&file) else {
        return Link::Broken {
            why: BrokenWhy::Gitfile,
            gitdir: None,
        };
    };
    let gitdir = paths::resolve(folder, named);
    let broken = |why, gitdir| Link::Broken {
        why,
        gitdir: Some(gitdir),
    };
    if !gitdir.join("HEAD").exists() {
        return broken(BrokenWhy::Gitdir, gitdir);
    }
    // A submodule's git directory names no worktree back; a worktree's does.
    if !gitdir.join("gitdir").exists() {
        return Link::Fine;
    }
    match named_by(&gitdir) {
        Some(back) if same(&back, &dot_git) => Link::Fine,
        _ => broken(BrokenWhy::BackLink, gitdir),
    }
}

fn read(file: &Path) -> Option<String> {
    text_of(file).map(|text| js::trim(&text).to_owned())
}

/// The git directory a repository's worktrees share, from its main checkout: its `.git`, or what a `.git` file names,
/// through its `commondir`.
fn common_dir_of(root: &Path) -> Option<PathBuf> {
    let dot_git = paths::join(root, ".git");
    if is_folder(&dot_git)? {
        return Some(dot_git);
    }
    let file = read(&dot_git)?;
    let gitdir = paths::resolve(root, gitdir_named(&file)?);
    Some(match read(&gitdir.join("commondir")) {
        Some(common) => paths::resolve(&gitdir, common),
        None => gitdir,
    })
}

/// Whether what is at a folder is a worktree of the repository checked out at `root`: another clone put in its place isn't,
/// nor a folder whose `.git` is gone, which git answers for from a repository above it, where there is one, nor a link to a
/// worktree somewhere else.
pub fn is_worktree_of(folder: &Path, root: &Path) -> bool {
    let is_file = |path: &Path| fs::symlink_metadata(path).is_ok_and(|found| found.is_file());
    if is_folder(folder) != Some(true) || !is_file(&paths::join(folder, ".git")) {
        return false;
    }
    matches!((common_dir_of(folder), common_dir_of(root)), (Some(own), Some(its)) if same(&own, &its))
}

/// Whether somebody locked a worktree (`git worktree lock`): then it isn't Althar's to remove.
pub fn is_locked(folder: &Path) -> bool {
    let file = read(&paths::join(folder, ".git"));
    let named = file.as_deref().and_then(gitdir_named);
    named.is_some_and(|named| paths::resolve(folder, named).join("locked").exists())
}

/// The worktree a repository's record of one names, by its `gitdir` file: that worktree's `.git`. None where it names
/// none.
fn named_by(record: &Path) -> Option<PathBuf> {
    let back = read(&record.join("gitdir")).filter(|back| !back.is_empty())?;
    Some(paths::resolve(record, back))
}

/// The record in a repository that `git worktree repair` joins a broken folder to: one whose `gitdir` names this folder,
/// which git puts right first; else the git directory its `.git` names, where that is there; else the record by that git
/// directory's name, which git infers it by. None where there is none, and git has nothing to join it to.
fn record_for(folder: &Path, link: &Link, common: &Path) -> Option<PathBuf> {
    let records = common.join("worktrees");
    let mut all: Vec<PathBuf> = fs::read_dir(&records)
        .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default();
    // In the order Node lists a folder in.
    all.sort();
    let dot_git = paths::join(folder, ".git");
    let own = all
        .into_iter()
        .find(|record| named_by(record).is_some_and(|named| same(&named, &dot_git)));
    if own.is_some() {
        return own;
    }
    let Link::Broken {
        gitdir: Some(gitdir),
        ..
    } = link
    else {
        return None;
    };
    if gitdir.join("HEAD").exists() {
        return Some(gitdir.clone());
    }
    let by_name = records.join(gitdir.file_name().unwrap_or_default());
    by_name.join("HEAD").exists().then_some(by_name)
}

/// Whether repairing a broken folder would join it to a record in its repository that is another worktree's. Git names a
/// repository's records of its worktrees by their folders' names, and every task's worktree of a repository has the same
/// name, so they are `<name>`, `<name>1`, …; a prune frees the name of one whose folder moved, and the next worktree made
/// takes it. A moved folder's `.git` then names another task's record, and git's repair would point that record at it, with
/// the other task's HEAD, branch and index. A record is this folder's to take where it names this folder, or a place whose
/// folder isn't there (a folder that is there, its `.git` gone or not, is another's, which a detached review's copy has no
/// branch to tell apart), and where `branch` says which branch the folder is on, if it is on one, the record isn't on
/// another. None where the record is free, or there is none.
pub fn taken_from(folder: &Path, link: &Link, root: &Path, branch: &OnBranch) -> Option<Taken> {
    let common = common_dir_of(root)?;
    let record = record_for(folder, link, &common)?;
    if let Some(owner) = named_by(&record).as_deref().and_then(Path::parent)
        && !same(owner, folder)
        && owner.exists()
    {
        return Some(Taken::Folder(owner.to_owned()));
    }
    let head = read(&record.join("HEAD"))?;
    // `^ref:\s*refs\/heads\/(.+)$`, of the whole file.
    let on = js::trim_start(head.strip_prefix("ref:")?).strip_prefix("refs/heads/")?;
    if on.is_empty() || js::line(on) != on {
        return None;
    }
    let elsewhere = match branch {
        OnBranch::Unknown => false,
        OnBranch::Never => true,
        OnBranch::Named(branch) => on != branch,
    };
    elsewhere.then(|| Taken::Branch(on.to_owned()))
}

/// The worktree a folder is in, at or above it but not above `within`: the nearest folder with a `.git` in it. None where
/// there is none, and for a folder that isn't in `within`.
pub fn worktree_at(folder: &Path, within: &Path) -> Option<PathBuf> {
    let top = paths::resolve(within, "");
    let at = paths::resolve(folder, "");
    // By their folders, never their text: `trees-old` isn't in `trees`.
    let above = paths::under(&at, &top)?;
    at.ancestors()
        .take(above + 1)
        .find(|at| at.join(".git").exists())
        .map(Path::to_path_buf)
}

/// What git says when it can't open a worktree for its link, whichever side of it broke, in any case.
const BROKEN_LINK: [&str; 8] = [
    "gitfile does not point to a valid repository",
    "invalid gitfile format",
    "not a git repository",
    ".git file broken",
    "unable to locate repository",
    "gitdir incorrect",
    "gitdir unreadable",
    "gitdir file points to non-existent location",
];

/// Whether git itself, in its own `fatal:` or `error:` line, not a host's `remote:` one or a hook's, said a folder's link
/// to its repository broke.
pub fn link_broke(stderr: &str) -> bool {
    stderr.split('\n').any(|line| {
        (line.starts_with("fatal: ") || line.starts_with("error: "))
            && BROKEN_LINK
                .iter()
                .any(|said| js::contains_any_case(line, said))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_git_directory_a_file_names() {
        for (text, named) in [
            ("gitdir: /a/b\n", Some("/a/b")),
            ("x\ngitdir:/a b  \r\n", Some("/a b")),
            ("gitdir:\n  /a\nmore", Some("/a")),
            ("gitdir: \t\n", Some("\t")),
            ("gitdir:\n\n", None),
            (" gitdir: /a", None),
            ("", None),
        ] {
            assert_eq!(gitdir_named(text), named, "{text:?}");
        }
    }
}
