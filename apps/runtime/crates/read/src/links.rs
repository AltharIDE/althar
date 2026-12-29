//! What a link that opens Althar names (packages/runtime/src/read/queries/links.ts): the projects it may mean, for the
//! window to draft its task in, or to say it has none. A project by its id, which is what Althar's own links give; or one
//! of its repositories as its code host names it, which is what a link written in an issue, a README or a script knows. The
//! repository is told by its remotes as Althar keeps them, never guessed from a folder's name: an SSH alias's host isn't
//! the code host's, so a link that names a host finds a repository whose remote goes through one only by its path.

use althar_git::address::parse_remote;
use althar_git::ssh_hosts::canonical_host;
use althar_kit::js;
use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;
use rusqlite::Connection;

/// A repository as a link names it: its path on its code host, in lower case, and that host where the link says one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedRepository {
    pub host: Option<String>,
    pub path: String,
}

althar_kit::js::patterns! {
    /// A remote as git writes it (git@github.com:acme/api.git).
    REMOTE = new(r"^[^@\s/]+@[^:/\s]+:");
    /// A folder on a computer, which is no repository's name on its host.
    FOLDER = new(r"^[/~.]|\\");
    DOT_GIT = new(r"\.git\/?$");
}

/// The repository a link names, or none where it names none: acme/api, github.com/acme/api, its address there, or its
/// remote.
pub fn repository_named(named: &str) -> Option<NamedRepository> {
    let text = js::trim(named);
    if text.contains("://") || REMOTE.test(text) {
        let remote = parse_remote(text)?;
        return Some(NamedRepository {
            host: Some(canonical_host(&remote.host)),
            path: remote.path.join("/").to_lowercase(),
        });
    }
    if FOLDER.test(text) {
        return None;
    }
    let bare = DOT_GIT.without_first(text);
    let parts: Vec<&str> = bare.split('/').filter(|part| !part.is_empty()).collect();
    if parts.len() < 2 || parts.iter().any(|part| part.contains(js::is_space)) {
        return None;
    }
    // A first part with a dot in it is the host's name, where a path follows it: github.com/acme/api.
    let (host, path) = if parts.len() > 2 && parts[0].contains('.') {
        (Some(canonical_host(parts[0])), &parts[1..])
    } else {
        (None, &parts[..])
    };
    Some(NamedRepository {
        host,
        path: path.join("/").to_lowercase(),
    })
}

impl NamedRepository {
    /// Whether a remote is it: the same path, on the same host where the link says one.
    fn is(&self, remote: &str) -> bool {
        parse_remote(remote).is_some_and(|read| {
            let host = self.host.as_ref();
            read.path.join("/").to_lowercase() == self.path
                && host.is_none_or(|host| canonical_host(&read.host) == *host)
        })
    }
}

/// The projects not archived that `named` names, newest first; never this computer's place for chats, which is none.
pub fn projects_named(connection: &Connection, named: &str) -> Result<Vec<String>, ReadError> {
    let found: Vec<(String, Option<String>)> = rows(
        connection,
        "SELECT p.id, b.remote_fingerprints FROM projects p
        LEFT JOIN repository_bindings b ON b.project_id = p.id AND b.detached_at IS NULL
        WHERE p.archived_at IS NULL AND p.kind = 'repository' ORDER BY p.created_at DESC, p.id DESC, b.created_at, b.rowid",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if found.iter().any(|(id, _)| id == named) {
        return Ok(vec![named.to_owned()]);
    }
    let Some(repository) = repository_named(named) else {
        return Ok(Vec::new());
    };
    let mut projects: Vec<String> = Vec::new();
    for (id, remotes) in found {
        let remotes: Vec<String> = remotes
            .and_then(|remotes| serde_json::from_str(&remotes).ok())
            .unwrap_or_default();
        if !projects.contains(&id) && remotes.iter().any(|remote| repository.is(remote)) {
            projects.push(id);
        }
    }
    Ok(projects)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_names_a_repository_as_its_host_does() {
        let on = |host: Option<&str>, path: &str| {
            Some(NamedRepository {
                host: host.map(str::to_owned),
                path: path.to_owned(),
            })
        };
        for (named, read) in [
            ("Acme/API", on(None, "acme/api")),
            (
                " github.com/acme/api.git/ ",
                on(Some("github.com"), "acme/api"),
            ),
            ("acme.io/api", on(None, "acme.io/api")),
            (
                "git@ssh.github.com:acme/api.git",
                on(Some("github.com"), "acme/api"),
            ),
            ("https://gitlab.com/a/b/c", on(Some("gitlab.com"), "a/b/c")),
            ("group/deep/api", on(None, "group/deep/api")),
            ("api", None),
            ("~/code/api", None),
            ("C:\\code\\api", None),
            ("acme/my api", None),
        ] {
            assert_eq!(repository_named(named), read, "{named}");
        }
    }
}
