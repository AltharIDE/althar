//! What names a set of revisions in a repository stand on, as a stamp (packages/runtime/src/kit/git/refStamps.ts): the
//! files git reads them from, each by which file it is, its size and time, and what HEAD and any symbolic ref says. Git
//! writes a ref, HEAD and packed-refs by renaming a new file over the old, so any change gives a new stamp, and an answer
//! kept under a stamp holds until it changes (`Git::commits_of`, which the board, the home and a task's view ask for each
//! of their worktrees on every read). A commit named by its id stands on the objects it could be among. Where Althar can't
//! tell what a name stands on, as for an expression (`HEAD~1`), a reftable, or objects borrowed from another repository,
//! there is no stamp, and git is asked each time.
//!
//! All of it reads the disk, off the thread that asks.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::files::{stamp, stamp_of, text_of};
use crate::js;
use crate::paths;

/// How many steps a symbolic ref is followed.
const STEPS: usize = 5;

/// Whether this is a plain ref's name as git reads it from a file: no expression, no `..`, nothing outside the ref
/// folders.
fn is_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('/')
        && !name.contains("..")
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'/' | b'-'))
}

/// Whether this is a commit's full id, which the objects alone answer for: `^[0-9a-f]{40}(?:[0-9a-f]{24})?$`.
pub(crate) fn is_id(text: &str) -> bool {
    matches!(text.len(), 40 | 64)
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// Where git keeps a repository's own files and those its worktrees share: the same folder for the main worktree.
struct Dirs {
    git: PathBuf,
    common: PathBuf,
}

/// The git directory a `.git` file names, trimmed: `^gitdir: (.+)$`, line by line.
fn pointed_to(text: &str) -> Option<&str> {
    js::lines(text)
        .filter_map(|line| line.strip_prefix("gitdir: "))
        .map(js::line)
        .find(|named| !named.is_empty())
        .map(js::trim)
}

/// The folders git reads a worktree's refs from, from its `.git`; none where it isn't a repository Althar can read so.
fn dirs_of(cwd: &Path) -> Option<Dirs> {
    let dot_git = paths::join(cwd, ".git");
    let git = match text_of(&dot_git) {
        Some(pointer) => paths::resolve(cwd, pointed_to(&pointer)?),
        None => {
            stamp(&dot_git.join("HEAD"))?;
            dot_git
        }
    };
    let common = match text_of(&git.join("commondir")) {
        Some(named) => paths::resolve(&git, js::trim(&named)),
        None => git.clone(),
    };
    Some(Dirs { git, common })
}

/// Whether `cwd`'s repository has all of its history: not shallow, so what git says of two commits it has (which is under
/// which, what one has that the other doesn't) never changes. A shallow one's answers change as a fetch deepens it; no
/// repository Althar can read so, no.
pub fn history_whole(cwd: &Path) -> bool {
    dirs_of(cwd).is_some_and(|dirs| stamp(&dirs.common.join("shallow")).is_none())
}

/// Every file a ref's name could be read from, as git looks for it, in the worktree's folder and the shared one.
fn candidates(dirs: &Dirs, name: &str) -> Vec<PathBuf> {
    let forms = [
        name.to_owned(),
        format!("refs/{name}"),
        format!("refs/tags/{name}"),
        format!("refs/heads/{name}"),
        format!("refs/remotes/{name}"),
        format!("refs/remotes/{name}/HEAD"),
    ];
    let shared = (dirs.common != dirs.git).then_some(&dirs.common);
    std::iter::once(&dirs.git)
        .chain(shared)
        .flat_map(|dir| forms.iter().map(|form| paths::join(dir, form)))
        .collect()
}

/// The stamp the revisions stand on in `cwd`, or none where Althar can't tell: the same stamp later means git would answer
/// the same.
pub fn ref_stamp<S: AsRef<str>>(cwd: &Path, revisions: &[S]) -> Option<String> {
    let dirs = dirs_of(cwd)?;
    // Refs kept in a reftable, or objects borrowed from elsewhere, aren't read from files Althar can stamp.
    let elsewhere = ["reftable", "objects/info/alternates"];
    if elsewhere
        .iter()
        .any(|kept| stamp(&dirs.common.join(kept)).is_some())
    {
        return None;
    }
    let mut parts = vec![
        format!("git {} {}", dirs.git.display(), dirs.common.display()),
        format!("packed {}", stamp_of(&dirs.common.join("packed-refs"))),
    ];
    let mut named: Vec<String> = Vec::new();
    let mut ids: Vec<&str> = Vec::new();
    for revision in revisions.iter().map(AsRef::as_ref) {
        if is_id(revision) {
            ids.push(revision);
        } else if is_name(revision) {
            named.push(revision.to_owned());
        } else if !revision.is_empty() {
            return None;
        }
    }
    // A commit by its id is there or not by the objects: a fetch brings a pack or loose objects, and changes these.
    if !ids.is_empty() {
        let objects = dirs.common.join("objects");
        let pack = stamp_of(&objects.join("pack"));
        for id in ids {
            let loose = stamp_of(&objects.join(id.get(..2).unwrap_or(id)));
            parts.push(format!("id {id} {pack} {loose}"));
        }
    }
    // Each name's files, and where a symbolic ref among them points, followed a few steps.
    let mut seen = HashSet::new();
    for _ in 0..STEPS {
        for name in std::mem::take(&mut named) {
            if !seen.insert(name.clone()) {
                continue;
            }
            for path in candidates(&dirs, &name) {
                let found = stamp(&path);
                let text = found.as_ref().and_then(|_| text_of(&path));
                let found = found.unwrap_or_else(|| "-".to_owned());
                parts.push(format!("{} {found}", path.display()));
                let Some(text) = text else { continue };
                let said = js::trim(&text);
                parts.push(format!("= {said}"));
                let target = said.strip_prefix("ref: ").filter(|target| is_name(target));
                named.extend(target.map(str::to_owned));
            }
        }
    }
    named.is_empty().then(|| parts.join("\n"))
}

/// A worktree's index file's stamp; empty where it can't be read. A linked worktree's `.git` is a file that names its
/// folder in the repository's, where its index is.
pub(crate) fn index_stamp_of(worktree: &Path) -> String {
    let dot_git = paths::join(worktree, ".git");
    let linked = dot_git
        .is_file()
        .then(|| text_of(&dot_git))
        .flatten()
        .and_then(|text| pointed_to(&text).map(|named| paths::resolve(worktree, named)));
    stamp(&linked.unwrap_or(dot_git).join("index")).unwrap_or_default()
}
