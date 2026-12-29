//! The folders accounts are kept in, as the disk has them: what a home Althar makes has linked in of the agent's usual
//! folder, which of a switcher's folders are an account's, and the line that runs an agent's own tool in one.

use std::fs;
use std::path::Path;

use althar_agents::paths::{basename, dirname, join, normalize};
use althar_agents::registry::{Agent, Switcher};
use althar_agents::system::System;

/// An entry of a folder's.
pub(super) struct Listed {
    pub name: String,
    /// It is a folder, or a link, which may be to one.
    pub folder_or_link: bool,
}

/// A folder's entries, by name; none where it can't be read. One whose name isn't text is no account's and no setting's.
pub(super) fn listing(path: &str) -> Vec<Listed> {
    let mut all: Vec<Listed> = fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let kind = entry.file_type().ok()?;
            Some(Listed {
                name: entry.file_name().into_string().ok()?,
                folder_or_link: kind.is_dir() || kind.is_symlink(),
            })
        })
        .collect();
    // As Node reads one: in the order of its names' bytes.
    all.sort_by(|a, b| a.name.cmp(&b.name));
    all
}

/// Whether it is a folder, or a link to one.
pub(super) fn is_folder(path: &str) -> bool {
    Path::new(path).is_dir()
}

/// Where a path really is, its links followed; as it was given where it isn't there.
pub(super) fn real(path: &str) -> String {
    fs::canonicalize(path).map_or_else(
        |_| path.to_owned(),
        |real| real.to_string_lossy().into_owned(),
    )
}

/// Makes a folder only the person can open, with those it is in.
pub(super) fn make(path: &str) -> std::io::Result<()> {
    let mut making = fs::DirBuilder::new();
    making.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut making, 0o700);
    making.create(path)
}

#[cfg(unix)]
fn link_to(target: &str, link: &str) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(windows)]
fn link_to(target: &str, link: &str) -> std::io::Result<()> {
    if is_folder(target) {
        std::os::windows::fs::symlink_dir(target, link)
    } else {
        std::os::windows::fs::symlink_file(target, link)
    }
}

/// Links into a home Althar made what of the agent's usual folder isn't the account's own (the registry's `shared`), where
/// the home hasn't it yet: the person's settings, or other tools' data. Never a sign-in.
pub(super) fn link(agent: &Agent, usual: &str, home: &str) {
    if agent.native.is_some() {
        return;
    }
    let system = agent.computer().system;
    let kept = listing(usual);
    let names: Vec<&str> = kept.iter().map(|entry| entry.name.as_str()).collect();
    for name in agent.home.shared(&names) {
        let (from, to) = (join(system, &[usual, name]), join(system, &[home, name]));
        if link_to(&from, &to).is_ok() {
            continue;
        }
        // There already, as the home's own or linked before. A `skills` folder of the home's own, as Claude Code makes for
        // what it syncs, would keep the person's out: they go in it, one by one. An agent whose shared folders are other
        // programs' data (OpenCode's) has none of its own there.
        let own = || fs::symlink_metadata(&to).is_ok_and(|there| there.is_dir());
        if name == "skills" && !agent.strategy.shares_others() && own() {
            for skill in listing(&from) {
                let one = |folder: &str| join(system, &[folder, &skill.name]);
                // One that can't be is there already.
                let _ = link_to(&one(&from), &one(&to));
            }
        }
    }
}

/// Whether `home` is one folder right under `root`: never the root itself, nor anything above it or deeper.
pub(super) fn right_under(system: System, root: &str, home: &str) -> bool {
    // Windows' disks take a name however it is written.
    let read = |path: &str| match system {
        System::Windows => normalize(system, path).to_lowercase(),
        System::MacOs | System::Linux => normalize(system, path),
    };
    let without_end = |path: String| path.trim_end_matches(['/', '\\']).to_owned();
    let (root, home) = (without_end(read(root)), without_end(read(home)));
    let name = basename(system, &home);
    !name.is_empty() && !name.starts_with("..") && without_end(dirname(system, &home)) == root
}

/// A folder a switcher keeps an account in.
pub(super) struct Kept {
    pub path: String,
    pub name: String,
    pub tool: String,
}

/// The folders a switcher's place has that are an account's, by name only.
pub(super) fn kept_in(system: System, place: &Switcher) -> Vec<Kept> {
    let entries = listing(&place.within);
    let kept = entries.iter().filter(|entry| entry.folder_or_link);
    kept.filter_map(|entry| {
        let name = match &place.prefix {
            None => &entry.name,
            Some(prefix) => {
                let not = place.not.as_deref().unwrap_or_default();
                let name = entry.name.strip_prefix(prefix.as_str())?;
                (!not.contains(&entry.name)).then_some(name)?
            }
        };
        let path = join(system, &[&place.within, &entry.name]);
        is_folder(&path).then(|| Kept {
            path,
            name: name.to_owned(),
            tool: place.tool.clone(),
        })
    })
    .collect()
}

/// A word quoted for the shell a person has: PowerShell on Windows, else a POSIX one.
pub(super) fn quoted(word: &str, system: System) -> String {
    let quote = match system {
        System::Windows => "''",
        System::MacOs | System::Linux => r"'\''",
    };
    format!("'{}'", word.replace('\'', quote))
}

/// `line` with `variable` set to `folder` for it, as the shell a person has takes it: PowerShell on Windows.
pub fn line_with(variable: &str, folder: &str, line: &str, system: System) -> String {
    let folder = quoted(folder, system);
    match system {
        System::Windows => format!("$env:{variable}={folder}; {line}"),
        System::MacOs | System::Linux => format!("{variable}={folder} {line}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_quoted_for_the_persons_shell() {
        let line = |system| line_with("CODEX_HOME", "/a b/it's", "codex login", system);
        assert_eq!(
            line(System::Linux),
            r"CODEX_HOME='/a b/it'\''s' codex login"
        );
        assert_eq!(
            line(System::Windows),
            "$env:CODEX_HOME='/a b/it''s'; codex login"
        );
    }

    #[test]
    fn only_a_folder_right_under_the_root_is_one_althar_made() {
        let under = |home| right_under(System::Linux, "/p/accounts", home);
        assert!(under("/p/accounts/acc_1") && under("/p/accounts/acc_1/"));
        for not in [
            "/p/accounts",
            "/p/accounts/",
            "/p",
            "/",
            "/p/accounts/acc_1/deeper",
            "/p/accounts/../other",
            "/p/accounts/..",
            "/elsewhere/acc_1",
        ] {
            assert!(!under(not), "{not}");
        }
        assert!(right_under(
            System::Windows,
            r"C:\P\accounts",
            r"c:\p\Accounts\acc_1"
        ));
    }
}
