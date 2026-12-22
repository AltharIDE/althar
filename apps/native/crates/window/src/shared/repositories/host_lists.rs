//! What the code hosts connected list, read while a screen chooses a repository to clone (what the renderer's
//! `useHostRepositories` reads): each ready host's repositories and what its connection was let reach, and the
//! repositories found on this computer. [`HostLists::shown`] is what [`host_repositories`] makes of them.

use std::cell::{Cell, RefCell};

use althar_client::reads::{Watch, keys};
use althar_client::{HERE, Workspace};
use althar_contract::{ConnectionList, HostReach, HostRepository, Lane};
use jiff::Timestamp;
use std::rc::Rc;

use super::folders::Folders;
use super::host_repositories::{
    Found, HostRepositories, Listed, Reads, SetupLimited, host_repositories, ready_hosts,
};
use super::projects_here::{ProjectHere, projects_here};
use crate::host::{FoundRepositories, Hosted};
use crate::model::{Scope, State};

/// The look for repositories here: under way, done, or failed.
pub enum Look {
    Looking,
    Found(FoundRepositories),
    Failed,
}

struct Host {
    id: String,
    listed: Watch<Vec<HostRepository>>,
    reach: Watch<HostReach>,
}

pub struct HostLists {
    workspace: Rc<Workspace>,
    host: Hosted,
    folders: Folders,
    scope: Scope,
    hosts: RefCell<Vec<Host>>,
    look: State<Look>,
    /// A host was opened to be let reach more: they are read again once the window is back.
    widened: Cell<bool>,
}

impl HostLists {
    pub fn new(workspace: Rc<Workspace>, host: Hosted, scope: &Scope) -> HostLists {
        let look = State::new(Look::Looking, scope);
        let lists = HostLists {
            folders: Folders::of(&workspace, host.clone()),
            workspace,
            host,
            scope: scope.clone(),
            hosts: RefCell::default(),
            look,
            widened: Cell::new(false),
        };
        lists.find();
        lists
    }

    fn find(&self) {
        let (looking, found) = (self.look.downgrade(), self.folders.find());
        self.scope.detach(async move {
            let found = found.await;
            if let Some(look) = looking.upgrade() {
                look.set(found.map_or(Look::Failed, Look::Found));
            }
        });
    }

    /// Looks again, where it couldn't.
    pub fn look_again(&self) {
        self.look.set(Look::Looking);
        self.find();
    }

    /// The repositories found where people keep code.
    pub fn look(&self) -> &State<Look> {
        &self.look
    }

    /// Watches each host `list` has ready, in its order, and lets go of the others. Asked before what it shows is drawn.
    pub fn settle(&self, list: Option<&ConnectionList>) {
        let ready: Vec<String> = ready_hosts(list)
            .into_iter()
            .map(|one| one.id.clone())
            .collect();
        let told = || {
            let scope = self.scope.clone();
            move || scope.changed()
        };
        let reads = self.workspace.reads();
        let mut hosts = self.hosts.borrow_mut();
        hosts.retain(|one| ready.contains(&one.id));
        for id in &ready {
            if !hosts.iter().any(|one| one.id == *id) {
                hosts.push(Host {
                    id: id.clone(),
                    listed: reads.watch(&keys::host_repositories(id), true, told()),
                    reach: reads.watch(&keys::host_reach(id), true, told()),
                });
            }
        }
        hosts.sort_by_key(|one| ready.iter().position(|id| *id == one.id));
    }

    /// The repositories on the hosts, as read so far, found by what is typed; those named like `like` first.
    pub fn shown(
        &self,
        list: Option<&ConnectionList>,
        query: &str,
        like: &[String],
    ) -> HostRepositories {
        let hosts = self.hosts.borrow();
        let listed: Vec<Listed> = hosts
            .iter()
            .map(|one| Listed {
                data: one.listed.data().map(|data| (*data).clone()),
                failed: one.listed.failed().is_some(),
            })
            .collect();
        let reach: Vec<Option<HostReach>> = hosts
            .iter()
            .map(|one| one.reach.data().map(|reach| (*reach).clone()))
            .collect();
        let found: Vec<Found> = match &*self.look.get() {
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
        };
        let here = self.projects_here(list);
        host_repositories(
            &Reads {
                list,
                listed: &listed,
                reach: &reach,
                found: &found,
                projects_here: &here,
                now: Timestamp::now(),
            },
            query,
            like,
        )
    }

    /// This computer's projects on code hosts, in a window on another computer's workspace, which can clone them there.
    pub fn projects_here(&self, list: Option<&ConnectionList>) -> Vec<ProjectHere> {
        projects_here(&self.host.projects_here(), list, self.workspace.id != HERE)
    }

    /// Reads the hosts' repositories again, those that couldn't be.
    pub fn retry(&self) {
        for one in &*self.hosts.borrow() {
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
            self.widened.set(true);
            self.host.open_page(url);
        }
    }

    pub fn came_forward(&self) {
        if self.widened.take() {
            let reads = self.workspace.reads();
            for one in &*self.hosts.borrow() {
                reads.refetch(one.listed.key(), Lane::Immediate);
                reads.refetch(one.reach.key(), Lane::Immediate);
            }
        }
    }
}
