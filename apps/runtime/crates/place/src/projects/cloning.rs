//! A repository cloned onto this computer from its host (`cloneRepository`,
//! packages/runtime/src/workspace/projects/folderSetup.ts, and where one comes from, packages/runtime/src/api/projects.ts):
//! into a folder of its name in the one the person chose, refused where that folder has something in it already, and taken
//! away again where the clone fails.

use std::path::{Path, PathBuf};

use althar_connectors::model::CodeHost;
use althar_git::address::parse_remote;
use althar_git::sign_in::Target;
use althar_git::{Git, GitFailed};
use althar_kit::errors::{CloneRefusal, ErrorCode, FolderRefusal};
use althar_kit::js::patterns;
use althar_rt_store::{ActError, ReadError};

use super::folder_setup::{free, land_whole};
use super::{base_name, folder_refused, on_disk, real};
use crate::connections::{ConnectionError, Connections};
use crate::connections::{HostOf, git_target};

patterns! {
    /// What git, or the ssh it runs, says of a host it had no connection to.
    UNREACHED = any_case(r"could not resolve (?:host|proxy)|temporary failure in name resolution|failed to connect to|could(?: not|n't) connect to server|network is unreachable|no route to host|(?:connection|operation) timed out");
    SIGN_ON = any_case(r"SAML|single sign-on|SSO");
    SIGN_IN = new(r"https://\S+/sso\S*");
    NOT_THERE = any_case(r"not found|does not exist|could not be found|Repository not found|404");
}

/// Where a clone comes from.
#[derive(Clone, Debug)]
pub enum From {
    /// A connection's host, by the repository's path there.
    Host {
        connection_id: String,
        path: Vec<String>,
    },
    Url(String),
}

/// A repository to clone: as its host names it, the host by name, the folder it goes in, and how git signs in to it.
struct Source {
    remote: String,
    host: String,
    folder: String,
    target: Target,
}

fn refused(
    why: CloneRefusal,
    (remote, host): (&str, &str),
    detail: Option<String>,
) -> ConnectionError {
    let (remote, host) = (remote.to_owned(), host.to_owned());
    ConnectionError::refused(ErrorCode::CloneRefused { why, remote, host }, detail)
}

/// The folder a repository's clone goes in: its name, as its host names it, the last part of its path.
fn clone_folder_of(path: &[String]) -> String {
    let name = path.last().map_or("", String::as_str);
    name.strip_suffix(".git").unwrap_or(name).to_owned()
}

/// Reads git's words for why a clone failed.
fn why_clone_failed(stderr: &str) -> CloneRefusal {
    // Before the rest: a host's own address, which these name, may hold any of their words.
    if UNREACHED.test(stderr) {
        CloneRefusal::Unreachable
    } else if SIGN_ON.test(stderr) {
        CloneRefusal::Sso
    } else if NOT_THERE.test(stderr) {
        CloneRefusal::NotFound
    } else {
        CloneRefusal::Failed
    }
}

/// How git reaches a repository through its host's own sign-in; refused where the host doesn't have it.
async fn target_of(
    host: &dyn CodeHost,
    path: &[String],
    (remote, named): (&str, &str),
) -> Result<Target, ConnectionError> {
    let repository = host.repository(path).await.map_err(|error| {
        tracing::debug!(%error, "A host didn't say which repository to clone");
        refused(CloneRefusal::NotFound, (remote, named), None)
    })?;
    Ok(git_target(host.push_target(&repository).await?))
}

/// Where a clone comes from, and how git signs in to it: a connection's host, by the repository's path there; or a URL,
/// through the connection whose host it is on where one is, else with the person's own sign-in.
async fn source_of(connections: &Connections, from: &From) -> Result<Source, ConnectionError> {
    match from {
        From::Host {
            connection_id,
            path,
        } => {
            let (info, adapters) = connections.adapters(connection_id).await?;
            let host = adapters.host;
            let host = host.ok_or_else(|| ActError::not_found("connection", connection_id))?;
            let remote = path.join("/");
            let target = target_of(host.as_ref(), path, (&remote, &info.name)).await?;
            Ok(Source {
                folder: clone_folder_of(path),
                host: info.name,
                remote,
                target,
            })
        }
        From::Url(url) => {
            let url = althar_kit::js::trim(url);
            let read = parse_remote(url);
            let read = read.ok_or_else(|| refused(CloneRefusal::NotFound, (url, ""), None))?;
            let remote = read.path.join("/");
            let remotes = [url.to_owned()];
            let found = connections.host_of(&remotes, HostOf::default());
            let target = match found.await.ok().flatten() {
                None => Target::unsigned(url),
                Some(found) => {
                    let named = (remote.as_str(), read.host.as_str());
                    target_of(found.host.as_ref(), &found.path, named).await?
                }
            };
            Ok(Source {
                folder: clone_folder_of(&read.path),
                host: read.host,
                remote,
                target,
            })
        }
    }
}

fn taken(path: &Path) -> ActError {
    folder_refused(FolderRefusal::Taken, &path.to_string_lossy())
}

/// The place a folder's name makes in `parent`; the name itself, joined as Node joins it, where it is more than a name.
fn named_in(parent: &Path, folder: &str) -> Result<PathBuf, PathBuf> {
    let path = althar_git::resolve(parent, format!("./{folder}"));
    let is_name = !matches!(folder, "" | "." | "..");
    if is_name && path.parent() == Some(parent) {
        Ok(path)
    } else {
        Err(path)
    }
}

/// Clones a repository into a folder of its name in `parent`, or named `folder`, each folder made where it isn't there: its
/// path. An empty folder of that name is used as it is; one with something in it is refused, as it may be someone's work.
/// git clones into a hidden folder of this clone's own beside it, moved into place once it's whole, and only where that is
/// still free. Where the clone fails, or is stopped, what it made goes, so trying again finds the place free. With no git to
/// clone with, it fails as git's own.
pub async fn clone_repository(
    (git, connections): (&Git, &Connections),
    parent: &str,
    from: &From,
    folder: Option<&str>,
) -> Result<String, ConnectionError> {
    let source = source_of(connections, from).await?;
    let folder = folder.unwrap_or(&source.folder).to_owned();
    let within = parent.to_owned();
    let placed = on_disk(move || {
        let parent = PathBuf::from(real(&within));
        let path = named_in(&parent, &folder)?;
        if free(&path) {
            Ok((parent, path))
        } else {
            Err(path)
        }
    });
    let (parent, path) = placed.await?.map_err(|path| taken(&path))?;
    // The place itself is made where it isn't there yet, as a workspace's first place for projects is.
    let place = parent.clone();
    let made = on_disk(move || std::fs::create_dir_all(place)).await?;
    made.map_err(|error| ReadError::unreadable("the place for a clone", error))?;
    let build = |staging: PathBuf| {
        let (source, parent) = (&source, &parent);
        async move {
            let staging = base_name(&staging.to_string_lossy());
            let cloned = git.clone_into(parent, &staging, &source.target).await;
            cloned.map(drop).map_err(|failed| said(failed, source))
        }
    };
    land_whole(&path, "cloning", build, || taken(&path)).await?;
    Ok(on_disk(move || real(&path.to_string_lossy())).await?)
}

/// Why git didn't clone it, with where the person can sign in, or what git said: its own failure where there is no git.
fn said(failed: GitFailed, source: &Source) -> ConnectionError {
    if failed.missing.is_some() {
        return ActError::from(failed).into();
    }
    tracing::warn!(%failed, "A repository couldn't be cloned");
    let why = why_clone_failed(&failed.stderr);
    let detail = match why {
        CloneRefusal::Sso => sign_in_of(&failed.stderr),
        CloneRefusal::Failed if failed.timed_out.is_some() => Some("It took too long.".to_owned()),
        CloneRefusal::Failed => Some(failed.stderr.clone()),
        _ => None,
    };
    refused(why, (&source.remote, &source.host), detail)
}

/// Where the person signs in to their organization, as the host says it.
fn sign_in_of(stderr: &str) -> Option<String> {
    let [url] = SIGN_IN.exec::<1>(stderr)?;
    url.map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the TypeScript reads them (packages/runtime/tests/workspace/projects/folderSetup.test.ts).
    #[test]
    fn says_why_a_clone_failed_by_gits_words() {
        for (stderr, why) in [
            (
                "remote: The `northwind' organization has enabled or enforced SAML SSO.",
                CloneRefusal::Sso,
            ),
            ("remote: Repository not found.", CloneRefusal::NotFound),
            (
                "fatal: The requested URL returned error: 404",
                CloneRefusal::NotFound,
            ),
            (
                "fatal: unable to access 'https://sso.example.test/': Could not resolve host: sso.example.test",
                CloneRefusal::Unreachable,
            ),
            (
                "ssh: connect to host git.example.test port 22: Operation timed out",
                CloneRefusal::Unreachable,
            ),
            ("fatal: early EOF", CloneRefusal::Failed),
            ("", CloneRefusal::Failed),
        ] {
            assert_eq!(why_clone_failed(stderr), why, "{stderr}");
        }
    }

    #[test]
    fn says_where_to_sign_in_to_an_organization() {
        let said = "To access this repository, visit https://github.com/orgs/northwind/sso?authorization_request=A1 and try again.";
        let at = "https://github.com/orgs/northwind/sso?authorization_request=A1";
        assert_eq!(sign_in_of(said).as_deref(), Some(at));
        assert_eq!(sign_in_of("SAML SSO"), None);
    }

    #[test]
    fn a_clone_is_named_by_the_last_of_its_path() {
        let folder = |path: &[&str]| {
            let path: Vec<String> = path.iter().map(|part| (*part).to_owned()).collect();
            clone_folder_of(&path)
        };
        assert_eq!(folder(&["northwind", "app"]), "app");
        assert_eq!(folder(&["northwind", "app.git"]), "app");
        assert_eq!(folder(&[]), "");
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_is_a_name_and_never_a_path() {
        let parent = Path::new("/w/code");
        assert_eq!(named_in(parent, "app"), Ok(parent.join("app")));
        // As Node joins them: never above the place it is asked for in.
        assert_eq!(named_in(parent, "/etc"), Ok(parent.join("etc")));
        for wrong in ["", ".", "..", "a/b", "../app"] {
            assert!(named_in(parent, wrong).is_err(), "{wrong}");
        }
    }
}
