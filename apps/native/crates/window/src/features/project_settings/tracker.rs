//! The tracker a project is bound to (the renderer's `useProjectTracker.ts`), as its settings change it: one of the
//! trackers connected, each told by its workspace or its site, and where on it its drafts are filed. A choice shows at
//! once and goes to the runtime; one that didn't hold goes back, and says why. Unset, where its issues go is learned from
//! those it has.

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::reads::{Again, Watch, keys};
use althar_client::{Workspace, command_id};
use althar_contract::{
    ConnectionList, Lane, Product, ProductOption, ProjectTracker, ProjectTrackerContainer,
    SetProjectTrackerPayload, TrackerContainer, calls,
};
use althar_words::words;

use crate::data::in_turn::InTurn;
use crate::features::connections::ways::products_of;
use crate::model::{Scope, State};
use crate::shared::repositories::projects_here::connections_of;
use crate::shared::repositories::remotes::hostname_of;

/// A tracker connected, as it is offered: the connection's id, which service and which of it, and its product's mark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackerOption {
    pub id: String,
    pub label: String,
    pub product: Product,
}

/// Where on a tracker issues can be filed, as it is offered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContainerOption {
    pub id: String,
    pub label: String,
}

/// What the rows draw.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrackerShown {
    pub trackers: Vec<TrackerOption>,
    /// The connection it is bound to; none where there is none.
    pub value: Option<String>,
    pub container: Option<ContainerOption>,
    /// Where on the one bound issues can be filed; none while they are read, or where it is bound to none.
    pub containers: Option<Vec<ContainerOption>>,
    /// Whether the one it is bound to was disconnected, and not connected again.
    pub gone: bool,
}

/// A team as it is offered: its key, and its name where that says more.
fn choice_of(container: &TrackerContainer) -> ContainerOption {
    ContainerOption {
        id: container.id.clone(),
        label: match &container.key {
            Some(key) if *key != container.name => {
                words().app.settings.tracker.keyed(key, &container.name)
            }
            _ => container.name.clone(),
        },
    }
}

/// A tracker as it is told: Linear · FNT, Jira · acme.atlassian.net, or the service alone.
fn label_of(product: &ProductOption, web_url: &str, workspace: Option<&str>) -> String {
    let which = match workspace {
        Some(workspace) => Some(workspace.to_owned()),
        None if Some(web_url) == product.hosted_url.as_deref() => None,
        None => Some(hostname_of(web_url)),
    };
    match which {
        None => product.name.clone(),
        Some(which) => format!("{} · {which}", product.name),
    }
}

/// The trackers that file issues, each one connection.
pub fn tracker_choices(list: Option<&ConnectionList>) -> Vec<TrackerOption> {
    connections_of(list)
        .filter_map(|connection| {
            let product = products_of(list?).find(|one| one.product == connection.product)?;
            (product.tracker && !product.host).then(|| TrackerOption {
                id: connection.id.clone(),
                label: label_of(
                    product,
                    &connection.web_url,
                    connection.workspace.as_ref().map(|one| one.name.as_str()),
                ),
                product: connection.product,
            })
        })
        .collect()
}

/// The one a project is bound to, disconnected since: a choice still, said to be gone.
fn gone_choice(
    list: Option<&ConnectionList>,
    bound: Option<&ProjectTracker>,
) -> Option<TrackerOption> {
    let bound = bound?;
    let gone = bound.gone.as_ref()?.as_ref()?;
    let product = products_of(list?).find(|one| one.product.as_str() == gone.product)?;
    let label = label_of(product, &gone.web_url, gone.workspace.as_deref());
    Some(TrackerOption {
        id: bound.connection_id.clone(),
        label: words().app.settings.tracker.disconnected(&label),
        product: product.product,
    })
}

pub struct ProjectTrackerModel {
    workspace: Rc<Workspace>,
    project_id: String,
    bound: Watch<Option<ProjectTracker>>,
    /// Where on the one bound issues can be filed, by its connection: read once it is chosen.
    containers: RefCell<Option<(String, Watch<Vec<TrackerContainer>>)>>,
    failed: State<Option<String>>,
    /// One choice after another, so the last is the one kept.
    queue: InTurn,
    scope: Scope,
}

impl ProjectTrackerModel {
    pub fn new(
        workspace: Rc<Workspace>,
        project_id: &str,
        scope: &Scope,
    ) -> Rc<ProjectTrackerModel> {
        let told = scope.clone();
        let read = keys::project_tracker(project_id);
        Rc::new(ProjectTrackerModel {
            bound: workspace.reads().watch(&read, true, move || told.changed()),
            containers: RefCell::new(None),
            failed: State::new(None, scope),
            queue: InTurn::new(scope),
            scope: scope.clone(),
            project_id: project_id.to_owned(),
            workspace,
        })
    }

    /// The one it is bound to, as kept or as just chosen.
    pub fn bound(&self) -> Option<ProjectTracker> {
        self.bound.data().and_then(|bound| (*bound).clone())
    }

    /// Where issues can be filed on a connection; none while it is read.
    fn listed(&self, connection_id: &str) -> Option<Rc<Vec<TrackerContainer>>> {
        let mut kept = self.containers.borrow_mut();
        if kept.as_ref().is_none_or(|(id, _)| id != connection_id) {
            let told = self.scope.clone();
            let watch =
                self.workspace
                    .reads()
                    .watch(&keys::containers(connection_id), true, move || {
                        told.changed();
                    });
            *kept = Some((connection_id.to_owned(), watch));
        }
        kept.as_ref().and_then(|(_, watch)| watch.data())
    }

    /// The key of the team the binding files to, where it is read.
    pub fn container_key(&self, list: Option<&ConnectionList>) -> Option<String> {
        let bound = self.bound()?;
        let team = bound.container.as_ref()?;
        connections_of(list).find(|one| one.id == bound.connection_id)?;
        self.listed(&bound.connection_id)?
            .iter()
            .find(|one| one.id == team.id)
            .and_then(|one| one.key.clone())
    }

    pub fn shown(&self, list: Option<&ConnectionList>) -> TrackerShown {
        let bound = self.bound();
        let gone = gone_choice(list, bound.as_ref());
        let is_gone = gone.is_some();
        let mut trackers = tracker_choices(list);
        trackers.extend(gone);
        let value = bound
            .as_ref()
            .map(|bound| bound.connection_id.clone())
            .filter(|id| trackers.iter().any(|one| one.id == *id));
        TrackerShown {
            container: bound
                .and_then(|bound| bound.container)
                .map(|one| ContainerOption {
                    id: one.id,
                    label: one.name,
                }),
            containers: value
                .as_deref()
                .filter(|_| !is_gone)
                .and_then(|id| self.listed(id))
                .map(|all| all.iter().map(choice_of).collect()),
            trackers,
            value,
            gone: is_gone,
        }
    }

    /// Why the last choice didn't hold.
    pub fn failed(&self) -> Option<String> {
        self.failed.cloned()
    }

    fn save(&self, next: Option<ProjectTracker>) {
        self.failed.set(None);
        let read = keys::project_tracker(&self.project_id);
        let was = self.bound();
        let shown = next.clone();
        self.workspace.reads().set(&read.key, move |_| Some(shown));
        let (workspace, project_id, failed) = (
            self.workspace.clone(),
            self.project_id.clone(),
            self.failed.clone(),
        );
        self.queue.then(move || async move {
            let kept = workspace
                .calls()
                .call::<calls::SetProjectTracker>(SetProjectTrackerPayload {
                    command_id: command_id(),
                    project_id,
                    tracker: next,
                    extra: Default::default(),
                })
                .await;
            match kept {
                Ok(_) => workspace
                    .reads()
                    .invalidate(&read.key, Again::Shown, Lane::Immediate),
                Err(error) => {
                    workspace.reads().set(&read.key, move |_| Some(was));
                    failed.set(Some(error.words()));
                }
            }
        });
    }

    /// Binds it to a connection, or to none.
    pub fn choose(&self, connection_id: Option<&str>) {
        self.save(connection_id.map(|id| ProjectTracker {
            connection_id: id.to_owned(),
            container: None,
            ..Default::default()
        }));
    }

    /// Where on it its drafts are filed.
    pub fn choose_container(&self, container: Option<ContainerOption>) {
        let Some(bound) = self.bound() else {
            return;
        };
        let listed = self.listed(&bound.connection_id);
        self.save(Some(ProjectTracker {
            container: container.map(|one| ProjectTrackerContainer {
                name: listed
                    .and_then(|all| all.iter().find(|each| each.id == one.id).cloned())
                    .map_or(one.label, |each| each.name),
                id: one.id,
                ..Default::default()
            }),
            connection_id: bound.connection_id,
            ..Default::default()
        }));
    }
}
