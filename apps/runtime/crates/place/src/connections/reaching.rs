//! Which connection a repository uses: the one on its remote's host. And what a link is of, and which connection opens it.

use std::sync::Arc;

use althar_connectors::model::{CodeHost, Product, PushTarget};
use althar_connectors::products::{
    KnownHosts, LinkRef, RemoteRef, hosted_of, parse_link, parse_remote,
};
use althar_git::remotes::Which;
use althar_git::{Git, Target};
use althar_rt_store::ReadError;
use std::path::Path;

use super::places::{each_once, page_of};
use super::rows::{ConnectionInfo, Row, State};
use super::{Adapters, ConnectionError, Connections, hostname_of};

/// How a repository's host is looked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HostOf {
    /// Whether a connection that needs signing in again, made with gh's or glab's sign-in, takes the tool's again first.
    pub from_cli: bool,
}

/// A repository on a connected code host.
#[derive(Clone)]
pub struct Resolved {
    /// The connection.
    pub connection_id: String,
    /// Its code host.
    pub host: Arc<dyn CodeHost>,
    /// The repository's path there.
    pub path: Vec<String>,
    /// The remote that names it, as it was given.
    pub remote: String,
}

/// What a link is of, and the connection that opens it.
#[derive(Clone)]
pub struct Linked {
    /// The connection.
    pub connection_id: String,
    /// What it is of.
    pub reference: LinkRef,
    /// The connection's adapters.
    pub adapters: Adapters,
}

/// The code host a remote is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeAt {
    /// The product.
    pub product: Product,
    /// What it is called.
    pub name: String,
    /// Whether it is the hosted service.
    pub hosted: bool,
}

/// Where a repository's remote is, as Althar reads it without asking the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemotePlace {
    /// The host's name: github.com.
    pub host: String,
    /// The repository's path there: under the instance's own path, where a code host is known.
    pub path: Vec<String>,
    /// The code host there, where Althar knows one: by its hosted service, or an instance the person connected.
    pub code: Option<CodeAt>,
    /// The repository's page there; none where no code host is known.
    pub url: Option<String>,
    /// The connection to it there: one signed in, else one that needs signing in again; none where there is none.
    pub connection: Option<ConnectionInfo>,
}

/// The hosts a connection's links are on: its address's, and a Jira Cloud site's atlassian.net one too where it lives on
/// its own domain, since its links are on either.
fn link_hosts_of(row: &Row) -> Vec<String> {
    let mut hosts = vec![hostname_of(&row.web_url)];
    if row.known() == Some(Product::JiraCloud) {
        hosts.push(hostname_of(&row.api_url));
    }
    each_once(hosts.into_iter().filter(|host| !host.is_empty()))
}

impl Connections {
    fn known_hosts(&self, rows: &[Row]) -> KnownHosts {
        let mut hosts = hosted_of(self.connectors().products.iter().map(|one| &one.info));
        for row in rows {
            let Some(product) = row.known() else { continue };
            hosts.extend(link_hosts_of(row).into_iter().map(|host| (host, product)));
        }
        hosts
    }

    async fn reached_among(&self, rows: &[Row], remote: &str) -> String {
        let known = self.known_hosts(rows);
        let git = &self.0.parts.git;
        git.reached_remote(remote, |host| known.contains_key(host))
            .await
    }

    /// A remote with its host as Althar knows it: as written where it knows that host, else where ssh's config takes it.
    pub async fn reached(&self, remote: &str) -> Result<String, ReadError> {
        Ok(self.reached_among(&self.rows().await?, remote).await)
    }

    /// A connection's code host, where it is on a remote's host.
    fn host_at(&self, row: &Row, remote: &RemoteRef) -> Option<Arc<dyn CodeHost>> {
        let there = hostname_of(&row.web_url) == remote.host;
        there.then(|| self.adapters_of(row).host).flatten()
    }

    /// The code host the first of these remotes that is on a connection's is on.
    pub async fn host_of(
        &self,
        remotes: &[String],
        how: HostOf,
    ) -> Result<Option<Resolved>, ReadError> {
        let rows = self.rows().await?;
        let mut refs = Vec::new();
        for remote in remotes {
            let reached = self.reached_among(&rows, remote).await;
            refs.extend(parse_remote(&reached).map(|read| (read, remote)));
        }
        let resolved = |row: &Row, host, (read, remote): &(RemoteRef, &String)| Resolved {
            connection_id: row.id.clone(),
            host,
            path: read.path.clone(),
            remote: (*remote).clone(),
        };
        for on in &refs {
            for row in rows.iter().filter(|row| row.state == State::Ready) {
                if let Some(host) = self.host_at(row, &on.0) {
                    return Ok(Some(resolved(row, host, on)));
                }
            }
        }
        if !how.from_cli {
            return Ok(None);
        }
        // None ready there: one that needs signing in again, made with gh's or glab's sign-in, takes the tool's again where
        // it can.
        for on in &refs {
            for row in rows.iter().filter(|row| row.state == State::ReauthRequired) {
                if self.host_at(row, &on.0).is_none() {
                    continue;
                }
                self.take_cli(row).await;
                // Ready now: its tool's sign-in took over, or another call's did meanwhile.
                let now = self.row(&row.id).await.ok();
                let now = now.filter(|now| now.state == State::Ready);
                if let Some(now) = now
                    && let Some(host) = self.host_at(&now, &on.0)
                {
                    return Ok(Some(resolved(&now, host, on)));
                }
            }
        }
        Ok(None)
    }

    /// Where a remote is; none for a local path or anything else without a host.
    pub async fn place_of(&self, remote: &str) -> Result<Option<RemotePlace>, ReadError> {
        let rows = self.rows().await?;
        let Some(read) = parse_remote(&self.reached_among(&rows, remote).await) else {
            return Ok(None);
        };
        let connectors = self.connectors();
        let is_code = |row: &&Row| {
            let info = row.known().and_then(|product| connectors.of(product));
            info.is_some_and(|one| one.info.host) && hostname_of(&row.web_url) == read.host
        };
        let mut here = rows.iter().filter(is_code);
        let first = here.clone().next();
        let row = here.find(|row| row.state == State::Ready).or(first);
        let product = match row {
            Some(row) => row.known(),
            None => {
                let infos = connectors.products.iter().map(|one| &one.info);
                hosted_of(infos).get(&read.host).copied()
            }
        };
        let info = product
            .and_then(|product| connectors.of(product))
            .map(|one| one.info);
        let connection = row.map(|row| row.info(connectors));
        let Some(info) = info.filter(|info| info.host) else {
            return Ok(Some(RemotePlace {
                host: read.host,
                path: read.path,
                code: None,
                url: None,
                connection,
            }));
        };
        let service = info.hosted.map(|hosted| hosted.web_url);
        let service = service.filter(|web_url| hostname_of(web_url) == read.host);
        let web_url = match (&connection, service) {
            (Some(connection), _) => connection.web_url.clone(),
            (None, Some(web_url)) => web_url.to_owned(),
            (None, None) => format!("https://{}", read.host),
        };
        let page = page_of(info.product, &web_url, &read.path);
        Ok(Some(RemotePlace {
            host: read.host,
            path: page.path,
            code: Some(CodeAt {
                product: info.product,
                name: info.name.to_owned(),
                hosted: service.is_some(),
            }),
            url: Some(page.url),
            connection,
        }))
    }

    /// What a link is of, and the connection that opens it; none where it is no link to an issue or a change, or no
    /// connection is on its host.
    pub async fn resolve(&self, link: &str) -> Result<Option<Linked>, ReadError> {
        let rows = self.rows().await?;
        let Some(reference) = parse_link(link, &self.known_hosts(&rows)) else {
            return Ok(None);
        };
        let (product, host, workspace) = match &reference {
            LinkRef::Issue {
                product,
                host,
                workspace,
                ..
            } => (product, host, workspace.as_deref()),
            LinkRef::Change { product, host, .. } => (product, host, None),
        };
        let there = || {
            rows.iter().filter(|row| {
                let ready = row.state == State::Ready && row.known() == Some(*product);
                ready && link_hosts_of(row).contains(host)
            })
        };
        // A link that names its workspace goes to the connection in it, else to one that doesn't know its own yet, never to
        // another workspace's, where the same key is another issue; one that names none, to any.
        let row = match workspace {
            None => there().next(),
            Some(workspace) => there()
                .find(|row| {
                    let own = row.workspace.as_ref().map(|own| own.key.to_lowercase());
                    own.as_deref() == Some(workspace)
                })
                .or_else(|| there().find(|row| row.workspace.is_none())),
        };
        Ok(row.map(|row| Linked {
            connection_id: row.id.clone(),
            adapters: self.adapters_of(row),
            reference: reference.clone(),
        }))
    }
}

/// The place git reaches a repository its host gave by, signed in as its connection.
pub fn git_target(target: PushTarget) -> Target {
    Target {
        header: target.header.map(|header| header.told().to_owned()),
        url: target.url,
    }
}

/// Althar's own way to a remote of a clone, signed in, where a connection reaches its host: none where none does. The
/// coordinator's copies are fetched by it where the person's git can't reach the host.
pub async fn signed_remote(
    connections: &Connections,
    git: &Git,
    repository: &Path,
    remote: &str,
) -> Result<Option<PushTarget>, ConnectionError> {
    let remotes = git
        .named_remotes(repository, Which::Fetch)
        .await
        .unwrap_or_default();
    let Some(named) = remotes.into_iter().find(|one| one.name == remote) else {
        return Ok(None);
    };
    let Some(found) = connections.host_of(&[named.url], HostOf::default()).await? else {
        return Ok(None);
    };
    let there = found.host.repository(&found.path).await?;
    Ok(Some(found.host.push_target(&there).await?))
}
