//! This computer's projects whose code is on a code host (the renderer's `shared/repositories/projectsHere.ts`), as its
//! own window told main: what a window on another computer's workspace offers to clone there, from where each one's code
//! is. Nothing in this computer's own window, and nothing while that window is closed: what it said isn't kept.

use std::collections::HashSet;
use std::sync::OnceLock;

use althar_contract::{
    ConnectionList, ConnectionSummary, ConnectionSummaryState, HeardConnectionSummary, Product,
};
use regex::Regex;

use super::remotes::parse_url;

/// One of this computer's projects, and a repository of it on a code host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectHere {
    pub project_id: String,
    pub name: String,
    pub ink: String,
    /// Its page on the host: https://github.com/acme/site.
    pub url: String,
    /// The code host it's on: one on a host Althar doesn't know isn't one of these.
    pub product: Product,
    /// The host's address and its path there, as Althar knows them: github.com, acme/site.
    pub host: String,
    pub path: String,
}

/// A remote of one of this computer's projects, as its window told main.
// host: the workspaces overview's `projects.local.list`, once the host port carries it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalRemote {
    pub product: String,
    pub url: String,
    pub host: String,
    pub path: String,
}

/// One of this computer's projects, as its window told main.
// host: the workspaces overview's `projects.local.list`, once the host port carries it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalProject {
    pub id: String,
    pub name: String,
    pub ink: String,
    pub remotes: Vec<LocalRemote>,
}

/// An address as a server's base is compared: its origin and path, no trailing slash, whatever its case. None for no
/// address.
fn base_of(address: &str) -> Option<String> {
    let url = parse_url(address)?;
    let default = matches!(
        (url.scheme.as_str(), url.port.as_deref()),
        ("https", Some("443")) | ("http", Some("80"))
    );
    let port = match &url.port {
        Some(port) if !default => format!(":{port}"),
        _ => String::new(),
    };
    Some(
        format!(
            "{}://{}{port}{}",
            url.scheme,
            url.host,
            url.path.trim_end_matches('/')
        )
        .to_lowercase(),
    )
}

/// The server a repository's page is on, base path and all, as its product lays its pages out (as main's `pageOf` makes
/// them): Bitbucket Data Center's under …/projects/KEY/repos/slug or …/users/name/repos/slug, the others' at the
/// repository's own path. https://git.acme.com/bitbucket/projects/PLAT/repos/tide is on https://git.acme.com/bitbucket,
/// and not on https://git.acme.com.
fn server_of(one: &ProjectHere) -> Option<String> {
    static DC: OnceLock<Regex> = OnceLock::new();
    let page = base_of(&one.url)?;
    if one.product == Product::BitbucketDc {
        let pattern = DC.get_or_init(|| {
            Regex::new(r"^(.*)/(?:projects|users)/[^/]+/repos/[^/]+(?:/.*)?$")
                .expect("a pattern that reads")
        });
        return pattern.captures(&page).map(|found| found[1].to_owned());
    }
    let own = format!("/{}", one.path.trim_matches('/').to_lowercase());
    page.strip_suffix(&own).map(str::to_owned)
}

/// Whether a connection of the workspace's is to the very server one of this computer's repositories is on, for its
/// product: a Jira on the same host isn't, nor another server at another base path there, one at the host's root included.
pub fn serves_here(connection: &ConnectionSummary, one: &ProjectHere) -> bool {
    connection.product == one.product
        && server_of(one)
            .is_some_and(|server| base_of(&connection.web_url).as_deref() == Some(&server))
}

/// Where the workspace clones a repository from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CloneFrom {
    Connection {
        connection_id: String,
        path: Vec<String>,
    },
    Url(String),
}

/// The code hosts whose page for a repository is its git address too; Bitbucket Data Center's isn't.
fn page_clones(product: &Product) -> bool {
    matches!(
        product,
        Product::Github | Product::Gitlab | Product::BitbucketCloud
    )
}

/// The connections of a list, as it knows them.
pub(super) fn connections_of(
    list: Option<&ConnectionList>,
) -> impl Iterator<Item = &ConnectionSummary> {
    list.into_iter()
        .flat_map(|list| &list.connections)
        .filter_map(|connection| match connection {
            HeardConnectionSummary::ConnectionSummary(connection) => Some(connection),
            _ => None,
        })
}

/// Where the workspace clones one of this computer's repositories from: through its own connection to that server for that
/// product, by the path Althar knows it at there, where it has one; else by its page, where that's its git address. None
/// where neither is so (a Bitbucket Data Center repository, with that server not connected there): it isn't offered.
pub fn clone_from_here(one: &ProjectHere, list: Option<&ConnectionList>) -> Option<CloneFrom> {
    let connection = connections_of(list).find(|candidate| {
        candidate.state == ConnectionSummaryState::Ready && serves_here(candidate, one)
    });
    if let Some(connection) = connection {
        return Some(CloneFrom::Connection {
            connection_id: connection.id.clone(),
            path: one.path.split('/').map(str::to_owned).collect(),
        });
    }
    page_clones(&one.product).then(|| CloneFrom::Url(one.url.clone()))
}

/// Which repository a clone from `clone_from_here` is: on one connection, by its path whatever its case; else by its
/// address.
fn source_key(source: &CloneFrom) -> String {
    match source {
        CloneFrom::Connection {
            connection_id,
            path,
        } => {
            format!("{connection_id}:{}", path.join("/").to_lowercase())
        }
        CloneFrom::Url(url) => {
            let trimmed = url.trim_end_matches('/');
            trimmed
                .strip_suffix(".git")
                .unwrap_or(trimmed)
                .trim_end_matches('/')
                .to_lowercase()
        }
    }
}

/// This computer's projects' repositories on code hosts, each once, for a window on another computer's workspace, those the
/// workspace can clone (`clone_from_here`) as its connections in `list` stand; none elsewhere (`on_a_workspace` is false in
/// this computer's own window).
pub fn projects_here(
    local: &[LocalProject],
    list: Option<&ConnectionList>,
    on_a_workspace: bool,
) -> Vec<ProjectHere> {
    if !on_a_workspace {
        return Vec::new();
    }
    let mut seen = HashSet::new();
    let mut here = Vec::new();
    for project in local {
        for remote in &project.remotes {
            let Ok(product) = serde_json::from_value::<Product>(remote.product.clone().into())
            else {
                continue;
            };
            let one = ProjectHere {
                project_id: project.id.clone(),
                name: project.name.clone(),
                ink: project.ink.clone(),
                url: remote.url.clone(),
                product,
                host: remote.host.clone(),
                path: remote.path.clone(),
            };
            // Each repository once, by where it's cloned from: two servers on one host, at their own base paths, aren't one.
            let Some(source) = clone_from_here(&one, list) else {
                continue;
            };
            if seen.insert(source_key(&source)) {
                here.push(one);
            }
        }
    }
    here
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn here(product: Product, url: &str, path: &str) -> ProjectHere {
        ProjectHere {
            project_id: "p".into(),
            name: "Site".into(),
            ink: "blue".into(),
            url: url.into(),
            product,
            host: "x".into(),
            path: path.into(),
        }
    }

    fn list(connections: serde_json::Value) -> ConnectionList {
        serde_json::from_value(
            json!({ "connections": connections, "cursor": 0, "places": [], "products": [] }),
        )
        .unwrap()
    }

    fn connection(id: &str, product: &str, web_url: &str, state: &str) -> serde_json::Value {
        json!({ "id": id, "name": id, "product": product, "state": state, "webUrl": web_url, "auth": "pkce", "account": { "login": "you", "name": null } })
    }

    #[test]
    fn a_page_is_on_the_server_its_path_leaves_over() {
        assert_eq!(
            server_of(&here(
                Product::Github,
                "https://github.com/acme/site",
                "acme/site"
            ))
            .as_deref(),
            Some("https://github.com")
        );
        assert_eq!(
            server_of(&here(
                Product::BitbucketDc,
                "https://git.acme.com/bitbucket/projects/PLAT/repos/tide",
                "PLAT/tide"
            ))
            .as_deref(),
            Some("https://git.acme.com/bitbucket")
        );
        assert_eq!(
            server_of(&here(
                Product::Github,
                "https://github.com/other",
                "acme/site"
            )),
            None
        );
    }

    #[test]
    fn clones_through_the_connection_to_that_very_server_else_by_the_page_where_that_is_its_git_address()
     {
        let list = list(json!([
            connection("conn_root", "bitbucket_dc", "https://git.acme.com", "ready"),
            connection(
                "conn_dc",
                "bitbucket_dc",
                "https://git.acme.com/bitbucket",
                "ready"
            ),
        ]));
        let dc = here(
            Product::BitbucketDc,
            "https://git.acme.com/bitbucket/projects/PLAT/repos/tide",
            "PLAT/tide",
        );
        assert_eq!(
            clone_from_here(&dc, Some(&list)),
            Some(CloneFrom::Connection {
                connection_id: "conn_dc".into(),
                path: vec!["PLAT".into(), "tide".into()]
            })
        );
        // Not connected there: a Bitbucket Data Center page isn't its git address.
        assert_eq!(clone_from_here(&dc, None), None);
        let github = here(Product::Github, "https://github.com/acme/site", "acme/site");
        assert_eq!(
            clone_from_here(&github, None),
            Some(CloneFrom::Url("https://github.com/acme/site".into()))
        );
        // A connection that needs signing in again doesn't clone.
        let stale = super::tests::list(json!([connection(
            "conn_gh",
            "github",
            "https://github.com",
            "reauth_required"
        )]));
        assert_eq!(
            clone_from_here(&github, Some(&stale)),
            Some(CloneFrom::Url("https://github.com/acme/site".into()))
        );
    }

    #[test]
    fn offers_each_repository_once_and_only_on_another_computers_workspace() {
        let remote = |url: &str| LocalRemote {
            product: "github".into(),
            url: url.into(),
            host: "github.com".into(),
            path: "acme/site".into(),
        };
        let local = vec![
            LocalProject {
                id: "p1".into(),
                name: "Site".into(),
                ink: "blue".into(),
                remotes: vec![remote("https://github.com/acme/site")],
            },
            LocalProject {
                id: "p2".into(),
                name: "Site again".into(),
                ink: "red".into(),
                remotes: vec![
                    remote("https://github.com/acme/site.git/"),
                    LocalRemote {
                        product: "other".into(),
                        url: "x".into(),
                        host: "x".into(),
                        path: "a/b".into(),
                    },
                ],
            },
        ];
        assert!(projects_here(&local, None, false).is_empty());
        let offered = projects_here(&local, None, true);
        assert_eq!(
            offered
                .iter()
                .map(|one| one.project_id.as_str())
                .collect::<Vec<_>>(),
            ["p1"]
        );
    }
}
