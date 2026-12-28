//! Paths as Node's `path` works them out, by their text alone, for the system they are of rather than the one this runs
//! on: where a person's program is looked for, and what an account's home shares, is asked of either in the tests.

use std::path::{Path, PathBuf};

use crate::system::System;

/// A path without the `\\?\` Windows puts before a real one, which no program is started by.
fn plain(path: PathBuf) -> PathBuf {
    if cfg!(windows)
        && let Some(rest) = path.to_str().and_then(|text| text.strip_prefix(r"\\?\"))
        && rest.as_bytes().get(1) == Some(&b':')
    {
        return PathBuf::from(rest);
    }
    path
}

/// `fs.realpathSync(path)`.
pub fn real_or(path: &Path) -> std::io::Result<PathBuf> {
    std::fs::canonicalize(path).map(plain)
}

/// As `real_or`, none where there is none.
pub fn real(path: &Path) -> Option<PathBuf> {
    real_or(path).ok()
}

/// A path's parts, with its `.` and `..` worked out: a `..` past a root goes nowhere, and one a relative path starts
/// with stays.
fn worked_out<'a>(parts: impl Iterator<Item = &'a str>, rooted: bool) -> Vec<&'a str> {
    let mut out: Vec<&str> = Vec::new();
    for part in parts {
        match part {
            "" | "." => {}
            ".." => match out.last() {
                Some(&last) if last != ".." => {
                    out.pop();
                }
                _ if rooted => {}
                _ => out.push(part),
            },
            _ => out.push(part),
        }
    }
    out
}

/// What a Windows path starts with, as written: `C:\`, `C:`, `\\server\share\` or `\`; and how much of the text it is.
fn windows_root(path: &str) -> (String, usize) {
    let bytes = path.as_bytes();
    let slash = |at: usize| matches!(bytes.get(at), Some(b'/' | b'\\'));
    if bytes.first().is_some_and(u8::is_ascii_alphabetic) && bytes.get(1) == Some(&b':') {
        let drive = path.get(..2).unwrap_or_default();
        return if slash(2) {
            (format!("{drive}\\"), 3)
        } else {
            (drive.to_owned(), 2)
        };
    }
    if slash(0) && slash(1) && !slash(2) {
        let mut names = path.get(2..).unwrap_or_default().splitn(3, ['/', '\\']);
        if let (Some(server), Some(share)) = (names.next(), names.next())
            && !server.is_empty()
            && !share.is_empty()
        {
            let length = 2 + server.len() + 1 + share.len();
            return (format!("\\\\{server}\\{share}\\"), length);
        }
    }
    if slash(0) {
        ("\\".to_owned(), 1)
    } else {
        (String::new(), 0)
    }
}

/// `path.normalize(path)`.
pub fn normalize(system: System, path: &str) -> String {
    if system != System::Windows {
        let rooted = path.starts_with('/');
        let parts = worked_out(path.split('/'), rooted);
        let last = if path.ends_with('/') && !parts.is_empty() {
            "/"
        } else {
            ""
        };
        return match (rooted, parts.is_empty()) {
            (true, _) => format!("/{}{last}", parts.join("/")),
            (false, true) => if path.ends_with('/') { "./" } else { "." }.to_owned(),
            (false, false) => format!("{}{last}", parts.join("/")),
        };
    }
    let (root, length) = windows_root(path);
    let rest = path.get(length..).unwrap_or_default();
    let parts = worked_out(rest.split(['/', '\\']), root.ends_with('\\'));
    let last = if rest.ends_with(['/', '\\']) && !parts.is_empty() {
        "\\"
    } else {
        ""
    };
    if root.is_empty() && parts.is_empty() {
        return ".".to_owned();
    }
    format!("{root}{}{last}", parts.join("\\"))
}

/// `path.join(...parts)`.
pub fn join(system: System, parts: &[&str]) -> String {
    let there: Vec<&str> = parts
        .iter()
        .copied()
        .filter(|part| !part.is_empty())
        .collect();
    let between = if system == System::Windows { "\\" } else { "/" };
    normalize(system, &there.join(between))
}

/// `path.dirname(path)`.
pub fn dirname(system: System, path: &str) -> String {
    let slashes: &[char] = if system == System::Windows {
        &['/', '\\']
    } else {
        &['/']
    };
    let (root, length) = if system == System::Windows {
        let (_, length) = windows_root(path);
        (path.get(..length).unwrap_or_default(), length)
    } else if path.starts_with('/') {
        ("/", 1)
    } else {
        ("", 0)
    };
    let rest = path
        .get(length..)
        .unwrap_or_default()
        .trim_end_matches(slashes);
    match rest.rfind(slashes) {
        Some(at) => {
            let kept = rest.get(..at).unwrap_or_default().trim_end_matches(slashes);
            format!("{root}{kept}")
        }
        None if root.is_empty() => ".".to_owned(),
        None => root.to_owned(),
    }
}

/// `path.basename(path)`.
pub fn basename(system: System, path: &str) -> &str {
    let slashes: &[char] = if system == System::Windows {
        &['/', '\\']
    } else {
        &['/']
    };
    let trimmed = path.trim_end_matches(slashes);
    trimmed.rsplit(slashes).next().unwrap_or(trimmed)
}

/// `path.isAbsolute(path)`.
pub fn is_absolute(system: System, path: &str) -> bool {
    match system {
        System::Windows => windows_root(path).0.ends_with('\\'),
        _ => path.starts_with('/'),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn works_a_path_out_as_node_does() {
        for (parts, is) in [
            (vec!["/home/ada", ".claude"], "/home/ada/.claude"),
            (vec!["/x/", "skills"], "/x/skills"),
            (vec!["", "accounts"], "accounts"),
            (vec!["/a", "../../b", "c/"], "/b/c/"),
            (vec!["..", "a", "..", "b"], "../b"),
            (vec!["a", ".."], "."),
            (vec![], "."),
        ] {
            assert_eq!(join(System::Linux, &parts), is, "{parts:?}");
        }
        for (parts, is) in [
            (vec!["C:\\Users\\ada", ".claude"], "C:\\Users\\ada\\.claude"),
            (vec!["C:/Users/ada/", "../x", "y"], "C:\\Users\\x\\y"),
            (vec!["C:\\", "..", "a"], "C:\\a"),
            (vec!["\\\\host\\share\\a", "..\\b"], "\\\\host\\share\\b"),
            (vec!["a", "b\\"], "a\\b\\"),
        ] {
            assert_eq!(join(System::Windows, &parts), is, "{parts:?}");
        }
    }

    #[test]
    fn takes_a_path_apart_as_node_does() {
        for (path, folder, name) in [
            ("/a/b/c", "/a/b", "c"),
            ("/a/b/", "/a", "b"),
            ("/a", "/", "a"),
            ("a", ".", "a"),
            ("/", "/", ""),
        ] {
            assert_eq!(dirname(System::MacOs, path), folder, "{path}");
            assert_eq!(basename(System::MacOs, path), name, "{path}");
        }
        for (path, folder, name) in [
            ("C:\\a\\b.exe", "C:\\a", "b.exe"),
            ("C:\\a", "C:\\", "a"),
            ("a/b\\c", "a/b", "c"),
        ] {
            assert_eq!(dirname(System::Windows, path), folder, "{path}");
            assert_eq!(basename(System::Windows, path), name, "{path}");
        }
        assert!(is_absolute(System::Windows, "C:\\a") && is_absolute(System::Windows, "\\a"));
        assert!(!is_absolute(System::Windows, "C:a") && !is_absolute(System::Linux, "a"));
    }
}
