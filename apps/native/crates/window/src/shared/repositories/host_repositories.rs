//! The repositories a clone is chosen from (the renderer's `shared/repositories/hostRepositories.ts`): the person's own on
//! the code hosts connected, all of them together, and one a URL pasted names, on a host connected where it is one, else
//! cloned with the person's own git sign-in. A new project clones from them, and so does a project adding a repository it
//! doesn't have yet. On another computer's workspace, this computer's projects too, each from where its code is, said so.
//!
//! The renderer's hook reads each host's list (`keys::host_repositories`) and reach (`keys::host_reach`) and the folders main
//! found; [`host_repositories`] is what it makes of them once read, and a screen watches those reads and calls it as they
//! move. Not ported: `checkoutOf`, which grants a found folder through the host port and reads it through the API (the
//! screen that clones does that).

use althar_contract::{
    ConnectionList, ConnectionSummary, ConnectionSummaryState, HeardProductOption, HostReach,
    HostRepository, Product, Service,
};
use althar_words::words;
use jiff::Timestamp;

use super::projects_here::{CloneFrom, ProjectHere, clone_from_here, connections_of, serves_here};
use super::remotes::{hostname_of, remote_of};
use crate::shared::words::{Brand, ago, device};

/// The code hosts Althar works with, in the order they're offered.
pub const HOST_SERVICES: [Service; 3] = [Service::Github, Service::Gitlab, Service::Bitbucket];

/// A service's name and mark (`features/connections/ways.ts`' `serviceName`, `serviceBrand`).
// features/connections/ways.ts once ported.
fn service_name(service: Service) -> &'static str {
    match service {
        Service::Github => "GitHub",
        Service::Gitlab => "GitLab",
        Service::Bitbucket => "Bitbucket",
        Service::Linear => "Linear",
        Service::Jira => "Jira",
        Service::Trello => "Trello",
        Service::Clickup => "ClickUp",
    }
}

fn service_brand(service: Service) -> Brand {
    match service {
        Service::Github => Brand::GitHub,
        Service::Gitlab => Brand::GitLab,
        Service::Bitbucket => Brand::Bitbucket,
        Service::Linear => Brand::Linear,
        Service::Jira => Brand::Jira,
        Service::Trello => Brand::Trello,
        Service::Clickup => Brand::ClickUp,
    }
}

/// The service a product is an edition of: Bitbucket for Bitbucket Cloud and Data Center alike.
pub fn service_of_product(product: Product) -> Service {
    match product {
        Product::Github => Service::Github,
        Product::Gitlab => Service::Gitlab,
        Product::BitbucketCloud | Product::BitbucketDc => Service::Bitbucket,
        Product::Linear => Service::Linear,
        Product::JiraCloud | Product::JiraDc => Service::Jira,
        Product::Trello => Service::Trello,
        Product::Clickup => Service::Clickup,
    }
}

/// What a host calls a repository.
pub fn thing_of(service: Service) -> &'static str {
    let said = &words().app.shared.host_repositories;
    if service == Service::Gitlab {
        said.project
    } else {
        said.repository
    }
}

/// A repository's path on a host, as its URL says it: https://github.com/a/b, git@github.com:a/b.git. None for anything
/// else.
fn pasted_of(typed: &str) -> Option<super::remotes::RemoteRef> {
    let text = typed.trim();
    let lower = text.to_lowercase();
    if !(lower.starts_with("https://")
        || lower.starts_with("http://")
        || lower.starts_with("ssh://")
        || lower.starts_with("git@"))
    {
        return None;
    }
    let reference = remote_of(text.trim_end_matches('/'))?;
    reference.path.contains('/').then_some(reference)
}

/// A repository chosen to clone: on a connection's host, by its path there, or by a URL pasted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloneChoice {
    /// How the list knows it.
    pub id: String,
    /// As its host names it: balazs/tidepool.
    pub remote: String,
    pub from: CloneFrom,
    /// Its host, where Althar knows it: what its changes and issues are called there.
    pub product: Option<Product>,
    /// Its host's name: GitHub, or the host a URL names.
    pub host_name: String,
    /// Its host's address, as a remote names it: github.com. With `remote`, which repository it is.
    pub host: String,
    /// A repository main found of the same name, which may be it, on this computer already: added, not cloned, where it is.
    pub here: Option<Here>,
}

/// A repository main found on this computer: its id, and where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Here {
    pub found: String,
    pub r#where: String,
}

/// A repository main found where people keep code (the host port's `findRepositories`).
// host: the host port's found repository, once it carries it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub id: String,
    pub name: String,
    pub r#where: String,
}

/// Whether two remotes are one repository: the same host, and the same path there, which code hosts read whatever its case.
pub fn same_repository(one: (&str, &str), other: (&str, &str)) -> bool {
    let path = |remote: &str| remote.strip_suffix(".git").unwrap_or(remote).to_lowercase();
    one.0.to_lowercase() == other.0.to_lowercase() && path(one.1) == path(other.1)
}

/// The code hosts connected and ready.
pub fn ready_hosts(list: Option<&ConnectionList>) -> Vec<&ConnectionSummary> {
    connections_of(list)
        .filter(|connection| {
            connection.state == ConnectionSummaryState::Ready
                && HOST_SERVICES.contains(&service_of_product(connection.product))
        })
        .collect()
}

/// A host the setup offers.
// kit: setup/SetupHost once the kit is a dependency without GPUI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupHost {
    pub id: String,
    pub name: String,
    pub brand: Brand,
    /// What it calls a repository: a project, on GitLab.
    pub thing: String,
    pub connected: bool,
    /// How it connects, said where it isn't yet: in the browser, or with a token.
    pub how: String,
}

/// A repository on a connected host, to clone, or to add where it is on this computer already.
// kit: setup/HostedRepository once the kit is a dependency without GPUI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostedRepository {
    pub id: String,
    /// Its host, by `SetupHost.id`.
    pub host: String,
    /// Who it belongs to, as the host names them, nested groups and all: northwind/platform.
    pub owner: String,
    pub name: String,
    pub description: Option<String>,
    pub private: bool,
    /// When it was last pushed to, said: yesterday.
    pub pushed: Option<String>,
    /// Named like the project.
    pub like: bool,
    /// Archived on its host: listed after the rest, to clone, said so in place of when it was pushed.
    pub archived: bool,
    /// Where it is on this computer already, when it is: added, not cloned.
    pub here: Option<String>,
    /// Where else it is, said in place of when it was pushed: one of your projects on another computer.
    pub from: Option<String>,
    /// Its host's mark, where its host isn't one of those offered.
    pub brand: Option<Brand>,
}

/// A host that lists fewer repositories than its account has.
// kit: setup/SetupLimited once the kit is a dependency without GPUI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupLimited {
    pub host: String,
    pub by: String,
    pub url: Option<String>,
    pub owner: Option<String>,
}

/// What reading one connection's repositories came to: what it listed, and whether it couldn't.
#[derive(Clone, Debug, Default)]
pub struct Listed {
    pub data: Option<Vec<HostRepository>>,
    pub failed: bool,
}

/// What a screen has read for [`host_repositories`].
pub struct Reads<'a> {
    pub list: Option<&'a ConnectionList>,
    /// Each ready code host's repositories, in `ready_hosts`' order.
    pub listed: &'a [Listed],
    /// Each ready code host's reach, in the same order: none until read (or where the workspace doesn't say).
    pub reach: &'a [Option<HostReach>],
    /// What main found here.
    pub found: &'a [Found],
    pub projects_here: &'a [ProjectHere],
    pub now: Timestamp,
}

pub struct HostRepositories {
    pub hosts: Vec<SetupHost>,
    /// None while they're read and none has come yet; all the hosts' together.
    pub repositories: Option<Vec<HostedRepository>>,
    /// The hosts whose repositories couldn't be read, by service.
    pub failed: Vec<Service>,
    /// The hosts that list fewer than their account has.
    pub limited: Vec<SetupLimited>,
    pub pasted: Option<HostedRepository>,
    codes: Vec<ConnectionSummary>,
    all: Vec<HostedRepository>,
    pasted_clone: Option<CloneChoice>,
    found: Vec<Found>,
    projects_here: Vec<ProjectHere>,
    list: Option<ConnectionList>,
}

impl HostRepositories {
    /// The code hosts connected and ready.
    pub fn code_hosts(&self) -> &[ConnectionSummary] {
        &self.codes
    }

    /// The repository a row is, to clone; none for one not listed.
    pub fn clone_of(&self, id: &str) -> Option<CloneChoice> {
        if let Some(pasted) = self.pasted_clone.as_ref().filter(|pasted| pasted.id == id) {
            return Some(pasted.clone());
        }
        let found_by_name = |name: &str| {
            self.found
                .iter()
                .find(|one| one.name.to_lowercase() == name.to_lowercase())
        };
        let mine = self
            .projects_here
            .iter()
            .find(|one| format!("here:{}", one.url) == id);
        let source = mine.and_then(|mine| clone_from_here(mine, self.list.as_ref()));
        if let (Some(mine), Some(source)) = (mine, source) {
            return Some(CloneChoice {
                id: id.to_owned(),
                remote: mine.path.clone(),
                from: source,
                product: Some(mine.product),
                host_name: service_name(service_of_product(mine.product)).to_owned(),
                host: mine.host.clone(),
                here: None,
            });
        }
        let connection = self
            .codes
            .iter()
            .find(|one| id.starts_with(&format!("{}:", one.id)))?;
        let shown = self.all.iter().find(|one| one.id == id)?;
        let path: Vec<String> = shown
            .owner
            .split('/')
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .chain([shown.name.clone()])
            .collect();
        let here = found_by_name(&shown.name);
        Some(CloneChoice {
            id: id.to_owned(),
            remote: path.join("/"),
            from: CloneFrom::Connection {
                connection_id: connection.id.clone(),
                path,
            },
            product: Some(connection.product),
            host_name: connection.name.clone(),
            host: hostname_of(&connection.web_url),
            here: here.map(|here| Here {
                found: here.id.clone(),
                r#where: here.r#where.clone(),
            }),
        })
    }
}

/// The repositories on the hosts `list` has connected, found by `query`, a URL pasted in it naming one. Those with a name
/// that has one of `like` in it come first, as a new project's name suggests.
pub fn host_repositories(reads: &Reads<'_>, query: &str, like: &[String]) -> HostRepositories {
    let said = &words().app.shared.host_repositories;
    let code_hosts = ready_hosts(reads.list);
    let options: Vec<&althar_contract::ProductOption> = reads
        .list
        .into_iter()
        .flat_map(|list| &list.products)
        .filter_map(|option| match option {
            HeardProductOption::ProductOption(option) => Some(option),
            _ => None,
        })
        .collect();
    let hosts: Vec<SetupHost> = HOST_SERVICES
        .iter()
        .map(|service| {
            let option = options
                .iter()
                .find(|option| option.service == *service && option.hosted_url.is_some());
            SetupHost {
                id: service.as_str().to_owned(),
                name: service_name(*service).to_owned(),
                brand: service_brand(*service),
                thing: thing_of(*service).to_owned(),
                connected: code_hosts
                    .iter()
                    .any(|connection| service_of_product(connection.product) == *service),
                how: if option.is_some_and(|option| option.browser_sign_in) {
                    said.browser
                } else if option.is_some_and(|option| {
                    option
                        .token_needs
                        .as_ref()
                        .is_some_and(|needs| needs.as_str() == "email")
                }) {
                    said.atlassian_token
                } else {
                    said.token
                }
                .to_owned(),
            }
        })
        .collect();

    // What main found here, by name: a repository of the same name may be the one to clone, and is added, not cloned, if so.
    let found_by_name = |name: &str| {
        reads
            .found
            .iter()
            .find(|one| one.name.to_lowercase() == name.to_lowercase())
    };
    let like_it = |name: &str| {
        like.iter()
            .any(|word| name.to_lowercase().contains(word.as_str()))
    };
    let repository_of = |connection: &ConnectionSummary, path: &[String]| {
        let name = path.last().cloned().unwrap_or_default();
        HostedRepository {
            id: format!("{}:{}", connection.id, path.join("/")),
            host: service_of_product(connection.product).as_str().to_owned(),
            owner: path[..path.len().saturating_sub(1)].join("/"),
            like: like_it(&name),
            here: found_by_name(&name).map(|here| here.r#where.clone()),
            name,
            description: None,
            private: false,
            pushed: None,
            archived: false,
            from: None,
            brand: None,
        }
    };
    let mut all: Vec<HostedRepository> = code_hosts
        .iter()
        .enumerate()
        .flat_map(|(at, connection)| {
            // Archived ones too: they clone, and are listed after the rest, said so.
            reads
                .listed
                .get(at)
                .and_then(|listed| listed.data.as_ref())
                .into_iter()
                .flatten()
                .map(|one| HostedRepository {
                    description: one.description.clone(),
                    private: one.private,
                    pushed: one.pushed_at.as_deref().map(|at| ago(at, reads.now)),
                    archived: one.archived,
                    ..repository_of(connection, &one.path)
                })
                .collect::<Vec<_>>()
        })
        .collect();

    // On another computer's workspace, this computer's projects, by where their code is: one the workspace lists already
    // says so; the rest are cloned by their address, with the workspace's own sign-in to that host where it has one.
    let on_here = said.on_device(device().this);
    // Listed through the workspace's connection to that very server, for its product, by the same path: another server on
    // the same host, at a base path of its own, may list a repository of the same path that isn't it.
    let workspace_has = |all: &[HostedRepository], one: &ProjectHere| {
        all.iter().position(|listed| {
            code_hosts
                .iter()
                .find(|connection| listed.id.starts_with(&format!("{}:", connection.id)))
                .is_some_and(|connection| {
                    serves_here(connection, one)
                        && same_repository(
                            (&one.host, &format!("{}/{}", listed.owner, listed.name)),
                            (&one.host, &one.path),
                        )
                })
        })
    };
    for one in reads.projects_here {
        if let Some(at) = workspace_has(&all, one) {
            all[at].from = Some(on_here.clone());
        }
    }
    let from_here: Vec<HostedRepository> = reads
        .projects_here
        .iter()
        .filter(|one| workspace_has(&all, one).is_none())
        .map(|one| {
            let name = one.path.rsplit('/').next().unwrap_or(&one.path).to_owned();
            let service = service_of_product(one.product);
            let owner: Vec<&str> = one.path.split('/').collect();
            HostedRepository {
                id: format!("here:{}", one.url),
                host: service.as_str().to_owned(),
                owner: owner[..owner.len() - 1].join("/"),
                like: like_it(&name),
                name,
                description: None,
                private: false,
                pushed: None,
                archived: false,
                here: None,
                from: Some(on_here.clone()),
                brand: Some(service_brand(service)),
            }
        })
        .collect();
    all.splice(0..0, from_here);
    let reading = reads
        .listed
        .iter()
        .any(|one| one.data.is_none() && !one.failed);
    let failed = code_hosts
        .iter()
        .enumerate()
        .filter(|(at, _)| reads.listed.get(*at).is_some_and(|listed| listed.failed))
        .map(|(_, connection)| service_of_product(connection.product))
        .collect();
    let limited = code_hosts
        .iter()
        .enumerate()
        .filter_map(|(at, connection)| {
            let said = reads.reach.get(at)?.as_ref()?.limited.as_ref()?;
            if reads.listed.get(at).is_some_and(|listed| listed.failed) {
                return None;
            }
            Some(SetupLimited {
                host: service_of_product(connection.product).as_str().to_owned(),
                by: said.by.as_str().to_owned(),
                url: said.url.clone(),
                owner: said.owner.clone(),
            })
        })
        .collect();

    // A URL pasted: the repository it names, on a host connected where one is; else cloned with the person's own git sign-in.
    let reference = pasted_of(query);
    let pasted_connection = reference.as_ref().and_then(|reference| {
        code_hosts
            .iter()
            .find(|connection| hostname_of(&connection.web_url) == reference.host)
    });
    let pasted_clone = reference.as_ref().map(|reference| {
        let last = reference.path.rsplit('/').next().unwrap_or("").to_owned();
        CloneChoice {
            id: match pasted_connection {
                None => format!("url:{}", query.trim()),
                Some(connection) => format!("{}:{}", connection.id, reference.path),
            },
            remote: reference.path.clone(),
            from: match pasted_connection {
                None => CloneFrom::Url(query.trim().to_owned()),
                Some(connection) => CloneFrom::Connection {
                    connection_id: connection.id.clone(),
                    path: reference.path.split('/').map(str::to_owned).collect(),
                },
            },
            product: pasted_connection.map(|connection| connection.product),
            host_name: pasted_connection.map_or_else(
                || reference.host.clone(),
                |connection| connection.name.clone(),
            ),
            host: reference.host.clone(),
            here: found_by_name(&last).map(|here| Here {
                found: here.id.clone(),
                r#where: here.r#where.clone(),
            }),
        }
    });
    let pasted = match (&reference, &pasted_clone) {
        (Some(reference), Some(clone)) => Some(
            all.iter()
                .find(|one| one.id == clone.id)
                .cloned()
                .unwrap_or_else(|| {
                    let mut owner: Vec<&str> = reference.path.split('/').collect();
                    let name = owner.pop().unwrap_or(&reference.path).to_owned();
                    HostedRepository {
                        id: clone.id.clone(),
                        host: pasted_connection.map_or_else(String::new, |connection| {
                            service_of_product(connection.product).as_str().to_owned()
                        }),
                        owner: owner.join("/"),
                        name,
                        description: None,
                        private: false,
                        pushed: None,
                        like: false,
                        archived: false,
                        here: None,
                        from: None,
                        brand: None,
                    }
                }),
        ),
        _ => None,
    };
    let codes: Vec<ConnectionSummary> = code_hosts.into_iter().cloned().collect();
    HostRepositories {
        hosts,
        repositories: if reading && all.is_empty() {
            None
        } else {
            Some(all.clone())
        },
        failed,
        limited,
        pasted,
        codes,
        all,
        pasted_clone,
        found: reads.found.to_vec(),
        projects_here: reads.projects_here.to_vec(),
        list: reads.list.cloned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn list() -> ConnectionList {
        serde_json::from_value(json!({
            "connections": [{
                "id": "conn_gh", "name": "GitHub", "product": "github", "state": "ready",
                "webUrl": "https://github.com", "auth": "pkce",
                "account": { "login": "you", "name": null }
            }],
            "cursor": 0,
            "places": [],
            "products": [{
                "product": "github", "service": "github", "name": "GitHub", "host": true, "tracker": false,
                "hostedUrl": "https://github.com", "browserSignIn": true, "selfHosted": false,
                "keyChecks": [], "tokenPrefixes": [], "tokenHelpForKey": null, "tokenNeeds": null
            }]
        }))
        .unwrap()
    }

    fn listed(paths: &[&[&str]]) -> Listed {
        Listed {
            data: Some(
                paths
                    .iter()
                    .map(|path| HostRepository {
                        path: path.iter().map(|part| (*part).to_owned()).collect(),
                        web_url: "https://github.com/x".into(),
                        ..HostRepository::default()
                    })
                    .collect(),
            ),
            failed: false,
        }
    }

    fn found() -> Vec<Found> {
        vec![Found {
            id: "found_1".into(),
            name: "Site".into(),
            r#where: "~/code".into(),
        }]
    }

    #[test]
    fn lists_what_the_connected_hosts_have_and_says_what_is_here_already() {
        let list = list();
        let listed = [listed(&[&["acme", "site"], &["acme", "api"]])];
        let found = found();
        let reads = Reads {
            list: Some(&list),
            listed: &listed,
            reach: &[None],
            found: &found,
            projects_here: &[],
            now: Timestamp::UNIX_EPOCH,
        };
        let all = host_repositories(&reads, "", &["api".to_owned()]);
        let rows = all.repositories.clone().unwrap();
        assert_eq!(
            rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            ["conn_gh:acme/site", "conn_gh:acme/api"]
        );
        assert_eq!(rows[0].here.as_deref(), Some("~/code"));
        assert_eq!((rows[0].like, rows[1].like), (false, true));
        assert!(all.hosts[0].connected && !all.hosts[1].connected);
        assert_eq!(all.hosts[1].thing, "project");
        let choice = all.clone_of("conn_gh:acme/site").unwrap();
        assert_eq!(choice.remote, "acme/site");
        assert_eq!(choice.host, "github.com");
        assert_eq!(
            choice.here.as_ref().map(|here| here.found.as_str()),
            Some("found_1")
        );
        assert_eq!(all.clone_of("conn_gh:acme/none"), None);
    }

    #[test]
    fn a_url_pasted_names_a_repository_on_a_host_connected_or_not() {
        let list = list();
        let listed = [listed(&[])];
        let reads = Reads {
            list: Some(&list),
            listed: &listed,
            reach: &[None],
            found: &[],
            projects_here: &[],
            now: Timestamp::UNIX_EPOCH,
        };
        let on_github = host_repositories(&reads, "https://github.com/acme/tide.git", &[]);
        let pasted = on_github.pasted.unwrap();
        assert_eq!(
            (
                pasted.id.as_str(),
                pasted.host.as_str(),
                pasted.owner.as_str(),
                pasted.name.as_str()
            ),
            ("conn_gh:acme/tide", "github", "acme", "tide")
        );
        let elsewhere = host_repositories(&reads, "git@git.acme.com:team/tide.git", &[]);
        let choice = elsewhere
            .clone_of("url:git@git.acme.com:team/tide.git")
            .unwrap();
        assert_eq!(
            choice.from,
            CloneFrom::Url("git@git.acme.com:team/tide.git".into())
        );
        assert_eq!(
            (choice.host_name.as_str(), choice.product),
            ("git.acme.com", None)
        );
        assert!(host_repositories(&reads, "tide", &[]).pasted.is_none());
    }

    #[test]
    fn a_repository_is_one_whatever_its_case_or_dot_git() {
        assert!(same_repository(
            ("GitHub.com", "Acme/Site.git"),
            ("github.com", "acme/site")
        ));
        assert!(!same_repository(
            ("github.com", "acme/site"),
            ("gitlab.com", "acme/site")
        ));
    }

    #[test]
    fn reads_while_nothing_has_come_and_says_a_failed_host() {
        let list = list();
        let reads_for = |listed: &[Listed]| {
            host_repositories(
                &Reads {
                    list: Some(&list),
                    listed,
                    reach: &[None],
                    found: &[],
                    projects_here: &[],
                    now: Timestamp::UNIX_EPOCH,
                },
                "",
                &[],
            )
        };
        assert!(reads_for(&[Listed::default()]).repositories.is_none());
        let failed = reads_for(&[Listed {
            data: None,
            failed: true,
        }]);
        assert_eq!(failed.failed, [Service::Github]);
        assert_eq!(failed.repositories, Some(vec![]));
    }
}
