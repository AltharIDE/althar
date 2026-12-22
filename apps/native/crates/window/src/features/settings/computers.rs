//! Settings › Computers' view model (`computer/ComputersSection.tsx`, `shared/computers/useWorkers.ts`): the window's
//! workspace with its readings, and its workers, read every three seconds while the section shows. A worker's Agents at
//! once and its projects show as chosen at once, over every read until one made after the workspace kept them; one taken
//! out goes at once. What can't be kept goes back, saying why.
//!
//! Not ported: adding a worker, and what is asked of one over SSH (signing its agents in, checking it, why it can't reach
//! its workspace).

use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;

use althar_client::reads::cache::Watch;
use althar_client::reads::keys;
use althar_client::{Failed, HERE, Workspace, command_id};
use althar_contract::{
    Lane, Load, NoPayload, ProjectList, RemoveWorkerPayload, SetWorkerAgentsAtOncePayload,
    SetWorkerProjectsPayload, WorkspaceWorker, WorkspaceWorkerProject, WorkspaceWorkers, calls,
};
use serde_json::json;

use super::choices::alike;
use crate::features::phones::approvals::ApprovalsModel;
use crate::features::phones::model::PairedPhones;
use crate::model::{Scope, State};
use crate::shared::computers::places::PlacesModel;
use crate::shared::computers::polled::Polled;
use crate::shared::computers::worker_updates::WorkerUpdates;

/// What the person chose for a worker, over the reads until one says it.
#[derive(Clone, Debug, Default, PartialEq)]
struct Chosen {
    /// How many tasks at once, or its default again.
    at_once: Option<Option<u32>>,
    projects: Option<Vec<WorkspaceWorkerProject>>,
}

#[derive(Default)]
struct Inner {
    chosen: BTreeMap<String, Chosen>,
    /// Taken out here: an id is never used again.
    removed: Vec<String>,
    /// Why a change couldn't be kept, by the worker it was to.
    failed: BTreeMap<String, String>,
    /// The computer opened out.
    opened: Option<String>,
    pairing: bool,
}

pub struct ComputersModel {
    workspace: Rc<Workspace>,
    load: Polled<Load>,
    workers: Polled<WorkspaceWorkers>,
    pub places: PlacesModel,
    pub updates: WorkerUpdates,
    projects: Watch<ProjectList>,
    /// The phones paired, where this window may pair one.
    pub phones: Option<Rc<PairedPhones>>,
    pub approvals: Option<Rc<ApprovalsModel>>,
    inner: State<Inner>,
    made: Rc<Cell<u64>>,
    scope: Scope,
    _hearing: Rc<Scope>,
}

impl ComputersModel {
    pub fn new(workspace: Rc<Workspace>, scope: &Scope) -> Rc<ComputersModel> {
        let updates = WorkerUpdates::of(&workspace);
        let told = scope.clone();
        let phones = workspace
            .calls()
            .can_call("GetPhoneAccess")
            .then(|| PairedPhones::new(workspace.clone(), scope));
        let model = Rc::new(ComputersModel {
            load: Polled::new(workspace.clone(), keys::load, scope),
            workers: Polled::new(workspace.clone(), keys::workers, scope),
            places: PlacesModel::new(workspace.clone(), scope),
            projects: workspace
                .reads()
                .watch(&keys::projects(), true, move || told.changed()),
            approvals: phones
                .as_ref()
                .and_then(|_| ApprovalsModel::new(workspace.clone(), scope)),
            phones,
            _hearing: updates.hear(scope),
            updates,
            inner: State::new(Inner::default(), scope),
            made: Rc::default(),
            scope: scope.clone(),
            workspace,
        });
        model.set_shown(true);
        model
    }

    /// Read while the section shows, and never otherwise.
    pub fn set_shown(&self, shown: bool) {
        self.load.set_shown(shown);
        self.workers.set_shown(shown);
        self.places.set_shown(shown);
        self.projects.set_shown(shown);
    }

    /// Whether this window may take workers out and choose what they do: this computer's own, or one that reaches its
    /// workspace as its operator.
    pub fn manages(&self) -> bool {
        self.workspace.id == HERE || self.workspace.calls().can_call("RemoveWorker")
    }

    pub fn load(&self) -> Option<Rc<Load>> {
        self.load.data()
    }

    /// The workspace's projects, by id and name, for a worker's to be picked from.
    pub fn projects(&self) -> Vec<(String, String)> {
        self.projects
            .data()
            .map(|list| {
                list.projects
                    .iter()
                    .map(|project| (project.id.clone(), project.name.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The workers as read, with what the person chose over them; none before they are read.
    pub fn workers(&self) -> Option<WorkspaceWorkers> {
        let read = self.workers.data()?;
        self.inner.read(|inner| {
            let mut shown = (*read).clone();
            shown
                .workers
                .retain(|one| !inner.removed.contains(&one.worker_id));
            for worker in &mut shown.workers {
                if let Some(chosen) = inner.chosen.get(&worker.worker_id) {
                    lay_over(worker, chosen);
                }
            }
            Some(shown)
        })
    }

    pub fn opened(&self) -> Option<String> {
        self.inner.read(|inner| inner.opened.clone())
    }

    pub fn open(&self, computer: Option<&str>) {
        self.inner
            .update(|inner| inner.opened = computer.map(str::to_owned));
    }

    pub fn pairing(&self) -> bool {
        self.inner.read(|inner| inner.pairing)
    }

    pub fn pair(&self, open: bool) {
        self.inner.update(|inner| inner.pairing = open);
    }

    pub fn problems(&self) -> Vec<String> {
        self.inner
            .read(|inner| inner.failed.values().cloned().collect())
    }

    /// Keeps a change to a worker, shown already: until a read of its own, sent once the workspace took it, says what is
    /// kept. Refused, it goes back, and says why.
    fn keep(
        self: &Rc<Self>,
        worker_id: String,
        sent: impl Future<Output = Result<(), Failed>> + 'static,
        back: impl FnOnce(&mut Inner, &str) + 'static,
    ) {
        let at = self.made.get() + 1;
        self.made.set(at);
        self.inner.update(|inner| {
            inner.failed.remove(&worker_id);
        });
        let model = self.clone();
        self.scope.detach(async move {
            let done = sent.await;
            if let Err(failed) = &done {
                model.inner.update(|inner| {
                    inner.failed.insert(worker_id.clone(), failed.words());
                });
            }
            let read = model
                .workspace
                .calls()
                .call_in::<calls::GetWorkers>(NoPayload, Lane::Immediate)
                .await;
            // Another change was made meanwhile: it settles both.
            if model.made.get() != at && done.is_ok() {
                return;
            }
            if let Ok(read) = read {
                model
                    .workspace
                    .reads()
                    .set::<WorkspaceWorkers>(&keys::workers().key, move |_| Some(read));
            }
            model.inner.update(|inner| {
                if done.is_ok() {
                    inner.chosen.clear();
                } else {
                    back(inner, &worker_id);
                }
            });
        });
    }

    /// Sets how many tasks a worker runs at once; none goes back to its default.
    pub fn set_at_once(self: &Rc<Self>, worker_id: &str, count: Option<u32>) {
        let id = worker_id.to_owned();
        self.inner.update(|inner| {
            inner.chosen.entry(id.clone()).or_default().at_once = Some(count);
        });
        let payload = SetWorkerAgentsAtOncePayload {
            command_id: command_id(),
            count: count.and_then(|count| alike(&count)),
            worker_id: id.clone(),
            extra: Default::default(),
        };
        let sent = self
            .workspace
            .calls()
            .call::<calls::SetWorkerAgentsAtOnce>(payload);
        self.keep(
            id,
            async move { sent.await.map(|_| ()) },
            move |inner, id| {
                if let Some(chosen) = inner.chosen.get_mut(id)
                    && chosen.at_once == Some(count)
                {
                    chosen.at_once = None;
                }
            },
        );
    }

    /// Picks the projects a worker works on.
    pub fn set_projects(self: &Rc<Self>, worker_id: &str, project_ids: &[String]) {
        let id = worker_id.to_owned();
        let picked: Vec<WorkspaceWorkerProject> = self
            .projects()
            .into_iter()
            .filter(|(project, _)| project_ids.contains(project))
            .map(|(id, name)| WorkspaceWorkerProject {
                id,
                name,
                ..Default::default()
            })
            .collect();
        let payload = SetWorkerProjectsPayload {
            command_id: command_id(),
            project_ids: picked.iter().map(|project| project.id.clone()).collect(),
            worker_id: id.clone(),
            extra: Default::default(),
        };
        self.inner.update(|inner| {
            inner.chosen.entry(id.clone()).or_default().projects = Some(picked.clone());
        });
        let sent = self
            .workspace
            .calls()
            .call::<calls::SetWorkerProjects>(payload);
        self.keep(
            id,
            async move { sent.await.map(|_| ()) },
            move |inner, id| {
                if let Some(chosen) = inner.chosen.get_mut(id)
                    && chosen.projects.as_ref() == Some(&picked)
                {
                    chosen.projects = None;
                }
            },
        );
    }

    /// Takes a worker out of the workspace: off the list at once, back on it with why where the workspace refuses.
    pub fn remove(self: &Rc<Self>, worker_id: &str) {
        let id = worker_id.to_owned();
        self.inner.update(|inner| {
            inner.opened = None;
            inner.removed.push(id.clone());
        });
        let sent = self
            .workspace
            .calls()
            .call::<calls::RemoveWorker>(RemoveWorkerPayload {
                command_id: command_id(),
                worker_id: id.clone(),
                extra: Default::default(),
            });
        self.keep(id, async move { sent.await.map(|_| ()) }, |inner, id| {
            inner.removed.retain(|one| one != id);
        });
    }
}

/// A worker with what the person chose for it.
fn lay_over(worker: &mut WorkspaceWorker, chosen: &Chosen) {
    if let Some(projects) = &chosen.projects {
        worker.projects.clone_from(projects);
    }
    if let (Some(own), Some(at_once)) = (chosen.at_once, &worker.at_once) {
        let mut next = serde_json::to_value(at_once).unwrap_or_default();
        next["count"] = own.map_or_else(|| next["machine"]["count"].clone(), |own| json!(own));
        next["own"] = json!(own);
        if let Ok(next) = serde_json::from_value(next) {
            worker.at_once = Some(next);
        }
    }
}
