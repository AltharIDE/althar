//! This computer's editors, opening a workspace's files, as Electron's `apps/desktop/src/main/workspaces/editors.ts` has
//! it: a window on another computer's workspace opens a task's folder, and a file in it at its line, in an editor here
//! that works on a folder over SSH (VS Code, Cursor and Windsurf through Remote - SSH, Zed through its remote projects), or,
//! for a workspace in a WSL distro on this PC, in VS Code's family through its WSL extension. Its folder opens first, then
//! the file, by the editor's own links.
//!
//! Which of them are here is looked for on this computer itself ([`editors_here`], `editorsHere` in
//! `apps/desktop/src/runtime/editors.ts`), with no runtime to ask: only those that open a folder over SSH, as no other is
//! ever offered for a workspace elsewhere.

use std::path::{Path, PathBuf};

use althar_contract::transport::ssh::SshTarget;
use althar_contract::transport::wsl::WslTarget;

/// An editor found here: its id and the name it is offered by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Editor {
    pub id: String,
    pub name: String,
}

/// An editor that opens a folder over SSH, as it is found: its bundle on a Mac, its command elsewhere.
struct Known {
    id: &'static str,
    name: &'static str,
    app: &'static str,
    command: &'static str,
}

const KNOWN: [Known; 4] = [
    Known {
        id: "cursor",
        name: "Cursor",
        app: "Cursor.app",
        command: "cursor",
    },
    Known {
        id: "vscode",
        name: "VS Code",
        app: "Visual Studio Code.app",
        command: "code",
    },
    Known {
        id: "windsurf",
        name: "Windsurf",
        app: "Windsurf.app",
        command: "windsurf",
    },
    Known {
        id: "zed",
        name: "Zed",
        app: "Zed.app",
        command: "zed",
    },
];

/// The editors on this computer that open a folder over SSH, in the order they are offered. Blocking: it looks on the disk.
pub fn editors_here(home: &Path) -> Vec<Editor> {
    let env = |name: &str| std::env::var(name).ok();
    found_on(std::env::consts::OS, home, &env, &runs)
}

fn found_on(
    system: &str,
    home: &Path,
    env: &dyn Fn(&str) -> Option<String>,
    there: &dyn Fn(&Path) -> bool,
) -> Vec<Editor> {
    let folders = if system == "macos" {
        vec!["/Applications".into(), home.join("Applications")]
    } else {
        let path = env("PATH").unwrap_or_default();
        // From a root, as Node takes an absolute path: on Windows one with no drive too.
        let path = std::env::split_paths(&path).filter(|folder| folder.has_root());
        path.chain(usual_folders(system, home, env)).collect()
    };
    let is_here = |known: &&Known| {
        let names = names_of(system, known, env);
        (folders.iter()).any(|folder| names.iter().any(|name| there(&folder.join(name))))
    };
    (KNOWN.iter().filter(is_here))
        .map(|known| Editor {
            id: known.id.to_owned(),
            name: known.name.to_owned(),
        })
        .collect()
}

/// What an editor goes by where it is looked for: on Windows its command with each ending a program or a script has.
fn names_of(system: &str, known: &Known, env: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
    match system {
        "macos" => vec![known.app.to_owned()],
        "windows" => (env("PATHEXT").as_deref().unwrap_or(".COM;.EXE;.BAT;.CMD"))
            .split(';')
            .filter(|ending| !ending.is_empty())
            .map(|ending| format!("{}{}", known.command, ending.to_ascii_lowercase()))
            .collect(),
        _ => vec![known.command.to_owned()],
    }
}

/// Where installers put a command that isn't on the PATH an app opened from a desktop has (installs.ts, `usualDirs`).
fn usual_folders(system: &str, home: &Path, env: &dyn Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    let own = |folders: &[&str]| -> Vec<PathBuf> {
        (folders.iter()).map(|folder| home.join(folder)).collect()
    };
    if system == "windows" {
        let mut folders = own(&[".local/bin", ".bun/bin", "scoop/shims"]);
        folders.extend(env("APPDATA").map(|data| Path::new(&data).join("npm")));
        return folders;
    }
    let mut folders: Vec<PathBuf> = ["/home/linuxbrew/.linuxbrew/bin", "/usr/local/bin"]
        .map(Into::into)
        .into();
    folders.extend(own(&[".local/bin", ".bun/bin"]));
    folders
}

/// Whether an app's bundle, or a command that can be run, is there.
fn runs(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        (path.metadata()).is_ok_and(|about| about.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    path.is_file()
}

/// How an editor opens a folder over SSH: its link scheme, and whether it is Zed, which has links of its own.
struct Way {
    id: &'static str,
    scheme: &'static str,
    zed: bool,
}

const OVER_SSH: [Way; 4] = [
    Way {
        id: "vscode",
        scheme: "vscode",
        zed: false,
    },
    Way {
        id: "cursor",
        scheme: "cursor",
        zed: false,
    },
    Way {
        id: "windsurf",
        scheme: "windsurf",
        zed: false,
    },
    Way {
        id: "zed",
        scheme: "zed",
        zed: true,
    },
];

fn way_of(editor: &str) -> Option<&'static Way> {
    OVER_SSH.iter().find(|way| way.id == editor)
}

/// The editors here that open a folder over SSH, in the order this computer's own are offered.
pub fn editors_over_ssh(here: &[Editor]) -> Vec<Editor> {
    here.iter()
        .filter(|one| way_of(&one.id).is_some())
        .cloned()
        .collect()
}

/// A host as written: a name, its user before it where there is one.
fn is_plain(target: &str) -> bool {
    let name = |text: &str| {
        !text.is_empty()
            && text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    };
    match target.split_once('@') {
        Some((user, host)) => name(user) && name(host),
        None => name(target),
    }
}

/// JavaScript's `encodeURIComponent`: everything but letters, digits and `-_.!~*'()` as UTF-8 percent escapes.
fn encode_component(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// A path on the workspace, each of its parts encoded, so a `#` or `?` in a name stays part of it.
fn encoded(path: &str) -> String {
    path.split('/')
        .map(encode_component)
        .collect::<Vec<_>>()
        .join("/")
}

/// A JSON string as `JSON.stringify` writes it: quotes, backslashes and control characters escaped.
fn json_string(text: &str) -> String {
    serde_json::Value::String(text.to_owned()).to_string()
}

/// The workspace's SSH host as Remote - SSH names it: as the person wrote it, which their SSH config resolves; or, with a
/// port or anything else a link can't carry, its parts, which Remote - SSH reads from hex.
pub fn remote_ssh_authority(ssh: &SshTarget) -> String {
    if ssh.port.is_none() && is_plain(&ssh.target) {
        return format!("ssh-remote+{}", ssh.target);
    }
    let at = ssh.target.rfind('@');
    let host = at.map_or(ssh.target.as_str(), |at| &ssh.target[at + 1..]);
    let mut parts = format!("{{\"hostName\":{}", json_string(host));
    if let Some(at) = at {
        parts.push_str(&format!(",\"user\":{}", json_string(&ssh.target[..at])));
    }
    if let Some(port) = ssh.port {
        parts.push_str(&format!(",\"port\":{port}"));
    }
    parts.push('}');
    let hex: String = parts.bytes().map(|byte| format!("{byte:02x}")).collect();
    format!("ssh-remote+{hex}")
}

/// Node's `posix.normalize` for an absolute path: `.` and empty parts dropped, `..` resolved, a trailing slash kept.
fn normalize(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    let trailing = path.ends_with('/') && !parts.is_empty();
    format!("/{}{}", parts.join("/"), if trailing { "/" } else { "" })
}

/// Whether a place on the workspace is one to open: an absolute path, and a file in its folder.
pub fn is_workspace_place(folder: Option<&str>, file: Option<Option<&str>>) -> bool {
    let Some(folder) = folder else { return false };
    if folder.len() > 4096 || !folder.starts_with('/') || folder.contains('\0') {
        return false;
    }
    match file {
        // `file` was null.
        Some(None) => true,
        Some(Some(file)) => {
            file.len() <= 4096
                && !file.contains('\0')
                && file.starts_with(&format!("{}/", normalize(folder)))
        }
        // Neither null nor a string: not a place.
        None => false,
    }
}

/// The links that open a folder, then a file at a line, through one way of reaching the workspace.
fn links(
    at: impl Fn(&str) -> String,
    folder: &str,
    file: Option<&str>,
    line: Option<u32>,
) -> Vec<String> {
    match file {
        None => vec![at(folder)],
        Some(file) => vec![at(folder), format!("{}:{}", at(file), line.unwrap_or(1))],
    }
}

/// The links that open a workspace's folder, then its file at a line, in an editor here: none for an editor that can't open
/// a folder over SSH.
pub fn links_over_ssh(
    editor: &str,
    ssh: &SshTarget,
    folder: &str,
    file: Option<&str>,
    line: Option<u32>,
) -> Vec<String> {
    let Some(way) = way_of(editor) else {
        return Vec::new();
    };
    let at = |path: &str| {
        if way.zed {
            let port = ssh.port.map_or(String::new(), |port| format!(":{port}"));
            format!("zed://ssh/{}{port}{}", ssh.target, encoded(path))
        } else {
            format!(
                "{}://vscode-remote/{}{}",
                way.scheme,
                remote_ssh_authority(ssh),
                encoded(path)
            )
        }
    };
    links(at, folder, file, line)
}

/// The editors here that open a folder in a WSL distro: those of VS Code's family, through its WSL extension.
pub fn editors_in_wsl(here: &[Editor]) -> Vec<Editor> {
    here.iter()
        .filter(|one| way_of(&one.id).is_some_and(|way| !way.zed))
        .cloned()
        .collect()
}

/// The links that open a folder in the workspace's distro, then its file at a line: none for an editor without WSL's
/// extension.
pub fn links_in_wsl(
    editor: &str,
    wsl: &WslTarget,
    folder: &str,
    file: Option<&str>,
    line: Option<u32>,
) -> Vec<String> {
    let Some(way) = way_of(editor).filter(|way| !way.zed) else {
        return Vec::new();
    };
    let at = |path: &str| {
        format!(
            "{}://vscode-remote/wsl+{}{}",
            way.scheme,
            encode_component(&wsl.distro),
            encoded(path)
        )
    };
    links(at, folder, file, line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_editors_here_as_each_system_has_them_in_the_order_they_are_offered() {
        let home = Path::new("/home/ana");
        let ids = |system: &str, env: &[(&str, &str)], there: &[&str]| {
            let env = |name: &str| {
                let said = env.iter().find(|(one, _)| *one == name);
                said.map(|(_, value)| (*value).to_owned())
            };
            let there = |path: &Path| there.iter().any(|one| Path::new(one) == path);
            (found_on(system, home, &env, &there).into_iter())
                .map(|one| one.id)
                .collect::<Vec<_>>()
        };
        let apps = [
            "/home/ana/Applications/Zed.app",
            "/Applications/Visual Studio Code.app",
        ];
        assert_eq!(ids("macos", &[], &apps), ["vscode", "zed"]);
        let path = [("PATH", "/usr/bin")];
        // One the PATH of an app opened from a desktop doesn't hold is found where installers put it.
        let commands = ["/home/ana/.local/bin/zed", "/usr/bin/code"];
        assert_eq!(ids("linux", &path, &commands), ["vscode", "zed"]);
        assert!(ids("linux", &path, &["/usr/bin/subl"]).is_empty());
        let scripts = ["/home/ana/scoop/shims/cursor.cmd"];
        assert_eq!(ids("windows", &[], &scripts), ["cursor"]);
    }
}
