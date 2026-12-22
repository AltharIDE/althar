//! A project's workers as the workspace lists them now (`useProjectWorkersRead`), read again every few seconds while a
//! view shows them: how they stand moves without the workspace saying.

use std::cell::Cell;
use std::rc::Rc;

use althar_client::Workspace;
use althar_client::reads::{Watch, keys};
use althar_contract::{Lane, ProjectWorker};

use crate::model::Scope;

const AGAIN: u64 = 5_000;

struct Inner {
    workspace: Rc<Workspace>,
    project_id: String,
    watch: Watch<Vec<ProjectWorker>>,
    shown: Cell<bool>,
    polling: Cell<bool>,
    scope: Scope,
}

/// Clones are the same.
#[derive(Clone)]
pub struct ProjectWorkers(Rc<Inner>);

impl ProjectWorkers {
    pub fn new(workspace: Rc<Workspace>, project_id: &str, scope: &Scope) -> ProjectWorkers {
        let told = scope.clone();
        ProjectWorkers(Rc::new(Inner {
            watch: workspace
                .reads()
                .watch(&keys::project_workers(project_id), false, move || {
                    told.changed()
                }),
            workspace,
            project_id: project_id.to_owned(),
            shown: Cell::new(false),
            polling: Cell::new(false),
            scope: scope.clone(),
        }))
    }

    pub fn project_id(&self) -> &str {
        &self.0.project_id
    }

    pub fn set_shown(&self, shown: bool) {
        if self.0.shown.replace(shown) == shown {
            return;
        }
        self.0.watch.set_shown(shown);
        if !shown || self.0.polling.replace(true) {
            return;
        }
        let (weak, scope) = (Rc::downgrade(&self.0), self.0.scope.clone());
        self.0.scope.detach(async move {
            loop {
                scope.sleep(AGAIN).await;
                let Some(inner) = weak.upgrade() else { return };
                if !inner.shown.get() {
                    inner.polling.set(false);
                    return;
                }
                let key = keys::project_workers(&inner.project_id).key;
                inner.workspace.reads().refetch(&key, Lane::Background);
            }
        });
    }

    /// As last read: none before it was.
    pub fn list(&self) -> Option<Rc<Vec<ProjectWorker>>> {
        self.0.watch.data()
    }

    /// The latest read of them failed: they are as they stood before it.
    pub fn failed(&self) -> bool {
        self.0.watch.failed().is_some()
    }
}
