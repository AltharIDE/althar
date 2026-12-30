//! What stands in an agent's way in a checkout: a file where it reads a folder. Each of these reads the disk, so none
//! belongs on a thread that answers a person.

use std::fs;
use std::path::{Component, Path, PathBuf, absolute};

use althar_kit::js;

use super::local_cause::{LocalCause, LocalCauseKind};

#[derive(Clone, Copy, PartialEq, Eq)]
enum What {
    File,
    Folder,
    None,
}

fn what(path: &Path) -> What {
    match fs::symlink_metadata(path) {
        Ok(found) if found.is_dir() => What::Folder,
        Ok(_) => What::File,
        Err(_) => What::None,
    }
}

/// `path.resolve(path)`: from the root, its `.` and `..` worked out by their text alone.
fn resolve(path: &Path) -> PathBuf {
    let mut whole = PathBuf::new();
    for part in absolute(path)
        .unwrap_or_else(|_| path.to_owned())
        .components()
    {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                whole.pop();
            }
            part => whole.push(part),
        }
    }
    whole
}

/// A path as an agent or a card says it, in full: its `~` this person's home, and written as this computer writes one.
fn whole(path: &str, home: &Path) -> PathBuf {
    if let Some(within) = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
        return resolve(&home.join(within));
    }
    let path = Path::new(path);
    if path.is_absolute() {
        resolve(path)
    } else {
        path.to_owned()
    }
}

/// The folder a worktree's `.git` file names after `gitdir:`.
fn gitdir_in(text: &str) -> Option<&str> {
    let ends = |c: char| matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}');
    let mut from = 0;
    loop {
        let rest = text.get(from..)?;
        if let Some(named) = rest.strip_prefix("gitdir:") {
            // What is after it may be on a line of its own.
            let named = named.trim_start_matches(js::is_space);
            let line = named.split(ends).next().unwrap_or_default();
            if !line.is_empty() {
                return Some(js::trim(line));
            }
        }
        from += rest.find(ends)? + rest.chars().find(|c| ends(*c))?.len_utf8();
    }
}

/// The repository's own checkout, which every worktree of it shares, from one's `.git` file: its gitdir, whose `commondir`
/// is the repository's `.git`. None for a worktree whose repository moved.
fn shared_root(at: &Path, git: &Path) -> Option<PathBuf> {
    let text = fs::read(git).ok()?;
    let own = resolve(&at.join(gitdir_in(&String::from_utf8_lossy(&text))?));
    let common = fs::read(own.join("commondir")).ok()?;
    let common = resolve(&own.join(js::trim(&String::from_utf8_lossy(&common))));
    Some(common.parent().unwrap_or(&common).to_owned())
}

/// The roots a checkout is in: its own, and, for a worktree, the checkout every worktree shares. None where it is in no
/// repository.
fn roots_of(folder: &Path) -> Vec<PathBuf> {
    let start = resolve(folder);
    for at in start.ancestors() {
        let git = at.join(".git");
        match what(&git) {
            What::Folder => return vec![at.to_owned()],
            What::File => {
                let mut roots = vec![at.to_owned()];
                roots.extend(shared_root(at, &git));
                return roots;
            }
            What::None => {}
        }
    }
    Vec::new()
}

/// Where a file stands where an agent reads a folder: one of its own folders in a project (`names`, its entry's
/// `project_folders`) in the checkout it starts in, the folders up to the repository's root, or the repository's own
/// checkout every worktree shares. A path the agent named is looked at first, and the first of its folders that is a file
/// is the one in the way: all there is to look at for a task that has no folder yet. None where nothing is out of place, or it
/// is somewhere Althar can't see.
pub fn stray_in(
    names: &[String],
    folder: Option<&Path>,
    named: Option<&str>,
    home: &Path,
) -> Option<PathBuf> {
    let full = named.map(|named| whole(named, home));
    if let Some(full) = full.filter(|full| full.is_absolute()) {
        for at in full.ancestors().filter(|at| at.parent().is_some()) {
            // The deepest that exists says it: a file where a folder is read.
            match what(at) {
                What::File if at != full => return Some(at.to_owned()),
                What::File | What::None => {}
                What::Folder => break,
            }
        }
    }
    let folder = folder.filter(|_| !names.is_empty())?;
    let start = resolve(folder);
    let roots = roots_of(&start);
    let top = roots.first().unwrap_or(&start).clone();
    let mut looked: Vec<PathBuf> = Vec::new();
    for at in start.ancestors() {
        looked.push(at.to_owned());
        if at == top {
            break;
        }
    }
    for root in roots {
        if !looked.contains(&root) {
            looked.push(root);
        }
    }
    looked
        .iter()
        .flat_map(|at| names.iter().map(|name| at.join(name)))
        .find(|path| what(path) == What::File)
}

/// Where a path stands within the repository a checkout is in, as every worktree of it has it (`.codex`): the same cause
/// on each task of a project, whether it is a tracked file each worktree holds or one at the checkout they share. None
/// where it is outside the checkout and the repository.
pub fn in_repository(folder: &Path, path: &Path) -> Option<String> {
    let path = resolve(path);
    std::iter::once(resolve(folder))
        .chain(roots_of(folder))
        .find_map(|root| {
            let within: Vec<_> = path
                .strip_prefix(&root)
                .ok()?
                .components()
                .map(|part| part.as_os_str().to_string_lossy())
                .collect();
            let within = within.join("/");
            (!within.is_empty() && !within.starts_with("..")).then_some(within)
        })
}

/// Whether a cause found in the checkout is still there: the file where a folder is read, still a file. None for a cause
/// that isn't one to look at again.
pub fn still_there(cause: &LocalCause, home: &Path) -> Option<bool> {
    let full = whole(cause.path.as_deref()?, home);
    match cause.kind {
        LocalCauseKind::NotAFolder => Some(what(&full) == What::File),
        LocalCauseKind::IsAFolder => Some(what(&full) == What::Folder),
        _ => None,
    }
}
