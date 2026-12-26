//! A repository cloned into a project that has some already (the renderer's `features/repositories/CloneInto.tsx`), as a
//! new project clones one: the person's own on the code hosts connected, or one a URL pasted names, into the usual place
//! unless they choose another. Those the project has already, the same path on the same host, aren't offered again. One
//! of the same name on this computer is offered to add from where it is only once it is read to be the same repository;
//! until then, and where it isn't, it is cloned like any other. What the panel shows is what Clone (or Add) does: it puts
//! the panel away at once, the repository waiting where it goes on the map until it joins them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use althar_client::Workspace;
use althar_contract::{
    ConnectionList, FolderReadingKind, ProjectRepository, ReadFolderPayload, RepositoryHost,
    Service, calls,
};

use super::model::{CloneTo, RepositoriesModel};
use crate::features::connections::walk::{Connect, Opens};
use crate::host::{ClonePlace, Hosted};
use crate::model::{Scope, State};
use crate::shared::repositories::folders::Folders;
use crate::shared::repositories::host_lists::HostLists;
use crate::shared::repositories::host_repositories::{
    CloneChoice, HostRepositories, HostedRepository, same_repository,
};
use crate::shared::repositories::remotes::{hostname_of, remote_of};

#[derive(Default)]
struct Inner {
    query: String,
    chosen: Option<String>,
    /// Where it goes, chosen by the person; else the usual place.
    place: Option<ClonePlace>,
    usual: Option<ClonePlace>,
    /// The grant of each found here read to be the repository of its name chosen from, by its row; none for one that isn't.
    checkouts: HashMap<String, Option<String>>,
    /// Cloned, or put away.
    done: bool,
}

pub struct CloneInto {
    repositories: RepositoriesModel,
    workspace: Rc<Workspace>,
    host: Hosted,
    folders: Folders,
    scope: Scope,
    lists: HostLists,
    inner: State<Inner>,
    /// Those being read for whether they are the one of their name.
    asked: RefCell<Vec<String>>,
    connecting: Rc<State<Option<Rc<Connect>>>>,
}

/// Everything the panel draws.
pub struct Shown {
    pub hosts: HostRepositories,
    pub repositories: Option<Vec<HostedRepository>>,
    pub pasted: Option<HostedRepository>,
    pub query: String,
    pub chosen: Option<String>,
    pub place: Option<String>,
}

/// The address a project's repository's host is at, as a remote names it: github.com, gitlab.example.com.
fn address_of(host: &RepositoryHost) -> String {
    match &host.url {
        Some(url) => hostname_of(url),
        None => host.instance.as_ref().unwrap_or(&host.name).to_lowercase(),
    }
}

impl CloneInto {
    pub fn new(
        workspace: Rc<Workspace>,
        host: Hosted,
        repositories: RepositoriesModel,
        scope: &Scope,
    ) -> Rc<CloneInto> {
        let inner = State::new(Inner::default(), scope);
        let folders = Folders::of(&workspace, host.clone());
        let (telling, usual) = (inner.downgrade(), folders.clone_place());
        scope.detach(async move {
            let usual = usual.await;
            if let Some(inner) = telling.upgrade() {
                inner.update(|inner| inner.usual = usual);
            }
        });
        Rc::new(CloneInto {
            lists: HostLists::new(workspace.clone(), host.clone(), scope),
            inner,
            asked: RefCell::default(),
            connecting: Rc::new(State::new(None, scope)),
            scope: scope.clone(),
            repositories,
            workspace,
            host,
            folders,
        })
    }

    /// Cloned, or put away.
    pub fn done(&self) -> bool {
        self.inner.get().done
    }

    pub fn put_away(&self) {
        self.end_connect();
        self.inner.update(|inner| inner.done = true);
    }

    pub fn lists(&self) -> &HostLists {
        &self.lists
    }

    pub fn on_query(&self, query: &str) {
        self.inner.update(|inner| inner.query = query.to_owned());
    }

    pub fn choose(&self, id: &str) {
        self.inner
            .update(|inner| inner.chosen = Some(id.to_owned()));
    }

    /// Reads whether the one found here of a choice's name is that repository, once for each.
    fn check(&self, choice: &CloneChoice) {
        let Some(here) = &choice.here else { return };
        if self.asked.borrow().contains(&choice.id) {
            return;
        }
        self.asked.borrow_mut().push(choice.id.clone());
        let (granting, workspace) = (
            self.folders.grant_found(&here.found),
            self.workspace.clone(),
        );
        let (inner, choice) = (self.inner.downgrade(), choice.clone());
        self.scope.detach(async move {
            let checkout = async {
                let grant = granting.await?;
                let reading = workspace
                    .calls()
                    .call::<calls::ReadFolder>(ReadFolderPayload {
                        grant: grant.clone(),
                        ..Default::default()
                    })
                    .await
                    .ok()?;
                let one = reading
                    .repositories
                    .first()
                    .filter(|_| reading.kind == FolderReadingKind::Repository)?;
                let on = remote_of(one.remote.as_deref()?)?;
                same_repository((&on.host, &on.path), (&choice.host, &choice.remote))
                    .then_some(grant)
            }
            .await;
            if let Some(inner) = inner.upgrade() {
                inner.update(|inner| inner.checkouts.insert(choice.id, checkout));
            }
        });
    }

    /// The panel, `have` being the project's repositories, not offered again.
    pub fn shown(&self, list: Option<&ConnectionList>, have: &[ProjectRepository]) -> Shown {
        self.lists.settle(list);
        let (query, chosen, place) = self.inner.read(|inner| {
            let place = inner.place.as_ref().or(inner.usual.as_ref());
            (
                inner.query.clone(),
                inner.chosen.clone(),
                place.map(|place| place.place.clone()),
            )
        });
        let hosts = self.lists.shown(list, &query, &[]);
        let had = |choice: &CloneChoice| {
            have.iter().filter_map(|one| one.host.as_ref()).any(|host| {
                same_repository(
                    (&address_of(host), &host.path),
                    (&choice.host, &choice.remote),
                )
            })
        };
        // Shown at its checkout exactly where it is read to be that repository, as Clone then adds it: else, cloned as any
        // other.
        let at_checkout = |one: &HostedRepository| {
            let choice = hosts.clone_of(&one.id);
            if let Some(choice) = &choice {
                self.check(choice);
            }
            let here = choice
                .filter(|choice| self.checkout(&choice.id).is_some())
                .and_then(|choice| choice.here)
                .map(|here| here.r#where);
            HostedRepository {
                here,
                ..one.clone()
            }
        };
        let repositories = hosts.repositories.as_ref().map(|all| {
            all.iter()
                .filter(|one| !hosts.clone_of(&one.id).is_some_and(|choice| had(&choice)))
                .map(at_checkout)
                .collect()
        });
        let pasted = hosts.pasted.as_ref().map(at_checkout);
        Shown {
            repositories,
            pasted,
            chosen: chosen.filter(|id| hosts.clone_of(id).is_some()),
            query,
            place,
            hosts,
        }
    }

    fn checkout(&self, id: &str) -> Option<String> {
        self.inner.get().checkouts.get(id).cloned().flatten()
    }

    /// Asks where it goes. The system's folder picker is what the press shows, at once.
    pub fn choose_place(&self) {
        let (inner, picked) = (self.inner.clone(), self.folders.pick_clone_place());
        self.scope.detach(async move {
            if let Some(place) = picked.await {
                inner.update(|inner| inner.place = Some(place));
            }
        });
    }

    /// Clones the one chosen, or adds its checkout here: the panel put away at once. Nowhere usual and none chosen, the
    /// person is asked first, the panel staying, and nothing is cloned if they cancel.
    pub fn clone_chosen(self: &Rc<Self>, list: Option<&ConnectionList>) {
        let (query, chosen, into) = self.inner.read(|inner| {
            (
                inner.query.clone(),
                inner.chosen.clone(),
                inner.place.clone().or(inner.usual.clone()),
            )
        });
        let Some(choice) = chosen.and_then(|id| self.lists.shown(list, &query, &[]).clone_of(&id))
        else {
            return;
        };
        let to = match (self.checkout(&choice.id), &choice.here, into) {
            (Some(grant), Some(here), _) => Some(CloneTo::Checkout {
                grant,
                place: here.r#where.clone(),
            }),
            (_, _, Some(into)) => Some(CloneTo::Place(into)),
            _ => None,
        };
        if let Some(to) = to {
            self.put_away();
            self.repositories.clone_in(&choice, to);
            return;
        }
        let (this, picked) = (self.clone(), self.folders.pick_clone_place());
        self.scope.detach(async move {
            if let Some(place) = picked.await {
                this.put_away();
                this.repositories.clone_in(&choice, CloneTo::Place(place));
            }
        });
    }

    /// The walk in to a host, in the room the list had.
    pub fn connecting(&self) -> Option<Rc<Connect>> {
        self.connecting.cloned()
    }

    pub fn connect(&self, service: Service) {
        self.end_connect();
        let ends = Rc::downgrade(&self.connecting);
        let walk = Connect::new(
            self.workspace.clone(),
            self.host.clone(),
            Opens {
                service,
                again: None,
                server: false,
            },
            &self.scope,
            move || {
                if let Some(connecting) = ends.upgrade() {
                    leave(&connecting);
                }
            },
        );
        self.connecting.set(Some(walk));
    }

    pub fn end_connect(&self) {
        leave(&self.connecting);
    }

    /// The window came back to the front.
    pub fn came_forward(&self) {
        self.lists.came_forward();
        if let Some(walk) = self.connecting() {
            walk.came_forward();
        }
    }
}

/// Leaves a walk in for the list, stopping what it left under way.
fn leave(connecting: &State<Option<Rc<Connect>>>) {
    // Taken out before it closes, as closing it says it changed.
    let walk = connecting.update(Option::take);
    if let Some(walk) = walk {
        walk.close();
    }
}
