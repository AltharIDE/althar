//! What the person changes of the workspace's workers (`useWorkers.ts`): one taken out, the projects one works on, and
//! how many tasks one runs at once. Each shows at once, over every read until a read made after the workspace kept it
//! lands, which says what the workspace has from then on, whether that is the choice or a later one made elsewhere. A
//! read from before moves nothing back. Each worker's apart: where its latest change can't be kept, it goes back to what
//! the workspace has, read again, with a line; a change to another worker meanwhile hides nothing.

use std::collections::BTreeMap;
use std::rc::Rc;

use althar_client::reads::keys;
use althar_client::{Failed, Workspace, command_id};
use althar_contract::{
    Lane, NoPayload, RemoveWorkerPayload, SetWorkerAgentsAtOncePayload, SetWorkerProjectsPayload,
    WorkspaceWorker, WorkspaceWorkerProject, WorkspaceWorkers, calls,
};
use althar_words::words;
use futures_lite::future::{BoxedLocal, FutureExt};

use crate::model::{Scope, State};

/// How soon a confirming read that failed is tried again, in milliseconds, doubling up to the last.
const FIRST: u64 = 1_000;
const MOST: u64 = 30_000;

/// What of a worker is changed: one change of each at a time counts, the latest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum What {
    Removed,
    Projects,
    AtOnce,
}

#[derive(Clone, Debug)]
enum Change {
    Removed,
    Projects(Vec<WorkspaceWorkerProject>),
    /// Its own number; none goes back to its default.
    AtOnce(Option<i64>),
}

impl Change {
    fn what(&self) -> What {
        match self {
            Change::Removed => What::Removed,
            Change::Projects(_) => What::Projects,
            Change::AtOnce(_) => What::AtOnce,
        }
    }

    /// The worker with this change shown; none where it was taken out.
    fn over(&self, mut worker: WorkspaceWorker) -> Option<WorkspaceWorker> {
        match self {
            Change::Removed => return None,
            Change::Projects(projects) => worker.projects.clone_from(projects),
            Change::AtOnce(own) => {
                if let Some(at_once) = &mut worker.at_once {
                    at_once.own = *own;
                    at_once.count = own.unwrap_or(at_once.machine.count);
                }
            }
        }
        Some(worker)
    }
}

type Key = (String, What);

#[derive(Default)]
struct Inner {
    /// The changes on their way, each with its place among them, so only the latest of a worker's counts.
    held: BTreeMap<Key, (u64, Change)>,
    failed: BTreeMap<Key, String>,
    made: u64,
}

pub struct WorkerPresses {
    workspace: Rc<Workspace>,
    state: State<Inner>,
    scope: Scope,
}

impl WorkerPresses {
    pub fn new(workspace: Rc<Workspace>, scope: &Scope) -> WorkerPresses {
        WorkerPresses {
            workspace,
            state: State::new(Inner::default(), scope),
            scope: scope.clone(),
        }
    }

    /// The workers as read, each change still on its way shown over what the read says.
    pub fn over(&self, workers: &WorkspaceWorkers) -> WorkspaceWorkers {
        self.state.read(|state| {
            let mut shown = workers.clone();
            shown.workers = shown
                .workers
                .into_iter()
                .filter_map(|worker| {
                    let id = worker.worker_id.clone();
                    (state.held.iter())
                        .filter(|((of, _), _)| *of == id)
                        .try_fold(worker, |worker, (_, (_, change))| change.over(worker))
                })
                .collect();
            shown
        })
    }

    /// The latest changes that couldn't be kept, each with why.
    pub fn failed(&self) -> Vec<(String, What, String)> {
        self.state.read(|state| {
            (state.failed.iter())
                .map(|((id, what), why)| (id.clone(), *what, why.clone()))
                .collect()
        })
    }

    /// Takes a worker out of the workspace.
    pub fn remove(&self, worker_id: &str) {
        let sent = self
            .workspace
            .calls()
            .call::<calls::RemoveWorker>(RemoveWorkerPayload {
                command_id: command_id(),
                worker_id: worker_id.to_owned(),
                extra: Default::default(),
            });
        self.press(worker_id, Change::Removed, sent);
    }

    /// Picks the projects a worker works on.
    pub fn set_projects(&self, worker_id: &str, projects: Vec<(String, String)>) {
        let sent =
            self.workspace
                .calls()
                .call::<calls::SetWorkerProjects>(SetWorkerProjectsPayload {
                    command_id: command_id(),
                    project_ids: projects.iter().map(|(id, _)| id.clone()).collect(),
                    worker_id: worker_id.to_owned(),
                    extra: Default::default(),
                });
        let projects = projects
            .into_iter()
            .map(|(id, name)| WorkspaceWorkerProject {
                id,
                name,
                extra: Default::default(),
            })
            .collect();
        self.press(worker_id, Change::Projects(projects), sent);
    }

    /// Sets how many tasks a worker runs at once; none goes back to its default.
    pub fn set_at_once(&self, worker_id: &str, count: Option<u32>) {
        let count = count.map(i64::from);
        let sent = self.workspace.calls().call::<calls::SetWorkerAgentsAtOnce>(
            SetWorkerAgentsAtOncePayload {
                command_id: command_id(),
                count,
                worker_id: worker_id.to_owned(),
                extra: Default::default(),
            },
        );
        self.press(worker_id, Change::AtOnce(count), sent);
    }

    fn press(&self, worker_id: &str, change: Change, sent: BoxedLocal<Result<(), Failed>>) {
        let key = (worker_id.to_owned(), change.what());
        let at = self.state.update(|state| {
            state.made += 1;
            state.failed.remove(&key);
            state.held.insert(key.clone(), (state.made, change));
            state.made
        });
        let (workspace, state, scope) = (
            self.workspace.clone(),
            self.state.clone(),
            self.scope.clone(),
        );
        self.scope.detach(
            async move {
                let latest = |state: &State<Inner>| {
                    state.read(|state| state.held.get(&key).is_some_and(|(of, _)| *of == at))
                };
                let answer = sent.await;
                if !latest(&state) {
                    return;
                }
                if let Err(failed) = answer {
                    let why = failed.words();
                    let t = words().app.connections.workers;
                    let why = if why.is_empty() {
                        match key.1 {
                            What::Removed => t.remove_failed,
                            What::Projects => t.projects_failed,
                            What::AtOnce => t.at_once_failed,
                        }
                        .to_owned()
                    } else {
                        why
                    };
                    state.update(|state| {
                        state.held.remove(&key);
                        state.failed.insert(key.clone(), why);
                    });
                    (workspace.reads()).refetch(&keys::workers().key, Lane::Immediate);
                    return;
                }
                // Kept: a read of its own, sent now, and only its answer lets the change go.
                let mut wait = FIRST;
                while latest(&state) {
                    let read = workspace.calls().call::<calls::GetWorkers>(NoPayload).await;
                    if let Ok(workers) = read {
                        if latest(&state) {
                            (workspace.reads())
                                .set::<WorkspaceWorkers>(&keys::workers().key, move |_| {
                                    Some(workers)
                                });
                            state.update(|state| state.held.remove(&key));
                        }
                        return;
                    }
                    scope.sleep(wait).await;
                    wait = (wait * 2).min(MOST);
                }
            }
            .boxed_local(),
        );
    }
}
