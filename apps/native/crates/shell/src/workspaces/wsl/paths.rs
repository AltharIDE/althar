//! A folder in a WSL distro, as Windows reaches it (`\\wsl.localhost\Ubuntu\home\you\code\site`, or `\\wsl$\…` as WSL
//! called it before), as Electron's `wsl/paths.ts` names it: the distro, and its path there. Picked or dropped on New
//! project on this PC, it's offered as a project in that distro, where git, tasks and terminals run beside it rather
//! than across a file share.
//!
//! One difference from the TS: `of` takes an id as `&str`, so the TS's "a value that isn't a string is no id" is the type's.

use std::sync::Mutex;

use althar_client::elsewhere::model::WslFolder;
use althar_contract::transport::wsl::is_distro;

fn is_separator(c: char) -> bool {
    c == '\\' || c == '/'
}

/// The distro and Linux path a Windows path names, where it's in a WSL distro; none where it isn't.
pub fn wsl_path_of(path: &str) -> Option<(String, String)> {
    let rest = path
        .strip_prefix(is_separator)?
        .strip_prefix(is_separator)?;
    let (host, rest) = rest.split_once(is_separator)?;
    if !host.eq_ignore_ascii_case("wsl.localhost") && !host.eq_ignore_ascii_case("wsl$") {
        return None;
    }
    let (distro, tail) = match rest.find(is_separator) {
        Some(at) => rest.split_at(at),
        None => (rest, ""),
    };
    if distro.is_empty() || !is_distro(distro) {
        return None;
    }
    let parts: Vec<&str> = tail.split(is_separator).filter(|p| !p.is_empty()).collect();
    if parts
        .iter()
        .any(|part| *part == "." || *part == ".." || part.contains(['\0', '\r', '\n']))
    {
        return None;
    }
    Some((distro.to_owned(), format!("/{}", parts.join("/"))))
}

/// Where a folder is in its distro, as the person knows the place: under a home, from ~.
pub fn where_in_distro(path: &str) -> String {
    let under = |prefix: &str, rest: &str| -> Option<String> {
        let tail = rest.strip_prefix(prefix)?;
        Some(tail.to_owned())
    };
    if let Some(tail) = under("/home/", path) {
        let user_end = tail.find('/').unwrap_or(tail.len());
        if user_end > 0 {
            return format!("~{}", &tail[user_end..]);
        }
    }
    if let Some(tail) = under("/root", path)
        && (tail.is_empty() || tail.starts_with('/'))
    {
        return format!("~{tail}");
    }
    path.to_owned()
}

/// The WSL folders picked or dropped in this run, by an id the window holds them by: the window is told the distro, the
/// folder's name and where it is, never a path main would take back from it.
#[derive(Default)]
pub struct WslFolders {
    held: Mutex<Vec<(String, String, String)>>,
}

impl WslFolders {
    pub fn new() -> WslFolders {
        WslFolders::default()
    }

    /// A folder in a distro, held: what the window is told of it.
    pub fn hold(&self, distro: &str, path: &str) -> WslFolder {
        let mut held = self.held.lock().unwrap_or_else(|p| p.into_inner());
        let id = match held.iter().find(|(_, d, p)| d == distro && p == path) {
            Some((id, _, _)) => id.clone(),
            None => {
                let id = format!("wslfolder_{}", uuid::Uuid::new_v4().simple());
                held.push((id.clone(), distro.to_owned(), path.to_owned()));
                id
            }
        };
        let name = path.rsplit('/').next().filter(|n| !n.is_empty());
        WslFolder {
            id,
            distro: distro.to_owned(),
            name: name.unwrap_or(distro).to_owned(),
            place: where_in_distro(path),
        }
    }

    /// The (distro, path) an id the window gave stands for; none for one main didn't give.
    pub fn of(&self, id: &str) -> Option<(String, String)> {
        let held = self.held.lock().unwrap_or_else(|p| p.into_inner());
        held.iter()
            .find(|(one, _, _)| one == id)
            .map(|(_, d, p)| (d.clone(), p.clone()))
    }
}
