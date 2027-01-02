//! Whose a stash entry is.

use super::GitCall;
use crate::context::RuleContext;
use crate::js::{self, pattern::patterns};
use crate::paths::Paths;
use crate::system::{Asked, Disk};

patterns! {
    /// An entry's place: `stash@{2}`, or `2`.
    PLACE = new(r"^(?:stash@\{(\d+)\}|(\d+))$");
}

/// A repository's stash entries' messages, `stash@{0}` first, from git's own record of them (the stash's reflog in the
/// git folder its worktrees share); none where it can't be read.
pub(crate) fn stashes_in<D: Disk + ?Sized>(disk: &D, folder: &str) -> Vec<String> {
    let paths = if disk.is_windows() {
        Paths::windows(folder, Vec::new())
    } else {
        Paths::posix(folder)
    };
    record_in(disk, &paths, folder).map_or_else(Vec::new, |record| {
        record
            .split('\n')
            .filter(|line| !line.is_empty())
            .map(|line| {
                line.split_once('\t')
                    .map_or(line, |(_, after)| after)
                    .to_owned()
            })
            .rev()
            .collect()
    })
}

/// The stash's reflog.
fn record_in<D: Disk + ?Sized>(disk: &D, paths: &Paths, folder: &str) -> Option<String> {
    let mut at = folder;
    while !disk.exists(&paths.join(&[at, ".git"])) {
        let parent = paths.dirname(at);
        if parent == at {
            return None;
        }
        at = parent;
    }
    let dot_git = paths.join(&[at, ".git"]);
    let linked = if disk.is_folder(&dot_git) {
        None
    } else {
        let link = disk.read(&dot_git)?;
        link.split(js::ends_line)
            .find_map(|line| line.strip_prefix("gitdir: "))
            .map(|path| js::trim(path).to_owned())
    };
    let own = linked.map_or(dot_git, |linked| paths.resolve(&[at, &linked]));
    let shared = paths.join(&[&own, "commondir"]);
    let common = if disk.exists(&shared) {
        paths.resolve(&[&own, js::trim(&disk.read(&shared)?)])
    } else {
        own
    };
    disk.read(&paths.join(&[&common, "logs", "refs", "stash"]))
}

/// Whether a `git stash pop` or `drop` takes an entry the task made itself: one stashed on its branch, as git names it in
/// the entry (`On althar/retry: wip`), found by its place (`stash@{2}`, `2`, or the newest where none is named). Clearing
/// the stash takes every entry, so never.
pub(super) fn own_stash(git: &GitCall, context: &RuleContext, asked: &Asked<'_>) -> bool {
    let Some(branch) = &context.task_branch else {
        return false;
    };
    if js::word(&git.args, 0) == "clear" {
        return false;
    }
    let named: Vec<&String> = js::rest(&git.args, 1)
        .iter()
        .filter(|arg| !arg.starts_with('-'))
        .collect();
    let place = match named.as_slice() {
        [] => Some(0),
        [place] => PLACE
            .exec::<3>(place)
            .and_then(|[_, whole, bare]| whole.or(bare)?.parse::<usize>().ok()),
        _ => None,
    };
    let (Some(place), Some(disk)) = (place, asked.disk(&git.cwd)) else {
        return false;
    };
    disk.stashes(&git.cwd).get(place).is_some_and(|message| {
        [format!("On {branch}: "), format!("WIP on {branch}: ")]
            .iter()
            .any(|start| message.starts_with(start))
    })
}
