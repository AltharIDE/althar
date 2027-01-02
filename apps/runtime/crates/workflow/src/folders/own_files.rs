//! What a task's own folder holds beside its repositories' worktrees (packages/runtime/src/workflow/tasks/folderCleanup.ts):
//! what agents' tools keep there, which is never anyone's work, the empty placeholders an agent's sandbox leaves, and what
//! its agents wrote there rather than in a repository, which nothing else keeps. All of it reads the disk as it goes: never
//! on a thread that answers.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use althar_agents::processes::clean_up;
use althar_rt_place::worktrees::removal::is_aside;

/// What agents' tools keep in a task's own folder as they start there: their state, never anyone's work. Althar's own
/// (`.althar`) holds the files the person sent its lead, which are copies.
const LEFT_BY_TOOLS: [&str; 8] = [
    ".althar",
    ".claude",
    ".codex",
    ".cursor",
    ".gemini",
    ".opencode",
    ".playwright-mcp",
    ".DS_Store",
];

/// The names an agent's sandbox guards in the folder it starts in, and leaves there as it ends as empty files and folders:
/// one at such a name holding nothing is no one's work.
const GUARDED: [&str; 14] = [
    ".agents",
    ".aws",
    ".bash_profile",
    ".bashrc",
    ".git",
    ".gitconfig",
    ".gitmodules",
    ".idea",
    ".mcp.json",
    ".profile",
    ".ripgreprc",
    ".vscode",
    ".zprofile",
    ".zshrc",
];

fn is_one(names: &[&str], name: &OsStr) -> bool {
    names.iter().any(|one| OsStr::new(one) == name)
}

/// What is at a path, deepest first, each with whether it is a folder, where it is only empty files and folders, as a
/// sandbox's placeholder; none where anything else is in it, or it can't be read.
fn hollow(path: &Path) -> Option<Vec<(PathBuf, bool)>> {
    let mut found = Vec::new();
    let mut left = vec![path.to_owned()];
    while let Some(next) = left.pop() {
        let stats = match std::fs::symlink_metadata(&next) {
            Ok(stats) => stats,
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(_) => return None,
        };
        if stats.is_dir() {
            match std::fs::read_dir(&next) {
                Ok(entries) => {
                    for entry in entries {
                        left.push(entry.ok()?.path());
                    }
                }
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(_) => return None,
            }
            found.push((next, true));
        } else if stats.is_file() && stats.len() == 0 {
            found.push((next, false));
        } else {
            return None;
        }
    }
    found.reverse();
    Some(found)
}

/// How many files are at a path, itself or under it, and an empty folder as one: a link counts, and what can't be read
/// counts as one, as it may be someone's.
fn files_in(path: &Path) -> i64 {
    let mut count = 0;
    let mut left = vec![path.to_owned()];
    while let Some(next) = left.pop() {
        let listed = std::fs::symlink_metadata(&next).and_then(|stats| {
            if !stats.is_dir() {
                return Ok(None);
            }
            let entries = std::fs::read_dir(&next)?.map(|entry| entry.map(|entry| entry.path()));
            entries.collect::<Result<Vec<_>, _>>().map(Some)
        });
        match listed {
            Ok(Some(entries)) if !entries.is_empty() => left.extend(entries),
            Ok(_) => count += 1,
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(_) => count += 1,
        }
    }
    count
}

fn names_in(folder: &Path) -> std::io::Result<Vec<OsString>> {
    let entries = std::fs::read_dir(folder)?;
    entries
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect()
}

/// How many files of its own a task's folder holds beside its worktrees (`own`, by name) and what agents' tools keep there.
/// Only what a sandbox leaves at a name it guards, holding nothing, counts nothing: an empty file or folder anywhere else is
/// someone's. None where the folder can't be read, which git reads a worktree in all the same.
pub(super) fn files_of_its_own(folder: &Path, own: &HashSet<OsString>) -> Option<i64> {
    let names = match names_in(folder) {
        Ok(names) => names,
        // Gone meanwhile holds nothing.
        Err(error) if error.kind() == ErrorKind::NotFound => return Some(0),
        Err(_) => return None,
    };
    let its_own = names
        .iter()
        // Nor what a removal that stopped half way left there.
        .filter(|name| !(own.contains(*name) || is_one(&LEFT_BY_TOOLS, name) || is_aside(name)));
    let counted = its_own.map(|name| {
        let path = folder.join(name);
        if is_one(&GUARDED, name) && hollow(&path).is_some() {
            0
        } else {
            files_in(&path)
        }
    });
    Some(counted.sum())
}

/// Removes a task's own folder once nothing is left in it but what agents' tools keep there, and a sandbox's placeholders.
/// A placeholder goes an empty file and an empty folder at a time, never whole, so what was written into it meanwhile stays,
/// and the folder with it. Only for a folder that is its task's alone, as it goes under the folder's lock with its task's
/// agents, runs and terminals stopped.
pub(super) fn erase_empty(folder: &Path) {
    // One that went already stays gone; one with files of its own stays, held for them where its task is listed.
    let Ok(left) = names_in(folder) else {
        return;
    };
    if files_of_its_own(folder, &HashSet::new()) != Some(0) {
        return;
    }
    for name in left {
        let path = folder.join(&name);
        if is_one(&LEFT_BY_TOOLS, &name) {
            clean_up(&path, "what agents' tools kept in a finished task's folder");
        } else if is_aside(&name) {
            clean_up(&path, "what a removal that stopped half way left");
        } else if is_one(&GUARDED, &name) {
            for (part, is_folder) in hollow(&path).unwrap_or_default() {
                let empty = || std::fs::symlink_metadata(&part).is_ok_and(|stats| stats.len() == 0);
                // A folder goes only if it is empty, as the system says, and one that isn't stays.
                if is_folder {
                    let _ = std::fs::remove_dir(&part);
                } else if empty() {
                    let _ = std::fs::remove_file(&part);
                }
            }
        }
        // Anything else that came meanwhile stays, and the folder with it.
    }
    let _ = std::fs::remove_dir(folder);
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn worktrees(names: &[&str]) -> HashSet<OsString> {
        names.iter().map(OsString::from).collect()
    }

    #[test]
    fn counts_what_agents_wrote_and_neither_tools_state_nor_empty_placeholders() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path();
        for name in ["api", ".claude", ".aws/sso", ".git", "report/pictures"] {
            fs::create_dir_all(folder.join(name)).unwrap();
        }
        fs::write(folder.join("api/code.ts"), "code").unwrap();
        fs::write(folder.join(".claude/state.json"), "{}").unwrap();
        fs::write(folder.join(".bashrc"), "").unwrap();
        fs::write(folder.join(".git/HEAD"), "").unwrap();
        // The empty folder is one, wherever it is.
        assert_eq!(files_of_its_own(folder, &worktrees(&["api"])), Some(1));
        fs::write(folder.join("report/one.md"), "one").unwrap();
        fs::write(folder.join("empty"), "").unwrap();
        assert_eq!(files_of_its_own(folder, &worktrees(&["api"])), Some(3));
        // Something in a guarded place is someone's, and all that is there with it.
        fs::write(folder.join(".aws/credentials"), "mine").unwrap();
        assert_eq!(files_of_its_own(folder, &worktrees(&["api"])), Some(5));
        assert_eq!(
            files_of_its_own(&folder.join("gone"), &HashSet::new()),
            Some(0)
        );
    }

    #[test]
    fn erases_only_a_folder_nobody_wrote_in() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("task");
        for name in [".codex/sessions", ".git/objects", ".agents"] {
            fs::create_dir_all(folder.join(name)).unwrap();
        }
        fs::write(folder.join(".codex/log"), "log").unwrap();
        fs::write(folder.join(".gitconfig"), "").unwrap();
        fs::write(folder.join("notes.md"), "kept").unwrap();
        erase_empty(&folder);
        // Someone's file is in it: nothing of it goes, tools' state neither.
        assert!(folder.join(".codex/log").exists() && folder.join(".gitconfig").exists());
        fs::remove_file(folder.join("notes.md")).unwrap();
        erase_empty(&folder);
        assert!(!folder.exists());
        erase_empty(&folder);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_at_a_guarded_name_is_someones() {
        let root = tempfile::tempdir().unwrap();
        let (folder, theirs) = (root.path().join("task"), root.path().join("theirs"));
        fs::create_dir(&folder).unwrap();
        fs::create_dir(&theirs).unwrap();
        std::os::unix::fs::symlink(&theirs, folder.join(".aws")).unwrap();
        assert_eq!(files_of_its_own(&folder, &HashSet::new()), Some(1));
        erase_empty(&folder);
        assert!(folder.join(".aws").exists() && theirs.exists());
    }
}
