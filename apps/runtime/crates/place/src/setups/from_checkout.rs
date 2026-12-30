//! What a task's folder takes from the person's checkout as it is set up (packages/runtime/src/workspace/launches/fromCheckout.ts;
//! ADR-080): the ignored files a recorded setup copies, and, before an install, the packages the checkout has installed. Each
//! is a clone where the disk can make one, and what the thread says of the setup names what was cloned and what was copied,
//! so a slow start says why. All of it waits on the disk.

use std::path::{Component, Path, PathBuf};
use std::sync::atomic::Ordering;

use althar_kit::files::real_path;
use althar_rules::reach::Installed;

use super::clones::{Made, Stop, clone_or_copy, clone_tree};

/// Where a path in the worktree stands for a copy.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    /// A folder on the way to it, or it, is a symbolic link, which a commit can make point anywhere.
    Out,
    /// The worktree has it already: it is never copied over, nor copied into, as a folder could hold such a link.
    There,
    /// The copy makes it, in real folders of the worktree.
    New,
}

fn place_of(worktree: &Path, path: &str) -> Place {
    let Ok(mut at) = real_path(worktree) else {
        return Place::Out;
    };
    for part in Path::new(path).components() {
        match part {
            Component::Normal(name) => at.push(name),
            Component::CurDir => continue,
            _ => return Place::Out,
        }
        match std::fs::symlink_metadata(&at) {
            Err(_) => return Place::New,
            Ok(found) if found.is_symlink() => return Place::Out,
            Ok(_) => {}
        }
    }
    Place::There
}

/// What a setup copied from the checkout: what it says of each, what it cloned, what it copied byte by byte, and what it
/// couldn't.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Taken {
    pub said: Vec<String>,
    pub cloned: Vec<String>,
    pub copied: Vec<String>,
    pub missing: Vec<String>,
}

impl Taken {
    fn missed(&mut self, path: &str, why: &str) {
        self.said.push(format!("{why}: {path}"));
        self.missing.push(path.to_owned());
    }
}

/// Copies what a setup names from the person's checkout into a worktree: each that is there and stays inside the checkout,
/// never over or into what the worktree has, nor through a link out of it, as a clone where the disk can make one. Those it
/// couldn't fail the setup (ADR-080).
pub(super) fn copy_into(
    checkout: Option<&Path>,
    worktree: &Path,
    paths: &[String],
    stop: &Stop,
) -> Taken {
    let mut taken = Taken::default();
    let root = checkout.and_then(|checkout| real_path(checkout).ok());
    for path in paths {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let Some(root) = &root else {
            taken.missed(
                path,
                "Not copied, with no checkout of the repository on this computer",
            );
            continue;
        };
        let Ok(from) = real_path(&root.join(path)) else {
            taken.missed(path, "Not in the checkout");
            continue;
        };
        if !from.starts_with(root) {
            taken.missed(path, "Not copied, as it leads outside the checkout");
            continue;
        }
        match place_of(worktree, path) {
            Place::Out => {
                taken.missed(path, "Not copied, as it leads outside the task's folder");
                continue;
            }
            Place::There => {
                taken.said.push(format!("Already there: {path}"));
                continue;
            }
            Place::New => {}
        }
        match clone_or_copy(&from, &worktree.join(path), stop) {
            Some(Made::Cloned) => {
                taken.said.push(format!("Cloned {path}"));
                taken.cloned.push(path.clone());
            }
            Some(Made::Copied) => {
                taken.said.push(format!("Copied {path}"));
                taken.copied.push(path.clone());
            }
            None => {
                taken.said.push(format!("Couldn't copy {path}"));
                taken.missing.push(path.clone());
            }
        }
    }
    taken
}

/// A path from a repository's root, with `/`, that stays inside it as it is written: relative, with no `..` and nothing
/// empty.
fn plain(path: &str) -> bool {
    !Path::new(path).has_root() && path.split('/').all(|part| !["", ".", ".."].contains(&part))
}

/// Where a path inside the real folder `root` really is, only where that is inside it too: none where it isn't there or
/// leads out.
fn real_in(root: &Path, path: &str) -> Option<PathBuf> {
    let real = real_path(&root.join(path)).ok()?;
    real.starts_with(root).then_some(real)
}

/// Clones the packages the person's checkout has installed into a task's folder, before its setup installs: only where the
/// lockfile is the same as the checkout's, byte for byte, and the disk can clone them, so the install finds what it would
/// install there already and only checks it. Each folder of them goes only where the task's folder has none, beside a folder
/// it has, and never through a link out of it; none where the task's folder is the checkout itself, as a Local task's is.
/// What its package.json names is the repository's to say, so each folder is taken only where it stays inside the checkout
/// and the task's folder, written and as their links lead. Never a Python environment, whose scripts name the folder it was
/// made in.
pub(super) fn clone_packages(
    checkout: Option<&Path>,
    worktree: &Path,
    installed: Option<Installed>,
    stop: &Stop,
) -> Taken {
    let mut taken = Taken::default();
    let real = |path: &Path| real_path(path).ok();
    let (Some(root), Some(own)) = (checkout.and_then(real), real(worktree)) else {
        return taken;
    };
    let Some(installed) = installed.filter(|one| root != own && plain(&one.lockfile)) else {
        return taken;
    };
    let locked = |at: &Path| real_in(at, &installed.lockfile);
    let (Some(lockfile), Some(ours)) = (locked(&root), locked(&own)) else {
        return taken;
    };
    match (std::fs::read(&lockfile), std::fs::read(ours)) {
        (Ok(theirs), Ok(ours)) if theirs == ours => {}
        _ => return taken,
    }
    for path in installed.folders.iter().filter(|path| plain(path)) {
        // A real folder in the checkout, not a link, reached through none that leads out of it.
        let found = std::fs::symlink_metadata(root.join(path));
        let from = found.is_ok_and(|found| found.is_dir());
        let Some(from) = from.then(|| real_in(&root, path)).flatten() else {
            continue;
        };
        let beside = path.rsplit_once('/').map(|(beside, _)| beside);
        let room = place_of(&own, path) == Place::New
            && beside.is_none_or(|beside| {
                place_of(&own, beside) == Place::There && real_in(&own, beside).is_some()
            });
        if !room {
            continue;
        }
        // The lockfile is the probe: it is beside them, on the same disk. One the disk can't clone, none of the rest can be.
        if !clone_tree(&from, &own.join(path), &lockfile, stop) {
            break;
        }
        let same = &installed.lockfile;
        taken.said.push(format!(
            "Cloned {path} from the checkout, whose {same} is the same"
        ));
        taken.cloned.push(path.clone());
    }
    taken
}
