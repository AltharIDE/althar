//! What a project's header says, worked out from what the window read: what the project is made of (each repository with
//! its host's mark, as the runtime read its remote, and the tracker its tasks name, where they name one), and its rules
//! in a line.

use std::borrow::Borrow;
use std::fmt;
use std::rc::Rc;

use althar_contract::{
    BoardTask, CardIssue, ConnectionList, ConnectionSummary, ConnectionSummaryState,
    CoordinatorSnapshotHost, HeardConnectionSummary, HeardProductOption, Product, ProductOption,
    ProjectRepository, ProjectTracker, RepositoryHost,
};
use althar_words::{types::AppProjectsFront, words};
use indexmap::IndexMap;

use crate::features::board::lanes::{Lanes, Task};
use crate::shared::repositories::remotes::parse_url;
use crate::shared::words::{Brand, product_brand, product_name};

pub fn text() -> &'static AppProjectsFront {
    &words().app.projects.front
}

/// The tracker its tasks name, by the key their issues share, else by its name: KES issues, Trello cards, ClickUp tasks.
pub fn issues_text(tracker: &Tracker) -> String {
    text().issues(
        tracker
            .key
            .as_deref()
            .unwrap_or_else(|| product_name(tracker.product)),
        tracker.product.as_str(),
    )
}

/// The code host or tracker a project is on, as its coordinator's thread says.
pub type Host = CoordinatorSnapshotHost;

/// An address's host name, lower case; none for one that isn't an address.
pub fn host_name_of(url: Option<&str>) -> Option<String> {
    Some(parse_url(url?)?.host)
}

/// A tracker a project's tasks name, where it is, and one key their issues share (KES of KES-231).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tracker {
    pub product: Product,
    /// The host its issues are on: linear.app, a company's own Jira.
    pub at: Option<String>,
    /// None where its issues share none: a Trello card's key is its own.
    pub key: Option<String>,
    /// Its space on the web (the Linear team, the Jira project), worked out from an issue's link; none where that isn't
    /// one to build on.
    pub url: Option<String>,
    /// The connections its issues are read and moved through, the one most of them use first: Althar's standing there is
    /// theirs.
    pub connections: Vec<String>,
    /// Whether it is the one the project is bound to: where its drafts go.
    pub bound: bool,
}

/// What tells a tracker from the rest: its server, its workspace there (in its link), its team's key, and whether it is
/// the bound one. Trello's bound board and the cards learned from its issues share the first three (a card names no
/// board), so the bound one is told apart by that.
pub fn tracker_id_of(tracker: &Tracker) -> String {
    format!(
        "{}:{}:{}:{}{}",
        tracker.product,
        tracker.at.as_deref().unwrap_or(""),
        tracker.url.as_deref().unwrap_or(""),
        tracker.key.as_deref().unwrap_or(""),
        if tracker.bound { ":bound" } else { "" }
    )
}

/// A key's space on the web, from the link of one of its issues: linear.app/acme/team/KES, acme.atlassian.net/browse/KES.
pub fn tracker_url_of(product: Product, key: Option<&str>, issue_url: &str) -> Option<String> {
    let url = parse_url(issue_url)?;
    if url.scheme != "https" && url.scheme != "http" {
        return None;
    }
    let origin = url.origin();
    let Some(key) = key else {
        return Some(origin);
    };
    match product {
        Product::Linear => {
            let workspace = url.path.split('/').find(|part| !part.is_empty())?;
            Some(format!("{origin}/{workspace}/team/{key}"))
        }
        Product::JiraCloud | Product::JiraDc => Some(format!("{origin}/browse/{key}")),
        _ => Some(origin),
    }
}

fn products_of(list: Option<&ConnectionList>) -> impl Iterator<Item = &ProductOption> {
    list.into_iter()
        .flat_map(|list| &list.products)
        .filter_map(|option| match option {
            HeardProductOption::ProductOption(option) => Some(option),
            _ => None,
        })
}

fn connections_of(list: Option<&ConnectionList>) -> impl Iterator<Item = &ConnectionSummary> {
    list.into_iter()
        .flat_map(|list| &list.connections)
        .filter_map(|connection| match connection {
            HeardConnectionSummary::ConnectionSummary(connection) => Some(connection),
            _ => None,
        })
}

/// The workspace an issue is in, where its product has them: its connection's, else the first part of its link's path, as
/// Linear's.
fn workspace_of(issue: &CardIssue, list: Option<&ConnectionList>) -> String {
    let has = products_of(list)
        .find(|product| product.product == issue.product)
        .and_then(|product| product.workspaces)
        == Some(true);
    if !has {
        return String::new();
    }
    let named = connections_of(list)
        .find(|each| Some(&each.id) == issue.connection_id.as_ref())
        .and_then(|connection| connection.workspace.as_ref())
        .map(|workspace| workspace.key.clone());
    if let Some(named) = named {
        return named;
    }
    parse_url(&issue.url)
        .and_then(|url| url.path.split('/').nth(1).map(str::to_owned))
        .unwrap_or_default()
}

/// The team key an issue's key starts with (`KES` of `KES-231`), where it has one.
fn issue_key_of(key: &str) -> Option<&str> {
    let (team, number) = key.split_once('-')?;
    let mut chars = team.chars();
    let valid = chars.next().is_some_and(|c| c.is_ascii_uppercase())
        && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
    (valid && !number.is_empty() && number.chars().all(|c| c.is_ascii_digit())).then_some(team)
}

struct Counted {
    product: Product,
    at: Option<String>,
    key: Option<String>,
    url: Option<String>,
    n: usize,
    through: IndexMap<String, usize>,
}

/// The trackers a project's tasks name, the one most of them name first: one a key their issues share, else one a tracker
/// whose issues share none, as Trello's cards; each with the connections its issues are read through.
pub fn trackers_of<T: Borrow<BoardTask>>(
    tasks: &[T],
    list: Option<&ConnectionList>,
) -> Vec<Tracker> {
    let trackers: Vec<Product> = products_of(list)
        .filter(|product| product.tracker && !product.host)
        .map(|product| product.product)
        .collect();
    let mut counted: IndexMap<String, Counted> = IndexMap::new();
    // Each issue a task came from, on whichever tracker.
    for issue in tasks.iter().flat_map(|task| {
        let task: &BoardTask = task.borrow();
        match (&task.from_issues, &task.issue) {
            (Some(issues), _) => issues.iter().collect::<Vec<_>>(),
            (None, Some(issue)) => vec![issue],
            (None, None) => Vec::new(),
        }
    }) {
        if !trackers.contains(&issue.product) {
            continue;
        }
        let key = issue_key_of(&issue.key);
        let at = host_name_of(Some(&issue.url));
        // Another workspace on the same server is another tracker, though a team there shares the key.
        let workspace = workspace_of(issue, list);
        let id = format!(
            "{}:{}:{}:{}",
            issue.product,
            at.as_deref().unwrap_or(""),
            workspace,
            key.unwrap_or("")
        );
        let entry = counted.entry(id).or_insert_with(|| Counted {
            product: issue.product,
            at,
            key: key.map(str::to_owned),
            url: None,
            n: 0,
            through: IndexMap::new(),
        });
        if entry.url.is_none() {
            entry.url = tracker_url_of(issue.product, key, &issue.url);
        }
        entry.n += 1;
        if let Some(connection) = &issue.connection_id {
            *entry.through.entry(connection.clone()).or_insert(0) += 1;
        }
    }
    let mut counted: Vec<Counted> = counted.into_values().collect();
    counted.sort_by_key(|counted| std::cmp::Reverse(counted.n));
    counted
        .into_iter()
        .map(|counted| {
            let mut through: Vec<(String, usize)> = counted.through.into_iter().collect();
            through.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
            Tracker {
                product: counted.product,
                at: counted.at,
                key: counted.key,
                url: counted.url,
                connections: through
                    .into_iter()
                    .map(|(connection, _)| connection)
                    .collect(),
                bound: false,
            }
        })
        .collect()
}

/// The account Althar is connected as on a product there, if it is: a connection to another server of the same product
/// doesn't count.
pub fn connected_as(
    list: Option<&ConnectionList>,
    product: Product,
    at: Option<&str>,
) -> Option<String> {
    connections_of(list)
        .find(|connection| {
            connection.product == product
                && connection.state == ConnectionSummaryState::Ready
                && (at.is_none() || host_name_of(Some(&connection.web_url)).as_deref() == at)
        })
        .map(|connection| connection.account.login.clone())
}

/// Every task on the board, in its lanes' order.
pub fn tasks_of(lanes: &Lanes) -> Vec<Task> {
    [
        &lanes.next,
        &lanes.running,
        &lanes.stopped,
        &lanes.ready,
        &lanes.settled,
    ]
    .into_iter()
    .flatten()
    .cloned()
    .collect()
}

/// How many trackers show by name; the rest are counted.
pub const TRACKERS_SHOWN: usize = 3;

/// A repository of a project as its header reads it: its id and name, and where its work goes.
#[derive(Clone, Debug, PartialEq)]
pub struct RepositoryPart {
    pub id: String,
    pub name: String,
    pub host: Option<RepositoryHost>,
}

impl From<&ProjectRepository> for RepositoryPart {
    fn from(repository: &ProjectRepository) -> RepositoryPart {
        RepositoryPart {
            id: repository.id.clone(),
            name: repository.name.clone(),
            host: repository.host.clone(),
        }
    }
}

/// A part of the project's header: a repository or a tracker, with its host's mark, and where it opens.
#[derive(Clone)]
pub struct ProjectPart {
    pub id: String,
    pub name: String,
    pub brand: Option<Brand>,
    pub open_label: Option<String>,
    pub on_open: Option<Rc<dyn Fn()>>,
}

impl fmt::Debug for ProjectPart {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ProjectPart")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("brand", &self.brand)
            .field("open_label", &self.open_label)
            .field("on_open", &self.on_open.is_some())
            .finish()
    }
}

/// What opening a part says, and does.
type Opening = (Option<String>, Option<Rc<dyn Fn()>>);

/// What `parts_of` reads.
pub struct PartsInput<'a> {
    /// Its repositories as read, each with where its work goes; none until they are.
    pub repositories: Option<&'a [RepositoryPart]>,
    /// Its repositories by name, as the projects are listed: until they are read, each is on the project's host.
    pub names: &'a [String],
    pub host: Option<&'a Host>,
    pub trackers: &'a [Tracker],
    /// Opens an address in the person's browser.
    pub open: Rc<dyn Fn(&str)>,
}

/// What the project is made of: its repositories, each with its host's mark, then the trackers its tasks name.
pub fn parts_of(input: PartsInput<'_>) -> Vec<ProjectPart> {
    let opening = |product: Option<Product>, url: Option<&str>| -> Opening {
        match (product, url) {
            (Some(product), Some(url)) if has_web_scheme(url) => {
                let open = Rc::clone(&input.open);
                let url = url.to_owned();
                (
                    Some(text().open_on(product_name(product))),
                    Some(Rc::new(move || open(&url))),
                )
            }
            _ => (None, None),
        }
    };
    // The header names a tracker once: a learned one that reads the same as the bound (Trello's cards, whose board they
    // don't name) folds into it.
    let named: Vec<&Tracker> = input
        .trackers
        .iter()
        .filter(|tracker| {
            tracker.bound
                || !input.trackers.iter().any(|each| {
                    each.bound
                        && each.product == tracker.product
                        && each.url == tracker.url
                        && each.key == tracker.key
                })
        })
        .collect();
    let shown = &named[..named.len().min(TRACKERS_SHOWN)];
    let more = named.len() - shown.len();
    let mut parts: Vec<ProjectPart> = match input.repositories {
        None => input
            .names
            .iter()
            .map(|name| ProjectPart {
                id: name.clone(),
                name: name.clone(),
                brand: input.host.map(|host| product_brand(host.product)),
                open_label: None,
                on_open: None,
            })
            .collect(),
        Some(repositories) => repositories
            .iter()
            .map(|repository| {
                let product = repository.host.as_ref().and_then(|host| host.product);
                // From its remote, so a host Althar isn't connected to opens too.
                let (open_label, on_open) = opening(
                    product,
                    repository
                        .host
                        .as_ref()
                        .and_then(|host| host.url.as_deref()),
                );
                ProjectPart {
                    id: repository.id.clone(),
                    name: repository.name.clone(),
                    brand: product.map(product_brand),
                    open_label,
                    on_open,
                }
            })
            .collect(),
    };
    for tracker in shown {
        let (open_label, on_open) = opening(Some(tracker.product), tracker.url.as_deref());
        parts.push(ProjectPart {
            id: format!("tracker:{}", tracker_id_of(tracker)),
            name: issues_text(tracker),
            brand: Some(product_brand(tracker.product)),
            open_label,
            on_open,
        });
    }
    if more > 0 {
        parts.push(ProjectPart {
            id: "tracker:more".to_owned(),
            name: text().more_trackers(more as f64),
            brand: None,
            open_label: None,
            on_open: None,
        });
    }
    parts
}

/// Whether an address starts `http://` or `https://`, in any case.
fn has_web_scheme(url: &str) -> bool {
    let lower = |len: usize| url.get(..len).map(str::to_ascii_lowercase);
    lower(7).as_deref() == Some("http://") || lower(8).as_deref() == Some("https://")
}

/// A tracker's page on the web: its server's, or the workspace's on it where the connection reaches one.
fn space_of(web_url: Option<&str>, workspace: Option<&str>) -> Option<String> {
    let origin = tracker_url_of(Product::Trello, None, web_url?);
    match (origin, workspace) {
        (Some(origin), Some(workspace)) => Some(format!("{origin}/{workspace}")),
        (origin, _) => origin,
    }
}

/// The trackers a project is on, as the person sees them: the one it is bound to first, by hand or learned, then those its
/// tasks' issues are on that differ. The binding is the learned tracker on its connection, when its issues are on one;
/// otherwise a tracker of its own, from its connection (or, disconnected since, the one it was bound to, which Althar can't
/// reach).
///
/// `container_key`: the key of the team the binding files to, where it is read: a team's name alone can't be matched to
/// the key its issues carry.
pub fn trackers_with_binding(
    learned: &[Tracker],
    binding: Option<&ProjectTracker>,
    list: Option<&ConnectionList>,
    container_key: Option<&str>,
) -> Vec<Tracker> {
    let Some(binding) = binding else {
        return learned.to_vec();
    };
    let connection = connections_of(list).find(|each| each.id == binding.connection_id);
    let gone = binding.gone.as_ref().and_then(Option::as_ref);
    let Some(product) = connection.map(|connection| connection.product).or_else(|| {
        gone.and_then(|gone| {
            Product::ALL
                .iter()
                .copied()
                .find(|product| product.as_str() == gone.product)
        })
    }) else {
        return learned.to_vec();
    };
    let web_url = connection
        .map(|connection| connection.web_url.as_str())
        .or_else(|| gone.map(|gone| gone.web_url.as_str()));
    let at = host_name_of(web_url);
    let space = space_of(
        web_url,
        connection
            .and_then(|connection| connection.workspace.as_ref())
            .map(|workspace| workspace.key.as_str()),
    );
    // The same only where it is the same workspace and a team is bound, that team: another team's issues on the same
    // connection are another tracker.
    let same_space = |tracker: &Tracker| {
        tracker.connections.contains(&binding.connection_id)
            || (tracker.product == product
                && tracker.at == at
                && space.as_ref().is_some_and(|space| {
                    tracker
                        .url
                        .as_deref()
                        .unwrap_or("")
                        .starts_with(&format!("{space}/"))
                }))
    };
    // Only issues on the bound team's key are it. Bound to a workspace alone, no team is: its drafts' team is chosen with
    // each, so none learned is the destination. Issues with no key (Trello's cards), or while the key can't be read
    // (pending, failed, or signed out), can't be told to be on it either.
    let same_team = |tracker: &Tracker| {
        binding.container.is_some()
            && container_key.is_some()
            && tracker.key.as_deref() == container_key
    };
    let matched = learned
        .iter()
        .position(|tracker| same_space(tracker) && same_team(tracker));
    // Its standing is the bound connection's alone, whatever else its issues were read through.
    let first = match matched {
        Some(at) => Tracker {
            connections: vec![binding.connection_id.clone()],
            bound: true,
            ..learned[at].clone()
        },
        None => Tracker {
            product,
            at,
            key: None,
            url: space,
            connections: vec![binding.connection_id.clone()],
            bound: true,
        },
    };
    std::iter::once(first)
        .chain(
            learned
                .iter()
                .enumerate()
                .filter(|(at, _)| Some(*at) != matched)
                .map(|(_, tracker)| tracker.clone()),
        )
        .collect()
}
