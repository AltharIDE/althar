//! Where a trusted reader's own tools, which no sandbox holds, may read and search.

use super::{ReaderOptions, Reads};
use crate::js::{self, pattern::patterns};
use crate::places::{HOME_WORD, env_file};
use crate::request::{PermissionRequest, ToolKind};
use crate::system::{Asked, System};

patterns! {
    /// A pattern that starts at a root: `/`, or on Windows a drive's (`C:\`, `C:/`). Not a bare backslash, which starts
    /// many a regex Grep is given (`\bretry`).
    ROOTED = new(r"^(\/|[A-Za-z]:[/\\])");
    GOES_UP = new(r"(^|[/\\])\.\.($|[/\\])");
}

/// Why a trusted reader may not read a place outside what it is given.
const HELD_REFUSED: &str = "That is outside what this role reads: the person's home folder, their checkouts and the task folders, but for your working folder and its copies.";

/// Why a trusted reader may not search from a place that is, or holds, one outside what it is given.
const SEARCH_REFUSED: &str = "That is outside what this role reads: the person's home folder, their checkouts and the task folders, but for your working folder and its copies. A search from a folder above one of those goes into it: search from your working folder or a copy in it.";

/// Why a trusted reader may not read a `.env` file outside its folder.
pub(super) const ENV_REFUSED: &str = "A .env file outside your working folder holds the person's secrets, such as their checkout's; this role reads only its own copies'.";

/// A path as the filesystem has it, links followed, as far as it is there.
fn real_of(path: &str, system: &System, asked: &Asked<'_>) -> String {
    let paths = &system.paths;
    let mut missing = Vec::new();
    let mut at = path;
    let mut real = loop {
        if let Some(real) = asked.disk(at).and_then(|disk| disk.real_path(at)) {
            break real;
        }
        let parent = paths.dirname(at);
        if parent == at {
            break at.to_owned();
        }
        missing.push(paths.basename(at));
        at = parent;
    };
    for name in missing.into_iter().rev() {
        real = paths.join(&[&real, name]);
    }
    real
}

/// Whether a trusted reader's tool reading `path` reaches into a place it is held from, and not one given back. A search
/// goes down from where it starts, so one that starts above a place held from it reaches into it too.
fn held_from(
    path: &str,
    cwd: &str,
    reads: &Reads,
    searches: bool,
    system: &System,
    asked: &Asked<'_>,
) -> bool {
    let paths = &system.paths;
    let fold = |value: &str| {
        if system.caseless {
            value.to_lowercase()
        } else {
            value.to_owned()
        }
    };
    let named = paths.resolve(&[cwd, &HOME_WORD.replaced(path, &system.home)]);
    let target = fold(&real_of(&named, system, asked));
    let inside = |outer: &str, inner: &str| {
        let between = paths.relative(outer, inner);
        !between.starts_with("..") && !paths.is_absolute(&between)
    };
    let within = |place: &String| inside(&fold(place), &target);
    if reads.denied.iter().any(within) && !reads.allowed.iter().any(within) {
        return true;
    }
    searches
        && reads
            .denied
            .iter()
            .any(|place| inside(&target, &fold(place)))
}

/// Where a search starts: the folder it names, or the working folder, and the folder a pattern of paths names before its
/// first glob character where it leaves that folder (absolute, from home, or up with `..`), as Glob's `pattern` or Grep's
/// `glob` may.
fn search_roots(request: &PermissionRequest, cwd: &str) -> Vec<String> {
    let mut roots = request.every_path();
    if roots.is_empty() {
        roots.push(cwd.to_owned());
    }
    let from = roots.first().cloned().unwrap_or_default();
    for key in ["pattern", "glob"] {
        let Some(value) = request.field(key).and_then(|value| value.text()) else {
            continue;
        };
        if !(ROOTED.test(value) || HOME_WORD.starts(value) || GOES_UP.test(value)) {
            continue;
        }
        // A pattern's folder is what comes before the first of a glob's characters.
        let fixed = js::slice(
            value,
            0,
            value.find(['*', '?', '[', '{']).unwrap_or(value.len()),
        );
        let folder = fixed
            .rfind(['/', '\\'])
            .map_or(fixed, |last| js::slice(fixed, 0, last + 1));
        roots.push(if ROOTED.test(folder) || HOME_WORD.starts(folder) {
            folder.to_owned()
        } else {
            format!("{from}/{folder}")
        });
    }
    roots
}

/// A `.env` file outside a trusted reader's folder, as the person's checkout's is: from `~`, or from the folder.
pub(super) fn env_outside(path: &str, cwd: &str, system: &System) -> bool {
    let paths = &system.paths;
    let target = paths.resolve(&[cwd, &HOME_WORD.replaced(path, &system.home)]);
    let inside = paths.relative(cwd, &target);
    env_file(&target) && (inside.starts_with("..") || paths.is_absolute(&inside))
}

/// Why a trusted reader may not read or search where its tool asks to, or nothing.
pub(super) fn read_reason(
    request: &PermissionRequest,
    options: &ReaderOptions,
    system: &System,
    asked: &Asked<'_>,
) -> Option<&'static str> {
    let cwd = options.cwd.as_deref().filter(|_| options.trusted)?;
    let read = request.every_path();
    if read.iter().any(|path| env_outside(path, cwd, system)) {
        return Some(ENV_REFUSED);
    }
    let reads = options.reads.as_ref()?;
    if request.kind == ToolKind::Search {
        return search_roots(request, cwd)
            .iter()
            .any(|path| held_from(path, cwd, reads, true, system, asked))
            .then_some(SEARCH_REFUSED);
    }
    read.iter()
        .any(|path| held_from(path, cwd, reads, false, system, asked))
        .then_some(HELD_REFUSED)
}
