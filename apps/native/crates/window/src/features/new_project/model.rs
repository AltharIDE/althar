//! A new project's view model (the renderer's `features/newProject/useNewProject.ts`, with what `useSetup.ts` reads and
//! does): the draft its tab holds, and what the page shows of it. Its folders as read, each with where its code is
//! hosted; the repositories found here, those named like the project first, each saying the project it is in already;
//! what reading the folders found: the code hosts they are on, connected as whom or not, and any in another project; and
//! its setup, what it needs read of the hosts and trackers watched as it is chosen ([`NewProjectModel::settle`]).

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;

use althar_client::Workspace;
use althar_client::reads::{Read, Watch, keys};
use althar_contract::{
    ConnectionList, ConnectionSummaryState, HostReach, HostRepository, Lane, ProjectInk,
    ProjectList, ProjectRepository, ProjectSummary, RepositoryOwner, Service, TrackerContainer,
};
use futures_lite::future::BoxedLocal;
use jiff::Timestamp;

use super::draft::{Draft, DraftFolder, DraftHome, DraftIssues, DraftPlan, Drafting, Named, Way};
use super::setup::{Choices, Setup, SetupReads, choices, setup, words_of};
use crate::features::connections::walk::{Connect, Opens};
use crate::host::{ClonePlace, FoundRepositories, FoundRepository, Hosted};
use crate::model::{Scope, State};
use crate::shared::repositories::host_repositories::{
    Found, HostRepositories, Listed, Reads, SetupLimited, host_repositories, ready_hosts,
    same_repository, service_of_product,
};
use crate::shared::repositories::projects_here::connections_of;
use crate::shared::repositories::remotes::{changes_on, code_host_of, remote_of};
use crate::shared::words::{Brand, ink_for, product_brand, workspace_name};

/// How many found repositories show before the rest are asked for.
const FIRST: usize = 4;

/// Where code is hosted: its host's name, and its mark where Althar knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeHost {
    pub name: String,
    pub brand: Option<Brand>,
}

/// A repository the project is made of, as it is named beside its mark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MadeOf {
    pub id: String,
    pub name: String,
    pub host: Option<CodeHost>,
}

/// A repository on this computer that could be added in one press.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub id: String,
    pub name: String,
    pub place: String,
    /// The project it is in already, by name: said in place of Add.
    pub project: Option<String>,
}

/// The repositories offered: those named like the project first, when there are any, and the rest behind a link.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offered {
    /// The project's name, when `first` are those named like it.
    pub like: Option<String>,
    pub first: Vec<Suggestion>,
    pub more: Vec<Suggestion>,
}

/// Something reading the folders found beyond each one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Finding {
    /// Their code is on a host Althar is connected to.
    Connected {
        id: String,
        host: CodeHost,
        /// Whose repositories they are there: northwind-co.
        owners: Vec<String>,
        account: String,
    },
    /// One is on a host Althar isn't connected to.
    Unconnected {
        id: String,
        host: CodeHost,
        service: Service,
        remote: String,
        /// What its tasks would open there, connected.
        changes: &'static str,
    },
    /// One is in another project already.
    Shared {
        id: String,
        name: String,
        project: String,
    },
}

/// Everything the page draws, as it stands.
pub struct Shown {
    pub draft: Draft,
    pub ink: ProjectInk,
    /// Which project has each ink.
    pub taken: Vec<(ProjectInk, String)>,
    pub made_of: Vec<MadeOf>,
    /// A folder is still being read: Create waits for it.
    pub reading: bool,
    /// What this computer has to add; none while it is looked for, and beside any way but folders.
    pub found: Option<Offered>,
    pub findings: Vec<Finding>,
    pub hosts: HostRepositories,
    /// Where a clone goes unless the person chooses.
    pub usual: Option<ClonePlace>,
    pub setup: Setup,
}

/// The look for repositories: under way, done, or failed, which offers none but still a folder of the person's.
enum Look {
    Looking,
    Found(FoundRepositories),
    Failed,
}

/// The reads one connection is watched by.
struct HostReads {
    id: String,
    listed: Watch<Vec<HostRepository>>,
    reach: Watch<HostReach>,
}

/// What is watched as the draft calls for it.
#[derive(Default)]
struct Watching {
    repositories: Vec<(String, Watch<Vec<ProjectRepository>>)>,
    hosts: Vec<HostReads>,
    owners: Option<(String, Watch<Vec<RepositoryOwner>>)>,
    containers: Option<(String, Watch<Vec<TrackerContainer>>)>,
    /// The usual place for a clone was asked for.
    asked_place: bool,
    /// Hosts opened to be let reach more, by service, read again once the window is back.
    widened: BTreeSet<String>,
}

pub struct NewProjectModel {
    workspace: Rc<Workspace>,
    host: Hosted,
    scope: Scope,
    drafting: Drafting,
    projects: Watch<ProjectList>,
    list: Watch<ConnectionList>,
    look: State<Look>,
    usual: State<Option<ClonePlace>>,
    watching: RefCell<Watching>,
    /// A host or tracker being connected.
    connecting: Rc<State<Option<Connecting>>>,
    /// A walk in ended where it was asked for, and focus with it: the way chosen takes it, so the keys still have the page.
    pub refocus: Rc<Cell<bool>>,
}

/// A walk in to a service, and where it shows.
#[derive(Clone)]
pub struct Connecting {
    pub walk: Rc<Connect>,
    /// Over the page, for a folder's host; else in the place it was asked for.
    pub over: bool,
}

/// A repository named like the project: by its own name, or the folder it is in, as ~/code/northwind/app is.
fn named_like(words: &[String], repository: &FoundRepository) -> bool {
    let parent = repository.place.rsplit('/').nth(1).unwrap_or("");
    let (name, parent) = (repository.name.to_lowercase(), parent.to_lowercase());
    words
        .iter()
        .any(|word| name.contains(word.as_str()) || parent.contains(word.as_str()))
}

/// A folder as the page names it: with its host's name and mark.
fn made_of(folder: &DraftFolder, list: Option<&ConnectionList>) -> MadeOf {
    let remote = folder.remote.as_deref().and_then(remote_of);
    MadeOf {
        id: folder.path.clone(),
        name: folder.name.clone(),
        host: remote.map(|remote| {
            let on = code_host_of(&remote, list);
            CodeHost {
                name: on.name,
                brand: on.product.map(product_brand),
            }
        }),
    }
}

/// What reading the folders found: for each code host they are on, whose repositories they are and as whom Althar is
/// connected there, or that it isn't; and each folder in another project already. Hosts are said once the connections are
/// read.
fn findings_of(
    folders: &[&DraftFolder],
    list: Option<&ConnectionList>,
    in_project: impl Fn(&DraftFolder) -> Option<String>,
) -> Vec<Finding> {
    let mut findings = Vec::new();
    if list.is_some() {
        let mut by_host: Vec<(String, Vec<_>)> = Vec::new();
        for remote in folders
            .iter()
            .filter_map(|folder| remote_of(folder.remote.as_deref()?))
        {
            match by_host.iter_mut().find(|(host, _)| *host == remote.host) {
                Some((_, remotes)) => remotes.push(remote),
                None => by_host.push((remote.host.clone(), vec![remote])),
            }
        }
        for (id, remotes) in by_host {
            let on = code_host_of(&remotes[0], list);
            // A host Althar has no product for is only named beside its folder.
            let Some(product) = on.product else { continue };
            let host = CodeHost {
                name: on.name,
                brand: Some(product_brand(product)),
            };
            findings.push(match on.account {
                None => Finding::Unconnected {
                    id,
                    host,
                    service: service_of_product(product),
                    remote: remotes[0].path.clone(),
                    changes: changes_on(Some(&product)),
                },
                Some(account) => {
                    let mut owners: Vec<String> = Vec::new();
                    for remote in &remotes {
                        let owner = remote.path.split('/').next().unwrap_or(&remote.path);
                        if !owners.iter().any(|one| one == owner) {
                            owners.push(owner.to_owned());
                        }
                    }
                    Finding::Connected {
                        id,
                        host,
                        owners,
                        account,
                    }
                }
            });
        }
    }
    findings.extend(folders.iter().filter_map(|folder| {
        Some(Finding::Shared {
            id: format!("in-{}", folder.path),
            name: folder.name.clone(),
            project: in_project(folder)?,
        })
    }));
    findings
}

impl NewProjectModel {
    pub fn new(workspace: Rc<Workspace>, host: Hosted, scope: &Scope) -> Rc<NewProjectModel> {
        NewProjectModel::with(workspace, host, Draft::new(), scope)
    }

    /// On a draft made already, for a test that says its id.
    pub fn with(
        workspace: Rc<Workspace>,
        host: Hosted,
        draft: Draft,
        scope: &Scope,
    ) -> Rc<NewProjectModel> {
        let told = || {
            let scope = scope.clone();
            move || scope.changed()
        };
        let look = State::new(Look::Looking, scope);
        let (looking, found) = (look.downgrade(), host.find_repositories());
        scope.detach(async move {
            let found = found.await;
            if let Some(look) = looking.upgrade() {
                look.set(found.map_or(Look::Failed, Look::Found));
            }
        });
        Rc::new(NewProjectModel {
            drafting: Drafting::new(workspace.clone(), host.clone(), draft, scope),
            projects: workspace.reads().watch(&keys::projects(), true, told()),
            list: workspace.reads().watch(&keys::connections(), true, told()),
            look,
            usual: State::new(None, scope),
            watching: RefCell::new(Watching::default()),
            connecting: Rc::new(State::new(None, scope)),
            refocus: Rc::new(Cell::new(false)),
            workspace,
            host,
            scope: scope.clone(),
        })
    }

    pub fn draft(&self) -> Draft {
        self.drafting.draft.cloned()
    }

    /// Changes the draft, but while it is being made: the page's setup is let go of then, as a form sent is.
    fn change(&self, change: impl FnOnce(&mut Draft)) {
        if !self.drafting.draft.get().creating {
            self.drafting.draft.update(change);
        }
    }

    fn projects(&self) -> Vec<ProjectSummary> {
        self.projects
            .data()
            .map(|list| list.projects.clone())
            .unwrap_or_default()
    }

    /// The ink its mark is drawn in: the person's, or what the runtime would pick beside the projects there are.
    pub fn ink(&self) -> ProjectInk {
        let (id, chosen) = self
            .drafting
            .draft
            .read(|draft| (draft.id.clone(), draft.ink));
        chosen.unwrap_or_else(|| {
            let taken: Vec<ProjectInk> = self.projects().iter().map(|one| one.ink).collect();
            ink_for(&id, &taken)
        })
    }

    /// Watches a read, told as anything here is.
    fn watch<T: 'static>(&self, read: &Read<T>) -> Watch<T> {
        let scope = self.scope.clone();
        self.workspace
            .reads()
            .watch(read, true, move || scope.changed())
    }

    fn found(&self) -> Vec<Found> {
        self.look.read(|look| match look {
            Look::Found(found) => found
                .repositories
                .iter()
                .map(|one| Found {
                    id: one.id.clone(),
                    name: one.name.clone(),
                    r#where: one.place.clone(),
                })
                .collect(),
            _ => Vec::new(),
        })
    }

    /// The repositories on the hosts connected, as read so far, found by what is typed.
    fn hosts(&self, draft: &Draft, list: Option<&ConnectionList>) -> HostRepositories {
        let watching = self.watching.borrow();
        let listed: Vec<Listed> = watching
            .hosts
            .iter()
            .map(|one| Listed {
                data: one.listed.data().map(|data| (*data).clone()),
                failed: one.listed.failed().is_some(),
            })
            .collect();
        let reach: Vec<Option<HostReach>> = watching
            .hosts
            .iter()
            .map(|one| one.reach.data().map(|reach| (*reach).clone()))
            .collect();
        host_repositories(
            &Reads {
                list,
                listed: &listed,
                reach: &reach,
                found: &self.found(),
                projects_here: &[],
                now: Timestamp::now(),
            },
            &draft.query,
            &words_of(&draft.name),
        )
    }

    /// Watches what the draft calls for now, and lets go of what it no longer does: each project's repositories, each
    /// host's, where a new repository can go and where on a tracker issues do. Asked before what it shows is drawn.
    pub fn settle(&self) {
        let draft = self.draft();
        let list = self.list.data();
        let projects = self.projects();
        let ready: Vec<String> = ready_hosts(list.as_deref())
            .into_iter()
            .map(|one| one.id.clone())
            .collect();
        {
            let mut watching = self.watching.borrow_mut();
            watching
                .repositories
                .retain(|(id, _)| projects.iter().any(|project| project.id == *id));
            for project in &projects {
                if !watching
                    .repositories
                    .iter()
                    .any(|(id, _)| *id == project.id)
                {
                    let watch = self.watch(&keys::repositories(&project.id));
                    watching.repositories.push((project.id.clone(), watch));
                }
            }
            watching.hosts.retain(|one| ready.contains(&one.id));
            for id in &ready {
                if !watching.hosts.iter().any(|one| one.id == *id) {
                    watching.hosts.push(HostReads {
                        id: id.clone(),
                        listed: self.watch(&keys::host_repositories(id)),
                        reach: self.watch(&keys::host_reach(id)),
                    });
                }
            }
            // In the list's order, as the hosts are read by it.
            watching
                .hosts
                .sort_by_key(|one| ready.iter().position(|id| *id == one.id));
        }
        let hosts = self.hosts(&draft, list.as_deref());
        let chosen = choices(&draft, list.as_deref(), hosts.code_hosts());
        let mut watching = self.watching.borrow_mut();
        let owners = chosen.owners_of();
        if watching.owners.as_ref().map(|(id, _)| id.as_str()) != owners {
            watching.owners =
                owners.map(|id| (id.to_owned(), self.watch(&keys::repository_owners(id))));
        }
        let containers = chosen.containers_of();
        if watching.containers.as_ref().map(|(id, _)| id.as_str()) != containers {
            watching.containers =
                containers.map(|id| (id.to_owned(), self.watch(&keys::containers(id))));
        }
        // Where a clone goes unless the person chooses: read once, as where people keep code changes seldom.
        if chosen.way == Way::Clone && !watching.asked_place {
            watching.asked_place = true;
            let (usual, place) = (self.usual.clone(), self.host.clone_place());
            self.scope.detach(async move {
                let place = place.await;
                if place.is_some() {
                    usual.set(place);
                }
            });
        }
    }

    fn setup(&self, draft: &Draft, hosts: &HostRepositories, chosen: &Choices) -> Setup {
        let watching = self.watching.borrow();
        let owners = watching.owners.as_ref().and_then(|(_, watch)| watch.data());
        let containers = watching
            .containers
            .as_ref()
            .and_then(|(_, watch)| watch.data());
        setup(
            draft,
            chosen,
            &SetupReads {
                hosts,
                owners: owners.as_ref().map(|all| all.as_slice()),
                owners_failed: watching
                    .owners
                    .as_ref()
                    .is_some_and(|(_, watch)| watch.failed().is_some()),
                containers: containers.as_ref().map(|all| all.as_slice()),
                here: &workspace_name(false, None).name,
            },
        )
    }

    /// Everything the page draws.
    pub fn shown(&self) -> Shown {
        self.settle();
        let draft = self.draft();
        let list = self.list.data();
        let list = list.as_deref();
        let projects = self.projects();
        let hosts = self.hosts(&draft, list);
        let chosen = choices(&draft, list, hosts.code_hosts());
        // Every project's repository on this computer, by its root, with the project's name.
        let roots: Vec<(String, String)> = {
            let watching = self.watching.borrow();
            projects
                .iter()
                .flat_map(|project| {
                    let read = watching
                        .repositories
                        .iter()
                        .find(|(id, _)| *id == project.id)
                        .and_then(|(_, watch)| watch.data());
                    read.iter()
                        .flat_map(|all| all.iter())
                        .filter_map(|one| Some((one.path.clone()?, project.name.clone())))
                        .collect::<Vec<_>>()
                })
                .collect()
        };
        let mut taken: Vec<(ProjectInk, String)> = Vec::new();
        for project in &projects {
            if !taken.iter().any(|(ink, _)| *ink == project.ink) {
                taken.push((project.ink, project.name.clone()));
            }
        }
        let mine: Vec<&DraftFolder> = draft.brought(chosen.way).collect();
        let named = |name: &str, id: &str, host: Option<CodeHost>| MadeOf {
            id: id.to_owned(),
            name: name.to_owned(),
            host,
        };
        let made_of = match chosen.way {
            Way::Clone if mine.is_empty() => draft
                .clones
                .iter()
                .map(|clone| {
                    let name = clone.remote.rsplit('/').next().unwrap_or(&clone.remote);
                    let host = CodeHost {
                        name: clone.host_name.clone(),
                        brand: clone.product.map(product_brand),
                    };
                    named(name, &clone.id, Some(host))
                })
                .collect(),
            _ => {
                let fresh = draft
                    .fresh
                    .iter()
                    .filter(|_| chosen.way == Way::New)
                    .map(|fresh| named(&fresh.name, &fresh.path, None));
                mine.iter()
                    .map(|folder| made_of(folder, list))
                    .chain(fresh)
                    .collect()
            }
        };
        let in_project = |folder: &DraftFolder| {
            folder
                .project
                .as_ref()
                .map(|project| project.name.clone())
                .or_else(|| {
                    roots
                        .iter()
                        .find(|(path, _)| *path == folder.path)
                        .map(|(_, name)| name.clone())
                })
        };
        let on_folders = chosen.way == Way::Folder;
        Shown {
            ink: self.ink(),
            taken,
            made_of,
            reading: chosen.way != Way::Clone && !draft.reading.is_empty(),
            found: on_folders.then(|| self.offered(&draft, &roots)).flatten(),
            findings: if on_folders {
                findings_of(&mine, list, in_project)
            } else {
                Vec::new()
            },
            usual: self.usual.cloned(),
            setup: self.setup(&draft, &hosts, &chosen),
            hosts,
            draft,
        }
    }

    /// What was found here to add: what is added, or being read, isn't offered again, by its id, or by where it is for
    /// one chosen by the picker.
    fn offered(&self, draft: &Draft, roots: &[(String, String)]) -> Option<Offered> {
        let look = self.look.get();
        let found = match &*look {
            Look::Looking => return None,
            Look::Failed => return Some(Offered::default()),
            Look::Found(found) => found,
        };
        let taking = |one: &FoundRepository| {
            draft
                .folders
                .iter()
                .any(|kept| kept.found.as_ref() == Some(&one.id) || kept.place == one.place)
                || draft.reading.iter().any(|reading| {
                    reading.found.as_ref() == Some(&one.id)
                        || reading.place.as_ref() == Some(&one.place)
                })
        };
        // The project one is in, by where it was found: ~/code/app is any root ending in /code/app.
        let suggestion = |one: &FoundRepository| {
            let tail = match one.place.strip_prefix('~') {
                Some(rest) if rest.starts_with('/') => rest,
                _ => &one.place,
            };
            Suggestion {
                id: one.id.clone(),
                name: one.name.clone(),
                place: one.place.clone(),
                project: roots
                    .iter()
                    .find(|(path, _)| *path == one.place || path.ends_with(tail))
                    .map(|(_, name)| name.clone()),
            }
        };
        let left: Vec<&FoundRepository> = found
            .repositories
            .iter()
            .filter(|one| !taking(one))
            .collect();
        let words = words_of(&draft.name);
        let like: Vec<&FoundRepository> = left
            .iter()
            .copied()
            .filter(|one| named_like(&words, one))
            .collect();
        let named = !like.is_empty();
        let first: Vec<&FoundRepository> = if named { like } else { left.clone() }
            .into_iter()
            .take(FIRST)
            .collect();
        Some(Offered {
            like: named.then(|| draft.name.trim().to_owned()),
            more: left
                .iter()
                .filter(|one| !first.iter().any(|shown| shown.id == one.id))
                .map(|one| suggestion(one))
                .collect(),
            first: first.into_iter().map(suggestion).collect(),
        })
    }

    pub fn rename(&self, name: &str) {
        self.change(|draft| draft.name = name.to_owned());
    }

    pub fn colour(&self, ink: ProjectInk) {
        self.change(|draft| draft.ink = Some(ink));
    }

    /// Shows a way its code can come in.
    pub fn on_way(&self, way: Way) {
        self.change(|draft| {
            draft.way = Some(way);
            draft.error = None;
        });
    }

    /// Asks for folders, on the way that takes them.
    pub fn choose_folders(&self) {
        self.on_way(Way::Folder);
        self.drafting.choose();
    }

    pub fn drop_in(&self, paths: &[PathBuf]) {
        self.on_way(Way::Folder);
        self.drafting.drop_in(paths);
    }

    pub fn start_fresh(&self) {
        self.drafting.start_fresh();
    }

    /// Asks for another folder in place of one.
    pub fn replace(&self, path: &str) {
        self.drafting.replace(path);
    }

    pub fn choose_clone_into(&self) {
        self.drafting.choose_clone_into();
    }

    /// Adds a repository found, by its id.
    pub fn add(&self, id: &str) {
        let one = self.look.read(|look| match look {
            Look::Found(found) => found.repositories.iter().find(|one| one.id == id).cloned(),
            _ => None,
        });
        if let Some(one) = one {
            self.drafting.add_found(id, &one.name, &one.place);
        }
    }

    pub fn leave_out(&self, path: &str) {
        self.change(|draft| {
            draft.folders.retain(|folder| folder.path != path);
            if draft.fresh.as_ref().is_some_and(|fresh| fresh.path == path) {
                draft.fresh = None;
            }
        });
    }

    pub fn on_query(&self, query: &str) {
        self.change(|draft| draft.query = query.to_owned());
    }

    /// Chooses a repository to clone, beside those chosen; one chosen already, by its row or as the same repository
    /// pasted, is left out, and what it cloned with it.
    pub fn choose_clone(&self, id: &str) {
        let draft = self.draft();
        let list = self.list.data();
        let Some(clone) = self.hosts(&draft, list.as_deref()).clone_of(id) else {
            return;
        };
        self.change(|draft| {
            let was = draft.clones.len();
            draft.clones.retain(|one| {
                one.id != clone.id
                    && !same_repository((&one.host, &one.remote), (&clone.host, &clone.remote))
            });
            if draft.clones.len() == was {
                draft.clones.push(clone);
            }
            draft.error = None;
            let clones = &draft.clones;
            draft.folders.retain(|folder| {
                folder.came != Way::Clone
                    || clones
                        .iter()
                        .any(|one| Some(&one.id) == folder.clone.as_ref())
            });
            // Named after the first chosen, where it has no name yet.
            if draft.name.trim().is_empty()
                && let Some(first) = draft.clones.first()
            {
                let mut letters = first.remote.rsplit('/').next().unwrap_or("").chars();
                draft.name = letters
                    .next()
                    .map(|first| first.to_uppercase().chain(letters).collect())
                    .unwrap_or_default();
            }
        });
    }

    /// Reads the hosts' repositories again, those that couldn't be.
    pub fn retry(&self) {
        for one in &self.watching.borrow().hosts {
            if one.listed.failed().is_some() {
                self.workspace
                    .reads()
                    .refetch(one.listed.key(), Lane::Immediate);
            }
        }
    }

    /// Opens where a host is let reach more, and reads its repositories again once the window is back.
    pub fn widen(&self, limited: &SetupLimited) {
        if let Some(url) = &limited.url {
            self.watching
                .borrow_mut()
                .widened
                .insert(limited.host.clone());
            self.host.open_page(url);
        }
    }

    /// The window came back to the front: hosts let reach more are read again, and a walk in looks at what was brought.
    pub fn came_forward(&self) {
        if !std::mem::take(&mut self.watching.borrow_mut().widened).is_empty() {
            let reads = self.workspace.reads();
            for one in &self.watching.borrow().hosts {
                reads.refetch(one.listed.key(), Lane::Immediate);
                reads.refetch(one.reach.key(), Lane::Immediate);
            }
        }
        if let Some(connecting) = self.connecting() {
            connecting.walk.came_forward();
        }
    }

    /// The walk in to a service open now.
    pub fn connecting(&self) -> Option<Connecting> {
        self.connecting.cloned()
    }

    /// Connects a service where it was asked for, or over the page: there, one connected before is signed in again.
    pub fn connect(&self, service: Service, over: bool) {
        self.end_connect();
        let (ends, refocus) = (Rc::downgrade(&self.connecting), self.refocus.clone());
        let list = self.list.data();
        let again = connections_of(list.as_deref())
            .find(|one| {
                service_of_product(one.product) == service
                    && one.state != ConnectionSummaryState::Ready
            })
            .map(|one| one.id.clone());
        let walk = Connect::new(
            self.workspace.clone(),
            self.host.clone(),
            Opens {
                service,
                again: again.filter(|_| over),
                server: false,
            },
            &self.scope,
            move || {
                if let Some(connecting) = ends.upgrade() {
                    leave(&connecting, &refocus);
                }
            },
        );
        self.connecting.set(Some(Connecting { walk, over }));
    }

    pub fn end_connect(&self) {
        leave(&self.connecting, &self.refocus);
    }

    /// Puts it on a host, or keeps it here.
    pub fn on_home(&self, connection_id: Option<&str>) {
        self.change(|draft| {
            let (name, private) = match &draft.home {
                Some(DraftHome::Host { name, private, .. }) => (name.clone(), *private),
                _ => (None, true),
            };
            draft.home_error = None;
            draft.home = Some(match connection_id {
                None => DraftHome::Here,
                Some(id) => DraftHome::Host {
                    connection_id: id.to_owned(),
                    owner: None,
                    name,
                    private,
                },
            });
        });
    }

    /// Changes the new repository on the host chosen, as the page shows it.
    fn at_home(
        &self,
        change: impl FnOnce(&mut Option<RepositoryOwner>, &mut Option<String>, &mut bool),
    ) {
        let setup = self.shown().setup;
        let Some(publish) = setup.plan.publish else {
            return;
        };
        self.change(|draft| {
            let (mut name, mut private) = match &draft.home {
                Some(DraftHome::Host { name, private, .. }) => (name.clone(), *private),
                _ => (None, true),
            };
            let mut owner = publish.owner;
            change(&mut owner, &mut name, &mut private);
            draft.home = Some(DraftHome::Host {
                connection_id: publish.connection_id,
                owner,
                name,
                private,
            });
        });
    }

    pub fn on_owner(&self, id: &str) {
        let picked = self
            .watching
            .borrow()
            .owners
            .as_ref()
            .and_then(|(_, watch)| watch.data())
            .and_then(|owners| owners.iter().find(|one| one.id == id).cloned());
        self.at_home(|owner, _, _| *owner = picked);
        self.change(|draft| draft.home_error = None);
    }

    pub fn on_repository_name(&self, named: &str) {
        self.at_home(|_, name, _| *name = Some(named.to_owned()));
        self.change(|draft| draft.home_error = None);
    }

    pub fn on_private(&self, hidden: bool) {
        self.at_home(|_, _, private| *private = hidden);
    }

    pub fn retry_owners(&self) {
        if let Some((_, watch)) = &self.watching.borrow().owners {
            self.workspace.reads().refetch(watch.key(), Lane::Immediate);
        }
    }

    pub fn on_issues(&self, issues: DraftIssues) {
        self.change(|draft| draft.issues = Some(issues));
    }

    /// Where on the tracker chosen its issues go.
    pub fn on_container(&self, id: &str) {
        let issues = self.shown().setup.issues;
        let picked = issues
            .containers
            .and_then(|all| all.into_iter().find(|one| one.id == id));
        if let (DraftIssues::Tracker { connection_id, .. }, Some(Named { id, name })) =
            (issues.chosen, picked)
        {
            self.on_issues(DraftIssues::Tracker {
                connection_id,
                container: Some(Named { id, name }),
            });
        }
    }

    /// Makes the project; it, or none when it couldn't, and the page says why.
    pub fn create(&self) -> BoxedLocal<Option<ProjectSummary>> {
        let shown = self.shown();
        self.drafting.create(shown.ink, shown.setup.plan)
    }

    /// Makes the project with nothing put on a host and no tracker, which the first run's own steps after it ask.
    pub fn create_alone(&self) -> BoxedLocal<Option<ProjectSummary>> {
        self.drafting.create(self.ink(), DraftPlan::default())
    }

    /// Its tab closes: nothing is made, and what is still being read is dropped.
    pub fn close(&self) {
        self.end_connect();
        self.drafting.draft.update(|draft| draft.closed = true);
    }
}

/// Leaves a walk in for what was there before it, stopping what it left under way.
fn leave(connecting: &State<Option<Connecting>>, refocus: &Cell<bool>) {
    // Taken out before it closes, as closing it says it changed.
    let left = connecting.update(Option::take);
    if let Some(left) = left {
        refocus.set(!left.over);
        left.walk.close();
    }
}
