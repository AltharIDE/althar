//! The files of the person's setup, as a check reads them: each only as far as it needs, and why where one can't be.

use std::io::{ErrorKind, Read as _};
use std::path::{Path, PathBuf};

use althar_agents::paths::real;
use althar_agents::system::Computer;
use althar_kit::js;

/// The most files read in one folder.
const FILES_AT_MOST: usize = 500;

/// The head of an agent, a command, an output style or a skill, where its frontmatter is.
pub(super) const HEAD: usize = 64 * 1024;

/// The whole of a settings file, a plugin.json or a config.toml. A file longer than that is read only as far, and what
/// can't be told from that much isn't judged.
pub(super) const WHOLE: usize = 512 * 1024;

/// A file as read.
pub(super) enum Read {
    /// Its text, and whether it goes on past it.
    Text { text: String, cut: bool },
    /// Nothing there to load.
    Missing,
    /// Not opened, with why.
    Failed(String),
}

/// A file's first `most` bytes.
pub(super) fn read(path: &Path, most: usize) -> Read {
    let read = || {
        let at = std::fs::metadata(path)?;
        if at.is_dir() {
            return Err(ErrorKind::IsADirectory.into());
        }
        if !at.is_file() {
            // A pipe or a device would hold the check up.
            return Err(ErrorKind::Other.into());
        }
        let mut bytes = Vec::new();
        let from = std::fs::File::open(path)?;
        from.take(most as u64 + 1).read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    let error: std::io::Error = match read() {
        Ok(mut bytes) => {
            let cut = bytes.len() > most;
            bytes.truncate(most);
            let text = String::from_utf8_lossy(&bytes).into_owned();
            return Read::Text { text, cut };
        }
        Err(error) => error,
    };
    Read::Failed(match error.kind() {
        ErrorKind::NotFound | ErrorKind::NotADirectory => return Read::Missing,
        ErrorKind::PermissionDenied => "permission denied".to_owned(),
        ErrorKind::IsADirectory => "it is a folder".to_owned(),
        _ => "it can’t be read".to_owned(),
    })
}

/// Why a file that is there can't be read, as a part says it.
pub(super) fn unopened(why: &str, agent: &str) -> String {
    format!("It can’t be opened ({why}), so {agent} can’t read it.")
}

/// The same file whichever way it is named: through a link, or not.
pub(super) fn real_of(path: &Path) -> PathBuf {
    real(path).unwrap_or_else(|| path.to_owned())
}

/// A path as the person is shown it: under their home as `~`, with forward slashes.
pub(super) fn named(theirs: &Computer, path: &str) -> String {
    let named = match path.strip_prefix(&*theirs.home) {
        Some(rest) => format!("~{rest}"),
        None => path.to_owned(),
    };
    named.replace('\\', "/")
}

/// Whether what an agent said at `at` still stands for this file: it hasn't changed since.
pub(super) fn unchanged_since(path: &Path, at: &str) -> bool {
    let changed = std::fs::metadata(path).and_then(|there| there.modified());
    let (Ok(changed), Some(at)) = (changed, js::date_parse(at)) else {
        return false;
    };
    // One from before 1970 is long since said of.
    let changed = changed.duration_since(std::time::UNIX_EPOCH);
    changed.is_ok_and(|changed| changed.as_secs_f64() * 1000.0 <= at as f64)
}

/// The `.md` files in a folder, and in its folders where `deep`.
pub(super) fn markdown_in(folder: &Path, deep: bool) -> Vec<PathBuf> {
    let mut found = Vec::new();
    walk(folder, if deep { 4 } else { 0 }, &mut found);
    found
}

fn walk(folder: &Path, deeper: usize, found: &mut Vec<PathBuf>) {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut names: Vec<String> = entries
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| !name.starts_with('.'))
        .collect();
    names.sort_by(|one, other| js::by_language(one, other));
    for name in names {
        if found.len() >= FILES_AT_MOST {
            return;
        }
        let path = folder.join(&name);
        // What a link leads to.
        let Ok(there) = std::fs::metadata(&path) else {
            continue;
        };
        if there.is_file() && name.ends_with(".md") {
            found.push(path);
        } else if there.is_dir() && deeper > 0 {
            walk(&path, deeper - 1, found);
        }
    }
}

/// The skill folders in a folder: each with a `SKILL.md`, by its folder's name.
pub(super) fn skills_in(folder: &Path) -> Vec<(String, PathBuf)> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut names: Vec<String> = entries
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| !name.starts_with('.'))
        .collect();
    names.sort_by(|one, other| js::by_units(one, other));
    names.truncate(FILES_AT_MOST);
    let found = names.into_iter().filter_map(|name| {
        let file = folder.join(&name).join("SKILL.md");
        let there = match std::fs::metadata(&file) {
            Ok(_) => true,
            // A SKILL.md that is there but can't be looked at is still one of theirs.
            Err(error) => error.kind() == ErrorKind::PermissionDenied,
        };
        there.then_some((name, file))
    });
    found.collect()
}
