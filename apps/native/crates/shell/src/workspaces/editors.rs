//! This computer's editors, opening a workspace's files, as Electron's `apps/desktop/src/main/workspaces/editors.ts` has
//! it: a window on another computer's workspace opens a task's folder, and a file in it at its line, in an editor here
//! that works on a folder over SSH (VS Code, Cursor and Windsurf through Remote - SSH, Zed through its remote projects), or,
//! for a workspace in a WSL distro on this PC, in VS Code's family through its WSL extension. Its folder opens first, then
//! the file, by the editor's own links.
//!
//! Not as in the TS: the list of editors found here (`editorsHere` in `apps/desktop/src/runtime/editors.ts`, which looks for
//! each editor's app or command on this computer) isn't ported, and [`editors_over_ssh`] and [`editors_in_wsl`] take the
//! editors found, as the TS's tests give theirs; only the ids this module offers are known here. Nothing here runs a
//! program or touches the disk, so no thread of its own is needed.

use althar_contract::transport::ssh::SshTarget;
use althar_contract::transport::wsl::WslTarget;

/// An editor found here: its id and the name it is offered by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Editor {
    pub id: String,
    pub name: String,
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
