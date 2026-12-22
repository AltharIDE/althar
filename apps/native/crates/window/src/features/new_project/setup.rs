//! The setup a new project's page shows beside its name (the renderer's `features/newProject/useSetup.ts`), worked out
//! from its draft and what Althar is connected to: the three ways its code comes in, your repositories on the code hosts
//! connected, where its code lives and where its issues go, each with a choice made already that fits what else is
//! chosen, and what Create will do, said in a line.
//!
//! [`choices`] says what is chosen, and so what is to be read of the hosts and the trackers; [`setup`] what the page shows
//! once it is. On this computer's workspace, which does every call here: a workspace elsewhere's own rules (a host
//! connected there only where it may be, its folders those it found) come with new projects there.

use althar_contract::{
    ConnectionList, ConnectionSummary, ConnectionSummaryState, Product, ProjectTracker,
    ProjectTrackerContainer, RepositoryOwner, Service, TrackerContainer,
};
use althar_words::types::Doing;
use althar_words::words;

use super::draft::{
    Draft, DraftHome, DraftIssues, DraftPlan, FolderGit, Named, Publish, StepState, Way, back_of,
    repository_folder,
};
use crate::features::connections::ways::{service_brand, service_name};
use crate::shared::repositories::host_repositories::{
    HostRepositories, SetupHost, service_of_product, thing_of,
};
use crate::shared::repositories::projects_here::connections_of;
use crate::shared::repositories::remotes::{changes_on, hostname_of, remote_of};
use crate::shared::words::{Brand, product_brand};

/// The trackers a project's issues can go to, beside its code host's own.
const TRACKERS: [Service; 4] = [
    Service::Linear,
    Service::Jira,
    Service::Trello,
    Service::Clickup,
];

/// A code host's own issues, where Althar takes them: GitHub's and GitLab's. Bitbucket's are rarely where a team keeps
/// them.
fn issues_of(product: Product) -> Option<&'static str> {
    let t = &words().app.projects.setup;
    match product {
        Product::Github => Some(t.github_issues),
        Product::Gitlab => Some(t.gitlab_issues),
        _ => None,
    }
}

/// The trackers connected and ready.
fn trackers_of(list: Option<&ConnectionList>) -> Vec<ConnectionSummary> {
    connections_of(list)
        .filter(|connection| {
            connection.state == ConnectionSummaryState::Ready
                && TRACKERS.contains(&service_of_product(connection.product))
        })
        .cloned()
        .collect()
}

/// "GitHub", or "GitHub (git.acme.com)" where there's more than one connection to it.
fn name_of(connection: &ConnectionSummary, all: &[ConnectionSummary]) -> String {
    let service = service_of_product(connection.product);
    let same = all
        .iter()
        .filter(|other| service_of_product(other.product) == service)
        .count();
    let host = hostname_of(&connection.web_url);
    if same < 2 || host.is_empty() {
        connection.name.clone()
    } else {
        format!("{} ({host})", connection.name)
    }
}

/// The way on show: the person's; else folders chosen, or being read, start it on A folder; otherwise Clone.
pub fn way_of(draft: &Draft) -> Way {
    draft.way.unwrap_or_else(|| {
        if !draft.reading.is_empty() || draft.brought(Way::Folder).next().is_some() {
            Way::Folder
        } else {
            Way::Clone
        }
    })
}

/// The words a project's name is known by, to find repositories named like it: northwind, in Northwind Ops.
pub fn words_of(name: &str) -> Vec<String> {
    name.to_lowercase()
        .split(|letter: char| !(letter.is_ascii_lowercase() || letter.is_ascii_digit()))
        .filter(|word| word.len() >= 3)
        .map(str::to_owned)
        .collect()
}

/// The code host its code is on, once chosen.
#[derive(Clone, Debug, PartialEq)]
struct CodeOn {
    product: Option<Product>,
    connection_id: Option<String>,
    /// As the host names it; none for one put on it, which its owner and name say.
    at: Option<String>,
}

/// What this window may do for a new project on its workspace: an older one on another computer lets it do less.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct May {
    /// Put a repository on a code host.
    pub publishes: bool,
    /// Give a project a tracker.
    pub tracks: bool,
    /// Connect a code host the workspace isn't connected to.
    pub connects: bool,
    /// The workspace is another computer's: no tracker is offered to connect for it.
    pub elsewhere: bool,
}

/// What is chosen, each part with a choice that fits where the person has made none.
#[derive(Clone, Debug, PartialEq)]
pub struct Choices {
    pub way: Way,
    /// The project removed from Althar the folders chosen were, which Create brings back as it was; nothing of where its
    /// code lives or its issues is chosen for it.
    pub back: Option<Named>,
    /// Its code is one repository only on this computer, which can be put on a host.
    pub local: bool,
    /// The host it is put on; none where it stays here.
    pub home: Option<String>,
    pub issues: DraftIssues,
    code: Option<CodeOn>,
    trackers: Vec<ConnectionSummary>,
    may: May,
}

impl Choices {
    /// The connection whose owners are to be read: where the repository can go.
    pub fn owners_of(&self) -> Option<&str> {
        self.home.as_deref().filter(|_| self.local)
    }

    /// The tracker whose containers are to be read: where on it issues go.
    pub fn containers_of(&self) -> Option<&str> {
        match &self.issues {
            DraftIssues::Tracker { connection_id, .. } if self.back.is_none() => {
                Some(connection_id)
            }
            _ => None,
        }
    }
}

pub fn choices(
    draft: &Draft,
    list: Option<&ConnectionList>,
    code_hosts: &[ConnectionSummary],
    may: May,
) -> Choices {
    let trackers = trackers_of(list.filter(|_| may.tracks));
    // The hosts it can be put on.
    let homes = if may.publishes { code_hosts } else { &[] };
    let way = way_of(draft);
    // The folders the way chosen brings: those it cloned or made, or those chosen.
    let mine: Vec<_> = draft.brought(way).collect();
    let back = (way == Way::Folder).then(|| back_of(draft)).flatten();
    let local = back.is_none()
        && match way {
            Way::New => draft.fresh.is_some() || mine.iter().any(|folder| folder.remote.is_none()),
            Way::Folder => matches!(mine.as_slice(), [only] if only.remote.is_none()),
            Way::Clone => false,
        };
    let first_host = || homes.first().map(|one| one.id.clone());
    let home = match &draft.home {
        Some(DraftHome::Here) => None,
        Some(DraftHome::Host { connection_id, .. })
            if homes.iter().any(|one| one.id == *connection_id) =>
        {
            Some(connection_id.clone())
        }
        _ => first_host(),
    };
    let code = if way == Way::Clone {
        // Several cloned: the first chosen's host, for its issues.
        draft.clones.first().map(|clone| CodeOn {
            product: clone.product,
            connection_id: match &clone.from {
                crate::shared::repositories::projects_here::CloneFrom::Connection {
                    connection_id,
                    ..
                } => Some(connection_id.clone()),
                _ => None,
            },
            at: Some(clone.remote.clone()),
        })
    } else if local {
        code_hosts
            .iter()
            .find(|one| Some(&one.id) == home.as_ref())
            .map(|one| CodeOn {
                product: Some(one.product),
                connection_id: Some(one.id.clone()),
                at: None,
            })
    } else if let [only] = mine.as_slice() {
        only.remote.as_deref().and_then(remote_of).map(|remote| {
            let on = code_hosts
                .iter()
                .find(|one| hostname_of(&one.web_url) == remote.host);
            CodeOn {
                product: on.map(|one| one.product),
                connection_id: on.map(|one| one.id.clone()),
                at: Some(remote.path),
            }
        })
    } else {
        None
    };
    let host_issues = code.as_ref().filter(|_| may.tracks).is_some_and(|code| {
        code.connection_id.is_some() && code.product.is_some_and(|one| issues_of(one).is_some())
    });
    let issues = match &draft.issues {
        Some(kept @ DraftIssues::Tracker { connection_id, .. })
            if trackers.iter().any(|one| one.id == *connection_id) =>
        {
            kept.clone()
        }
        Some(DraftIssues::Host) if host_issues => DraftIssues::Host,
        Some(DraftIssues::None) => DraftIssues::None,
        // What fits: the tracker connected, else a clone's own issues, else none yet.
        _ => match trackers.first() {
            Some(first) => DraftIssues::Tracker {
                connection_id: first.id.clone(),
                container: None,
            },
            None if way == Way::Clone && host_issues => DraftIssues::Host,
            None => DraftIssues::None,
        },
    };
    Choices {
        way,
        back,
        local,
        home,
        issues,
        code,
        trackers,
        may,
    }
}

/// A service that can be connected in place, where its choice is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Away {
    pub service: Service,
    pub name: String,
    pub brand: Brand,
    /// What the host calls a repository; empty for a tracker.
    pub thing: String,
}

/// A host the repository can be put on, or a tracker its issues can go to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connected {
    pub id: String,
    pub name: String,
    pub brand: Brand,
    pub thing: String,
}

/// Where a repository only here can be put, and where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct HomePicks {
    /// The connection chosen; none for only on this computer.
    pub chosen: Option<String>,
    pub connected: Vec<Connected>,
    pub away: Vec<Away>,
    /// None while they are read.
    pub owners: Option<Vec<RepositoryOwner>>,
    /// Where it can go couldn't be read: said at its name, with a way to read it again.
    pub owners_failed: bool,
    pub owner: Option<RepositoryOwner>,
    pub name: String,
    pub private: bool,
}

/// Where its code lives: picked, for a repository only here; fixed, for a clone or one on a host already; nothing, for
/// several.
#[derive(Clone, Debug, PartialEq)]
pub enum Home {
    None,
    Fixed { brand: Option<Brand>, said: String },
    Picks(Box<HomePicks>),
}

/// Its code host's own issues: what they are called, and whose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostIssues {
    pub name: &'static str,
    pub brand: Brand,
    pub at: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Issues {
    pub chosen: DraftIssues,
    pub host: Option<HostIssues>,
    pub trackers: Vec<Connected>,
    /// None while they are read, and for no tracker.
    pub containers: Option<Vec<Named>>,
    pub container: Option<Named>,
    /// A tracker to connect, where none is: Linear first.
    pub away: Vec<Away>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Setup {
    pub way: Way,
    pub home: Home,
    pub issues: Issues,
    /// What Create will do, in a line; while it does it, what it is doing.
    pub foot_note: Option<String>,
    pub back: Option<Named>,
    pub plan: DraftPlan,
}

/// What was read for what is chosen.
pub struct SetupReads<'a> {
    pub hosts: &'a HostRepositories,
    pub owners: Option<&'a [RepositoryOwner]>,
    pub owners_failed: bool,
    pub containers: Option<&'a [TrackerContainer]>,
    /// This computer, as a sentence has it.
    pub here: &'a str,
}

/// How a host names the repository made there: org/name, its owner still read as an ellipsis.
pub fn at_owner(owner: Option<&RepositoryOwner>, name: &str) -> String {
    format!("{}/{name}", owner.map_or("…", |owner| &owner.id))
}

fn away_of(host: &SetupHost) -> Option<Away> {
    let service = crate::features::connections::ways::service_named(&host.id)?;
    Some(Away {
        service,
        name: host.name.clone(),
        brand: host.brand,
        thing: host.thing.clone(),
    })
}

pub fn setup(draft: &Draft, choices: &Choices, reads: &SetupReads<'_>) -> Setup {
    let t = &words().app.projects.setup;
    let code_hosts = reads.hosts.code_hosts();
    let mine: Vec<_> = draft.brought(choices.way).collect();
    let (home_owner, home_name, private) = match &draft.home {
        Some(DraftHome::Host {
            owner,
            name,
            private,
            ..
        }) => (owner.as_ref(), name.clone(), *private),
        _ => (None, None, true),
    };
    let owner = reads.owners.and_then(|owners| {
        owners
            .iter()
            .find(|one| home_owner.is_some_and(|kept| kept.id == one.id))
            .or(owners.first())
            .cloned()
    });
    let name = home_name.unwrap_or_else(|| {
        let slug = repository_folder(draft.name.trim());
        if slug.is_empty() {
            "repository".to_owned()
        } else {
            slug
        }
    });
    let code_at = choices.code.as_ref().map(|code| {
        code.at
            .clone()
            .unwrap_or_else(|| at_owner(owner.as_ref(), &name))
    });
    let containers: Option<Vec<Named>> = reads.containers.map(|all| {
        all.iter()
            .map(|one| Named {
                id: one.id.clone(),
                name: one.name.clone(),
            })
            .collect()
    });
    let container = match &choices.issues {
        DraftIssues::Tracker { container, .. } => container.clone().or_else(|| {
            containers
                .as_ref()
                .and_then(|containers| containers.first().cloned())
        }),
        _ => None,
    };
    let plan = DraftPlan {
        // A host chosen is a host to put it on, whatever is still being read: only Only on this computer keeps it here.
        publish: choices.owners_of().map(|connection_id| Publish {
            connection_id: connection_id.to_owned(),
            owner: owner.clone(),
            name: name.trim().to_owned(),
            private,
        }),
        tracker: tracker_of(choices, container.as_ref(), code_at.as_deref()),
    };
    let host_named = |id: &str| {
        code_hosts
            .iter()
            .find(|one| one.id == id)
            .map(|one| one.name.as_str())
    };

    let home = if choices.way == Way::Clone {
        fixed_for_clones(draft)
    } else if choices.local {
        Home::Picks(Box::new(HomePicks {
            chosen: choices.home.clone(),
            connected: code_hosts
                .iter()
                .filter(|_| choices.may.publishes)
                .map(|one| Connected {
                    id: one.id.clone(),
                    name: name_of(one, code_hosts),
                    brand: product_brand(one.product),
                    thing: thing_of(service_of_product(one.product)).to_owned(),
                })
                .collect(),
            away: reads
                .hosts
                .hosts
                .iter()
                .filter(|host| !host.connected && choices.may.publishes)
                .filter_map(away_of)
                .collect(),
            owners: reads.owners.map(<[_]>::to_vec),
            owners_failed: reads.owners_failed,
            owner: owner.clone(),
            name: name.clone(),
            private,
        }))
    } else if let [only] = mine.as_slice()
        && let Some(on) = &only.remote
    {
        Home::Fixed {
            brand: choices
                .code
                .as_ref()
                .and_then(|code| code.product)
                .map(product_brand),
            said: match remote_of(on) {
                None => t.at(on),
                Some(remote) => t.on_remote(&remote.host, &remote.path),
            },
        }
    } else {
        Home::None
    };

    let foot_note = match doing(draft, choices, &plan, &host_named) {
        Some(doing) => Some(doing),
        None => will_do(draft, choices, &plan, &host_named, reads.here),
    };
    let tracked = choices.code.as_ref().filter(|_| choices.may.tracks);
    let host_issues = tracked.and_then(|code| {
        let product = code.product?;
        code.connection_id.as_ref()?;
        Some(HostIssues {
            name: issues_of(product)?,
            brand: product_brand(product),
            at: code_at.clone()?,
        })
    });
    Setup {
        way: choices.way,
        home,
        issues: Issues {
            chosen: choices.issues.clone(),
            host: host_issues,
            trackers: choices
                .trackers
                .iter()
                .map(|one| Connected {
                    id: one.id.clone(),
                    name: name_of(one, &choices.trackers),
                    brand: product_brand(one.product),
                    thing: String::new(),
                })
                .collect(),
            containers,
            container,
            away: if choices.trackers.is_empty() && !choices.may.elsewhere {
                TRACKERS
                    .iter()
                    .map(|service| Away {
                        service: *service,
                        name: service_name(*service).to_owned(),
                        brand: service_brand(*service),
                        thing: String::new(),
                    })
                    .collect()
            } else {
                Vec::new()
            },
        },
        foot_note,
        back: choices.back.clone(),
        plan,
    }
}

/// Where its issues go, as the project is made with it.
fn tracker_of(
    choices: &Choices,
    container: Option<&Named>,
    code_at: Option<&str>,
) -> Option<ProjectTracker> {
    if choices.back.is_some() {
        return None;
    }
    let bound = |connection_id: &str, on: Option<Named>| ProjectTracker {
        connection_id: connection_id.to_owned(),
        container: on.map(|on| ProjectTrackerContainer {
            id: on.id,
            name: on.name,
            ..Default::default()
        }),
        ..Default::default()
    };
    match &choices.issues {
        DraftIssues::Tracker { connection_id, .. } => {
            Some(bound(connection_id, container.cloned()))
        }
        DraftIssues::Host => {
            let connection_id = choices.code.as_ref()?.connection_id.as_ref()?;
            let at = code_at?.to_owned();
            Some(bound(
                connection_id,
                Some(Named {
                    id: at.clone(),
                    name: at,
                }),
            ))
        }
        DraftIssues::None => None,
    }
}

/// Where a clone's code lives: on the host it is cloned from.
fn fixed_for_clones(draft: &Draft) -> Home {
    let t = &words().app.projects.setup;
    let Some(first) = draft.clones.first() else {
        return Home::Fixed {
            brand: None,
            said: t.on_cloned_host.to_owned(),
        };
    };
    // Several, on one host, at each of theirs; on several hosts, each at its own.
    let one_host = draft
        .clones
        .iter()
        .all(|one| one.host_name == first.host_name);
    Home::Fixed {
        brand: first.product.filter(|_| one_host).map(product_brand),
        said: if one_host {
            let remotes: Vec<&str> = draft.clones.iter().map(|one| one.remote.as_str()).collect();
            t.on_host(
                &first.host_name,
                &remotes,
                changes_on(first.product.as_ref()),
            )
        } else {
            let remotes: Vec<_> = draft
                .clones
                .iter()
                .map(|one| althar_words::types::Remote {
                    remote: &one.remote,
                    host: &one.host_name,
                })
                .collect();
            t.at_hosts(&remotes)
        },
    }
}

/// What Create is doing now, while it is.
fn doing<'a>(
    draft: &Draft,
    choices: &Choices,
    plan: &DraftPlan,
    host_named: &impl Fn(&str) -> Option<&'a str>,
) -> Option<String> {
    if !draft.creating {
        return None;
    }
    let t = &words().app.projects.setup;
    if draft.steps.source == StepState::Doing {
        // The first chosen not cloned yet is what it clones now.
        let next = draft
            .clones
            .iter()
            .find(|clone| draft.cloned(&clone.id).is_none());
        return Some(match (choices.way, next) {
            (Way::Clone, Some(next)) => t.cloning(&next.remote),
            (Way::New, _) => t.making_repository.to_owned(),
            _ if draft
                .brought(choices.way)
                .any(|folder| folder.git == FolderGit::None) =>
            {
                t.starting_git.to_owned()
            }
            _ => t.reading_folders.to_owned(),
        });
    }
    if let Some(publish) = &plan.publish {
        if draft.steps.home == StepState::Doing {
            return Some(t.publishing(
                &at_owner(publish.owner.as_ref(), &publish.name),
                host_named(&publish.connection_id),
            ));
        }
        if draft.steps.home == StepState::Idle && publish.owner.is_none() {
            return Some(t.reading_owners.to_owned());
        }
    }
    Some(match &choices.back {
        None => t.opening(draft.name.trim()),
        Some(back) => t.bringing_back(&back.name),
    })
}

/// What Create will do, said before it is pressed; none where there is nothing to do but make it.
fn will_do<'a>(
    draft: &Draft,
    choices: &Choices,
    plan: &DraftPlan,
    host_named: &impl Fn(&str) -> Option<&'a str>,
    here: &str,
) -> Option<String> {
    let t = &words().app.projects.setup;
    let simple = |kind: &'static str| Doing {
        kind,
        ..Doing::default()
    };
    let to_clone: Vec<&str> = draft
        .clones
        .iter()
        .filter(|clone| choices.way == Way::Clone && draft.cloned(&clone.id).is_none())
        .map(|clone| clone.remote.as_str())
        .collect();
    let mut things = Vec::new();
    if !to_clone.is_empty() {
        things.push(Doing {
            kind: "clones",
            remotes: Some(&to_clone),
            host: None,
        });
    }
    let folders = |git: FolderGit| {
        choices.way == Way::Folder && draft.brought(Way::Folder).any(|folder| folder.git == git)
    };
    if folders(FolderGit::None) {
        things.push(simple("startsGit"));
    }
    if folders(FolderGit::Unborn) {
        things.push(simple("firstCommit"));
    }
    if choices.way == Way::New && draft.fresh.is_some() {
        things.push(simple("newRepository"));
    }
    if let Some(publish) = &plan.publish {
        things.push(t.puts_on(host_named(&publish.connection_id)));
    }
    if things.is_empty() {
        return None;
    }
    let stays = (choices.local && plan.publish.is_none()).then_some(here);
    Some(t.create(&things, stays))
}
