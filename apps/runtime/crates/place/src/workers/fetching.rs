//! Where a worker gets a task's code from (packages/runtime/src/workspace/workers/workerFetch.ts; ADR-103): it fetches the project's
//! repository from its code host itself, and the workspace sends only what the host hasn't. It needs no sign-in of its own: the
//! workspace lends it its own for each fetch and check, the code host connection's or, where none reaches the repository, what its
//! own git signs in with, as one header git sends, never written down there. And the worker's check of each of a project's
//! repositories, whether it can fetch it there, kept a while and asked again behind the lists that show it.

use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use althar_connectors::products::product_info;
use althar_git::Git;
use althar_git::remotes::Which;
use althar_kit::background::{Background, Scope};
use althar_kit::js::pattern::Pattern;
use althar_rt_store::reads::rows;
use althar_rt_store::{Lane, ReadError, Reads};
use althar_rt_workers::execution::Execution;
use althar_rt_workers::runs::checkout::is_remote_url;
use althar_rt_workers::runs::pool;
use althar_web::Secret;
use althar_wire::generated::RepositoryAccess;
use futures_util::StreamExt;
use futures_util::stream;

use super::KeptBehind;
use crate::connections::{Connections, HostOf};

/// How long a check that found a worker can fetch a repository stands before a list asks again, behind it.
pub const ACCESS_STANDS: i64 = 10 * 60_000;
/// How long one that found it can't stands: soon again, as the person signs it in there.
pub const REFUSAL_STANDS: i64 = 30_000;
/// How many repositories are looked at, or checked, at once.
const AT_ONCE: usize = 4;

/// Where a worker fetches a repository from, and the sign-in the workspace lends it there.
#[derive(Clone, Debug)]
pub struct FetchSource {
    /// Its code host's address, as the workspace's connection to it names it; or the remote's own, where no connection knows it.
    pub url: String,
    /// The remote here whose branches say what the host has.
    pub remote: String,
    /// The repository as the host names it.
    pub repository: String,
    /// The host as a person calls it.
    pub host: Option<&'static str>,
    /// The commands that sign a computer's git in to it, in order.
    pub sign_in: Option<&'static [&'static str]>,
    /// The sign-in the workspace lends the worker's git for each fetch and check, as git sends it: none where it has none for that
    /// address, and the worker fetches with its own.
    pub header: Option<Secret>,
}

/// A remote's address over HTTPS, as git's credential helpers know it: its SSH form's host and path; none for a folder.
pub fn https_of(url: &str) -> Option<String> {
    static SCP: LazyLock<Pattern> =
        LazyLock::new(|| Pattern::new(r"^[A-Za-z0-9._-]+@([A-Za-z0-9.-]+):([^/\n].*)$"));
    static SSH: LazyLock<Pattern> =
        LazyLock::new(|| Pattern::new(r"^ssh:\/\/(?:[^/]+@)?([^:/]+)(?::\d+)?\/(.+)$"));
    let found = SCP.exec::<3>(url).or_else(|| SSH.exec(url));
    if let Some([_, Some(host), Some(path)]) = found {
        return Some(format!("https://{host}/{path}"));
    }
    url.starts_with("https://").then(|| url.to_owned())
}

/// What looks for where a repository is fetched from.
#[derive(Clone)]
pub struct Sources {
    pub git: Git,
    pub connections: Connections,
}

impl Sources {
    /// The remote a repository's work is fetched from here, by its name and address: `origin`, else its only one; none where it has
    /// several and no `origin`.
    async fn remote_of(&self, worktree: &Path) -> Option<(String, String)> {
        let remotes = self.git.named_remotes(worktree, Which::Fetch).await.ok()?;
        let origin = remotes.iter().find(|remote| remote.name == "origin");
        let only = || {
            let first = remotes.first()?;
            remotes
                .iter()
                .all(|one| one.name == first.name)
                .then_some(first)
        };
        let remote = origin.or_else(only)?;
        Some((remote.name.clone(), remote.url.clone()))
    }

    /// Where a worker fetches a worktree's repository from: its code host's address, as the workspace's connection to it names it,
    /// with the connection's sign-in, the host's name and the commands that sign a computer's git in to it; or, where no connection
    /// knows it, the remote's address over HTTPS with what the workspace's own git signs in with, else as it is written, where a
    /// worker may fetch from it. None where it has no such remote.
    pub async fn of(&self, worktree: &Path) -> Option<FetchSource> {
        let (remote, address) = self.remote_of(worktree).await?;
        let one = [address.clone()];
        let found = self.connections.host_of(&one, HostOf::default()).await;
        if let Ok(Some(found)) = found
            && let Ok(repository) = found.host.repository(&found.path).await
            && let Ok(target) = found.host.push_target(&repository).await
            && is_remote_url(&target.url)
        {
            let hosting = found.host.hosting();
            let own = async || self.git.git_sign_in_for(worktree, &target.url).await;
            let header = match target.header {
                Some(header) => Some(header),
                None => own().await.map(Secret::new),
            };
            return Some(FetchSource {
                url: target.url,
                remote,
                repository: found.path.join("/"),
                host: Some(hosting.service),
                sign_in: hosting.git_sign_in,
                header,
            });
        }
        // The code host at its address, where Althar knows it with no connection to it (a hosted service's).
        let place = self.connections.place_of(&address).await.ok().flatten();
        let named = place.and_then(|place| {
            let hosting = product_info(place.code.as_ref()?.product.as_str())?.hosting?;
            Some((place.path.join("/"), hosting))
        });
        let sign_in = named.as_ref().and_then(|(_, hosting)| hosting.git_sign_in);
        let of = |url: String, header: Option<Secret>| FetchSource {
            url,
            remote: remote.clone(),
            repository: named
                .as_ref()
                .map_or_else(|| address.clone(), |(path, _)| path.clone()),
            host: named.as_ref().map(|(_, hosting)| hosting.service),
            sign_in,
            header,
        };
        if let Some(https) = https_of(&address).filter(|url| is_remote_url(url)) {
            if let Some(header) = self.git.git_sign_in_for(worktree, &https).await {
                return Some(of(https, Some(Secret::new(header))));
            }
            // Nothing to lend: the worker signs in itself. Where its host's commands sign a computer's git in over HTTPS, it fetches
            // over HTTPS, so what its check says to run is what lets it.
            if sign_in.is_some() {
                return Some(of(https, None));
            }
        }
        is_remote_url(&address).then(|| of(address.clone(), None))
    }
}

/// What a worker's check of a project's repository found, as the lists say it.
fn access_of(
    project_id: &str,
    source: &FetchSource,
    found: pool::RepositoryAccess,
) -> RepositoryAccess {
    let (fetches, problem) = match found {
        pool::RepositoryAccess::Fetches => (true, None),
        pool::RepositoryAccess::Refused(why) => (false, Some(why)),
    };
    let sign_in = source.sign_in.filter(|_| !fetches);
    RepositoryAccess {
        fetches,
        host: source.host.map(str::to_owned),
        problem,
        project_id: project_id.to_owned(),
        repository: source.repository.clone(),
        sign_in: sign_in.map(|commands| commands.iter().map(|one| (*one).to_owned()).collect()),
        extra: Default::default(),
    }
}

/// How long a check stands.
fn stands(access: &[RepositoryAccess]) -> i64 {
    match access.iter().all(|one| one.fetches) {
        true => ACCESS_STANDS,
        false => REFUSAL_STANDS,
    }
}

/// Where workers fetch tasks' repositories from, and what each worker's check of each project found.
pub struct WorkerFetches {
    execution: Execution,
    sources: Sources,
    reads: Reads,
    device_id: String,
    kept: KeptBehind<(String, String), Vec<RepositoryAccess>>,
}

impl WorkerFetches {
    pub fn new(
        execution: Execution,
        sources: Sources,
        reads: Reads,
        device_id: String,
        background: &Background,
        scope: &Scope,
    ) -> Arc<Self> {
        let scope = scope.child();
        Arc::new(Self {
            execution,
            sources,
            reads,
            device_id,
            kept: KeptBehind::new(
                "WorkerFetches.check",
                |found| stands(found),
                background.clone(),
                scope,
            ),
        })
    }

    /// What a worker's check of a project's repositories last found, asked again behind where it is old; none before the first.
    pub fn access_of(
        self: &Arc<Self>,
        worker_id: &str,
        project_id: &str,
    ) -> Option<Vec<RepositoryAccess>> {
        let one = (worker_id.to_owned(), project_id.to_owned());
        self.kept.of(one.clone(), || {
            let own = self.clone();
            async move { own.check(&one.0, &one.1).await.unwrap_or_default() }
        })
    }

    /// Each repository's folder of a project on this device, as its tasks' worktrees are made from.
    async fn repositories(&self, project_id: &str) -> Result<Vec<PathBuf>, ReadError> {
        let (device, project) = (self.device_id.clone(), project_id.to_owned());
        let read = self.reads.run(Lane::Background, move |connection| {
            let found = "SELECT l.path FROM repository_bindings b
      JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?1
      WHERE b.project_id = ?2 AND b.detached_at IS NULL ORDER BY b.created_at, b.rowid";
            rows(connection, found, [&device, &project], |row| {
                row.get::<_, String>(0)
            })
        });
        Ok(read.await?.into_iter().map(PathBuf::from).collect())
    }

    /// Asks a worker whether it can fetch each repository of a project from its code host. None for a repository with no remote a
    /// worker fetches from, or one it couldn't be asked about: not connected, or a release that takes its code from its workspace.
    async fn check(
        &self,
        worker_id: &str,
        project_id: &str,
    ) -> Result<Vec<RepositoryAccess>, ReadError> {
        let repositories = self.repositories(project_id).await?;
        let check = async |path: PathBuf| {
            let source = self.sources.of(&path).await?;
            let header = source.header.as_ref().map(Secret::told);
            let pool = self.execution.open()?.pool();
            let found = pool.check_repository(worker_id, &source.url, header).await;
            Some(access_of(project_id, &source, found.ok()?))
        };
        let checked = stream::iter(repositories).map(check).buffered(AT_ONCE);
        Ok(checked.filter_map(std::future::ready).collect().await)
    }
}

#[cfg(test)]
mod tests {
    use super::https_of;

    #[test]
    fn a_remotes_address_is_asked_for_over_https() {
        let asked = [
            (
                "git@github.com:meridian/api.git",
                Some("https://github.com/meridian/api.git"),
            ),
            (
                "ssh://git@git.example.com:2222/team/app.git",
                Some("https://git.example.com/team/app.git"),
            ),
            (
                "ssh://me@corp@git.example.com/team/app.git",
                Some("https://git.example.com/team/app.git"),
            ),
            (
                "https://github.com/meridian/api.git",
                Some("https://github.com/meridian/api.git"),
            ),
            ("/a/folder/here", None),
            ("file:///a/folder", None),
            ("git@host:/rooted.git", None),
        ];
        for (url, https) in asked {
            assert_eq!(https_of(url).as_deref(), https, "{url}");
        }
    }
}
