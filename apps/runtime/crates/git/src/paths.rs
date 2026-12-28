//! Paths as Node's `path` works them out: by their text alone, `..` and all, never through a link. Git's files name
//! places relative to one another, and what the TypeScript made of them has to come of them here.

use std::path::{Component, Path, PathBuf};

/// A path with its `.`, `..`, doubled and last separators worked out, as `path.normalize` does; a `..` past the root
/// goes nowhere, and one a relative path starts with stays.
pub(crate) fn normalized(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => match out.components().next_back() {
                Some(Component::Normal(_)) => {
                    out.pop();
                }
                Some(Component::RootDir | Component::Prefix(_)) => {}
                _ => out.push(part),
            },
            _ => out.push(part),
        }
    }
    out
}

/// `path.join(folder, name)`.
pub(crate) fn join(folder: &Path, name: impl AsRef<Path>) -> PathBuf {
    normalized(&folder.join(name))
}

/// `path.resolve(folder, path)`: the path from the folder, and the folder from where this process runs.
pub(crate) fn resolve(folder: &Path, path: impl AsRef<Path>) -> PathBuf {
    let named = folder.join(path);
    if named.is_absolute() {
        return normalized(&named);
    }
    normalized(&std::env::current_dir().unwrap_or_default().join(named))
}

/// How many folders `path` is under `top`, none where it isn't in it, both resolved: by their folders, whose names'
/// case says nothing on Windows, as `path.relative` has it.
pub(crate) fn under(path: &Path, top: &Path) -> Option<usize> {
    let same = |one: Component<'_>, other: Component<'_>| {
        let (one, other) = (one.as_os_str(), other.as_os_str());
        one == other
            || (cfg!(windows)
                && one.to_string_lossy().to_lowercase() == other.to_string_lossy().to_lowercase())
    };
    let mut parts = path.components();
    top.components()
        .all(|part| parts.next().is_some_and(|its| same(its, part)))
        .then(|| parts.count())
}

/// `path.posix.join(folder, name)`, for a path inside the document portal, which is Linux's alone.
pub(crate) fn posix_join(folder: &str, name: &str) -> String {
    let joined = format!("{folder}/{name}");
    let mut parts: Vec<&str> = Vec::new();
    for part in joined.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    format!("/{}", parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(unix)]
    fn works_a_path_out_by_its_text() {
        let from = Path::new("/a/b");
        for (path, is) in [
            ("c", "/a/b/c"),
            ("../c/./d//e/", "/a/c/d/e"),
            ("../../../..", "/"),
            ("/x/../y/", "/y"),
            ("", "/a/b"),
        ] {
            assert_eq!(resolve(from, path), Path::new(is), "{path}");
        }
        assert_eq!(normalized(Path::new("../a/../../b")), Path::new("../../b"));
        assert_eq!(join(from, ".git"), Path::new("/a/b/.git"));
    }

    #[test]
    fn a_path_is_under_a_folder_by_its_folders() {
        for (path, top, is) in [
            ("/a/b", "/a/b", Some(0)),
            ("/a/b/c/d", "/a/b", Some(2)),
            ("/a/b", "/", Some(2)),
            ("/a/bc", "/a/b", None),
            ("/a", "/a/b", None),
            ("/A/b", "/a", cfg!(windows).then_some(1)),
        ] {
            assert_eq!(under(Path::new(path), Path::new(top)), is, "{path}");
        }
    }

    #[test]
    #[cfg(windows)]
    fn works_a_path_out_by_its_text() {
        let from = Path::new("C:\\a\\b");
        for (path, is) in [
            ("c", "C:\\a\\b\\c"),
            ("../c/./d", "C:\\a\\c\\d"),
            ("..\\..\\..", "C:\\"),
            ("D:/x/../y", "D:\\y"),
        ] {
            assert_eq!(resolve(from, path), Path::new(is), "{path}");
        }
    }
}
