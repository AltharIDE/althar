//! A new project's card, in its empty conversation, for what its tasks will need later and nothing connects yet (the kit's
//! FirstConnections; the renderer's `features/project/FirstConnectionsView.tsx`): the code host its repositories' remotes
//! name, or every host where they name none, and a tracker. Connecting one opens its walk in the card. Each project's Not
//! now is kept on this computer (`althar.firstConnections`, `hidden_cards`), and the card goes once the conversation has
//! begun. Where its host is connected, the card asks what that sign-in can do there as the project is added, and where it
//! may not push to the project's repositories, says so, with Connect again in place: found here, not on a task's last
//! step.
//!
//! What the card offers and what it says of pushing are here. The view (`FirstConnectionsView`, `Walk`) and its model
//! (`useQueries` of each connection's check, `useConnect`, the hidden card's subscription, the open walk) are the view
//! model's and the view's.

use althar_contract::{
    AccessLineRepositoryState, AccessNeed, AccessReason, ConnectPlace, ConnectionCheck,
    ConnectionList, ConnectionSummary, HeardConnectPlace, HeardConnectionSummary,
    HeardProductOption, Product, Service,
};
use althar_words::{types::AppProjectsFirstConnections, words};
use indexmap::IndexMap;

use crate::shared::words::Brand;

fn text() -> &'static AppProjectsFirstConnections {
    &words().app.projects.first_connections
}

/// The services, in the order they are offered (`features/connections/ways.ts`' `SERVICES`).
// features/connections/ways.ts once ported.
const SERVICES: [Service; 7] = [
    Service::Github,
    Service::Gitlab,
    Service::Bitbucket,
    Service::Linear,
    Service::Jira,
    Service::Trello,
    Service::Clickup,
];

/// A service's name (`serviceName`).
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

/// A service's mark (`serviceBrand`).
// features/connections/ways.ts once ported.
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

/// It hosts code, rather than tracking issues (`hostsCode`).
// features/connections/ways.ts once ported.
fn hosts_code(service: Service) -> bool {
    matches!(
        service,
        Service::Github | Service::Gitlab | Service::Bitbucket
    )
}

/// The service a product is an edition of, as the list says (`serviceOf`).
// features/connections/ways.ts once ported.
fn service_of(products: &[HeardProductOption], product: Product) -> Option<Service> {
    products.iter().find_map(|option| match option {
        HeardProductOption::ProductOption(option) if option.product == product => {
            Some(option.service)
        }
        _ => None,
    })
}

/// A service the card offers to connect.
// kit: setup/FirstConnectionsService once the kit is the model's to name
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FirstConnectionsService {
    pub id: Service,
    pub name: &'static str,
    pub brand: Brand,
}

fn option(service: Service) -> FirstConnectionsService {
    FirstConnectionsService {
        id: service,
        name: service_name(service),
        brand: service_brand(service),
    }
}

/// The code host a project's remote names, where the sign-in isn't this workspace's yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostOffer {
    pub service: FirstConnectionsService,
    /// The first repository there.
    pub at: Option<String>,
}

/// What the card offers a project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FirstConnections {
    pub host: Option<HostOffer>,
    pub hosts: Vec<FirstConnectionsService>,
    pub trackers: Vec<FirstConnectionsService>,
}

/// What this window may connect: on another computer's home, what the home lets it connect from here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct May {
    pub hosts: bool,
    pub trackers: bool,
}

impl Default for May {
    fn default() -> May {
        May {
            hosts: true,
            trackers: true,
        }
    }
}

fn connections_of(list: &ConnectionList) -> impl Iterator<Item = &ConnectionSummary> {
    list.connections
        .iter()
        .filter_map(|connection| match connection {
            HeardConnectionSummary::ConnectionSummary(connection) => Some(connection),
            _ => None,
        })
}

fn places_of(list: &ConnectionList) -> impl Iterator<Item = &ConnectPlace> {
    list.places.iter().filter_map(|place| match place {
        HeardConnectPlace::ConnectPlace(place) => Some(place),
        _ => None,
    })
}

/// What the card offers a project, from the connections: where its code is and isn't connected, the hosts where it names
/// none, and the trackers while none is connected; only what this window may connect (`may`): on another computer's home,
/// what the home lets it connect from here.
pub fn first_connections_of(list: &ConnectionList, project: &str, may: May) -> FirstConnections {
    let offered: Vec<Service> = SERVICES
        .into_iter()
        .filter(|service| {
            list.products.iter().any(|product| {
                matches!(product, HeardProductOption::ProductOption(product) if product.service == *service)
            })
        })
        .collect();
    let connected: Vec<Service> = connections_of(list)
        .filter_map(|connection| service_of(&list.products, connection.product))
        .collect();
    let place = places_of(list).find(|one| one.project == project);
    let home = place.and_then(|place| service_of(&list.products, place.product));
    let workspace_connected = place.is_some_and(|place| {
        connections_of(list).any(|one| one.product == place.product && one.web_url == place.web_url)
    });
    let any_host = connected.iter().any(|service| hosts_code(*service));
    FirstConnections {
        host: match (may.hosts, home, workspace_connected) {
            (true, Some(home), false) => Some(HostOffer {
                service: option(home),
                at: place.and_then(|place| place.repositories.first().cloned()),
            }),
            _ => None,
        },
        hosts: if may.hosts && home.is_none() && !any_host {
            offered
                .iter()
                .copied()
                .filter(|service| hosts_code(*service))
                .map(option)
                .collect()
        } else {
            Vec::new()
        },
        trackers: if !may.trackers || connected.iter().any(|service| !hosts_code(*service)) {
            Vec::new()
        } else {
            offered
                .iter()
                .copied()
                .filter(|service| !hosts_code(*service))
                .map(option)
                .collect()
        },
    }
}

/// A connection that reaches a project's code, with the repositories there.
#[derive(Clone, Debug, PartialEq)]
pub struct CodeConnection<'a> {
    pub connection: &'a ConnectionSummary,
    pub place: &'a ConnectPlace,
    pub service: Service,
}

/// The connections that reach a project's code, one for each host its repositories are on, with the repositories there:
/// what each one's check is asked of.
pub fn code_connections_of<'a>(list: &'a ConnectionList, project: &str) -> Vec<CodeConnection<'a>> {
    places_of(list)
        .filter(|place| place.project == project)
        .filter_map(|place| {
            let connection = connections_of(list)
                .find(|one| one.product == place.product && one.web_url == place.web_url)?;
            let service = service_of(&list.products, connection.product)?;
            Some(CodeConnection {
                connection,
                place,
                service,
            })
        })
        .collect()
}

/// Why a sign-in may not push, in a line with what puts it right.
fn cant_push_why(reason: Option<&AccessReason>, service: &str, login: &str) -> String {
    match reason {
        Some(AccessReason::NoPush(reason)) => {
            if reason.url.is_none() {
                text().app_may_not_push(service)
            } else {
                text().no_push(service, login)
            }
        }
        Some(AccessReason::Scope(reason)) => text().scope(&reason.scope),
        Some(AccessReason::Role(_)) => text().role(login),
        _ => text().refused(service),
    }
}

/// A refusal's reason, as one remedy: those with the same remedy are said together.
fn remedy_of(reason: Option<&AccessReason>) -> String {
    match reason {
        None => "none".to_owned(),
        Some(AccessReason::Scope(reason)) => format!("scope {}", reason.scope),
        Some(AccessReason::NoPush(reason)) => {
            format!("no_push {}", reason.url.as_deref().unwrap_or(""))
        }
        Some(AccessReason::Refused(_)) => "refused".to_owned(),
        Some(AccessReason::Permission(_)) => "permission".to_owned(),
        Some(AccessReason::Role(_)) => "role".to_owned(),
        Some(AccessReason::Unseen(_)) => "unseen".to_owned(),
        Some(AccessReason::NotInstalled(_)) => "not_installed".to_owned(),
        Some(AccessReason::Restricted(_)) => "restricted".to_owned(),
        Some(AccessReason::Sso(_)) => "sso".to_owned(),
        Some(AccessReason::NoCheckRuns(_)) => "no_check_runs".to_owned(),
        Some(AccessReason::Unreadable(_)) => "unreadable".to_owned(),
        Some(AccessReason::Failed(_)) => "failed".to_owned(),
    }
}

/// Repositories a sign-in may not push to, said together for one reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CantPush {
    pub names: Vec<String>,
    pub why: String,
}

/// What a connection's check says of pushing to the project's repositories there: those its sign-in may not push to, by
/// remedy, each with why and what puts it right; empty where it may, or the check doesn't say. Only repositories with the
/// same reason share a line, so a remedy is never given for a repository it doesn't fit; another project's refusals are
/// never this one's, and without each repository's own outcome, only a reason that names its repositories, or one about
/// the whole token, is said.
pub fn cant_push_of(
    check: &ConnectionCheck,
    repositories: &[String],
    service: &str,
    login: &str,
) -> Vec<CantPush> {
    let Some(push) = check
        .lines
        .iter()
        .find(|line| line.need == AccessNeed::Push)
    else {
        return Vec::new();
    };
    let mine = |path: &str| {
        repositories
            .iter()
            .any(|one| one.to_lowercase() == path.to_lowercase())
    };
    let refused: Vec<(String, Option<AccessReason>)> = match &push.repositories {
        Some(each) => each
            .iter()
            .filter(|one| one.state == AccessLineRepositoryState::No && mine(&one.path))
            .map(|one| (one.path.clone(), one.reason.clone()))
            .collect(),
        None if push.state != AccessLineRepositoryState::No => Vec::new(),
        None => match &push.reason {
            Some(AccessReason::NoPush(reason)) => reason
                .names
                .iter()
                .filter(|path| mine(path))
                .map(|path| (path.clone(), push.reason.clone()))
                .collect(),
            Some(AccessReason::Scope(_)) => repositories
                .iter()
                .map(|path| (path.clone(), push.reason.clone()))
                .collect(),
            _ => Vec::new(),
        },
    };
    // Named as the project names them.
    let named = |path: &str| {
        repositories
            .iter()
            .find(|one| one.to_lowercase() == path.to_lowercase())
            .cloned()
            .unwrap_or_else(|| path.to_owned())
    };
    let mut groups: IndexMap<String, (Vec<String>, Option<AccessReason>)> = IndexMap::new();
    for (path, reason) in refused {
        let group = groups
            .entry(remedy_of(reason.as_ref()))
            .or_insert_with(|| (Vec::new(), reason));
        group.0.push(named(&path));
    }
    groups
        .into_values()
        .map(|(names, reason)| CantPush {
            names,
            why: cant_push_why(reason.as_ref(), service, login),
        })
        .collect()
}
