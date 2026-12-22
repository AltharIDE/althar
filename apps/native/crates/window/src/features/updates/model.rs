//! What the bar's Updates are made of (`features/updates/BarUpdates.tsx`, `shared/window/useUpdate.ts`): Althar's own
//! update as the shell says it, the window's workspace's, where that's another computer, and the workspace's workers, read once a minute, and every few seconds while an update
//! of theirs is asked for or under way.

use std::rc::Rc;

use althar_client::Workspace;
#[cfg(feature = "views")]
use althar_client::elsewhere::model::newer;
use althar_client::reads::cache::Watch;
use althar_client::reads::keys;
use althar_contract::{Lane, WorkspaceWorkers};
#[cfg(feature = "views")]
use althar_kit_screens::update_workspace::WorkspaceUpdateOffer;

use super::hidden::{Kind, hidden_at, hide};
#[cfg(feature = "views")]
use crate::features::workspaces::updating::WorkspaceUpdating;
use crate::host::{Hosted, UpdateGlance};
use crate::model::{Scope, State, Task};
use crate::shared::computers::worker_release::WorkerRelease;
use crate::shared::computers::worker_updates::{
    UpdatingWorker, WorkerUpdates, updating, updating_workers_of,
};
use crate::state::Saved;

/// The workers are read this often for their updates, in milliseconds, and this often while one is under way.
const QUIET: u64 = 60_000;
const WATCHING: u64 = 3_000;
/// How long the bar says where updates put aside still are.
const STILL: u64 = 4_000;

#[cfg(feature = "views")]
/// The update of the window's workspace, as the bar's row says it.
pub struct Home {
    pub name: String,
    /// The newest release published, where it's newer than the one it runs.
    pub newest: Option<String>,
    pub offer: WorkspaceUpdateOffer,
    pub asking: bool,
    pub updating: Rc<WorkspaceUpdating>,
}

pub struct UpdatesModel {
    host: Hosted,
    saved: Saved,
    scope: Scope,
    workers: Rc<Watch<WorkspaceWorkers>>,
    pub updates: WorkerUpdates,
    release: WorkerRelease,
    #[cfg(feature = "views")]
    /// The update of the window's workspace, where that's another computer, and the release it runs.
    home: State<Option<(Rc<WorkspaceUpdating>, String)>>,
    #[cfg(feature = "views")]
    /// Its restart stops its tasks: the row asks first.
    asking: State<bool>,
    /// The update last put aside with none left, said for a moment.
    still: State<Option<Kind>>,
    /// A check asked for here is under way.
    checking: State<bool>,
    _hearing: Rc<Scope>,
    _host: Rc<dyn Fn()>,
    polling: State<Option<Task>>,
}

impl UpdatesModel {
    pub fn new(
        workspace: Rc<Workspace>,
        host: Hosted,
        saved: Saved,
        scope: &Scope,
    ) -> UpdatesModel {
        let told = scope.clone();
        let workers = workspace
            .reads()
            .watch(&keys::workers(), true, move || told.changed());
        let updates = WorkerUpdates::of(&workspace);
        let told = scope.clone();
        let hearing: Rc<dyn Fn()> = Rc::new(move || told.changed());
        host.hear_update(Rc::downgrade(&hearing));
        let model = UpdatesModel {
            _hearing: updates.hear(scope),
            _host: hearing,
            updates,
            release: WorkerRelease::new(host.workers(), scope),
            #[cfg(feature = "views")]
            home: State::new(None, scope),
            #[cfg(feature = "views")]
            asking: State::new(false, scope),
            still: State::new(None, scope),
            checking: State::new(false, scope),
            polling: State::new(None, scope),
            workers: Rc::new(workers),
            host,
            saved,
            scope: scope.clone(),
        };
        model.poll(&workspace);
        model
    }

    fn poll(&self, workspace: &Rc<Workspace>) {
        let (reads, scope) = (workspace.reads().clone(), self.scope.clone());
        let workers = Rc::downgrade(&self.workers);
        let polling = self.scope.spawn(async move {
            let mut waited = 0;
            loop {
                scope.sleep(WATCHING).await;
                waited += WATCHING;
                let Some(workers) = workers.upgrade() else {
                    return;
                };
                if waited >= QUIET || updating(workers.data().as_deref()) {
                    waited = 0;
                    reads.refetch(workers.key(), Lane::Background);
                }
            }
        });
        self.polling.set(Some(polling));
    }

    /// The window is on the workspace, or no longer is: then nothing is read for it.
    pub fn set_shown(&self, shown: bool, workspace: &Rc<Workspace>) {
        self.workers.set_shown(shown);
        if shown && self.polling.read(Option::is_none) {
            self.poll(workspace);
        } else if !shown {
            self.polling.update_if(|polling| polling.take().is_some());
        }
    }

    /// Althar's own update; none where the app doesn't update itself.
    pub fn app(&self) -> Option<UpdateGlance> {
        self.host.update()
    }

    pub fn restart(&self) {
        self.scope.detach(self.host.restart_into_update());
    }

    #[cfg(feature = "views")]
    /// The window's workspace is another computer's, on `release`: whether a newer one is out is asked, and, where it
    /// is, what updating would change.
    pub fn look_home(&self, updating: &Rc<WorkspaceUpdating>, release: &str) {
        let known = self.home.read(|home| {
            (home.as_ref()).is_some_and(|(was, at)| Rc::ptr_eq(was, updating) && at == release)
        });
        if !known {
            self.home.set(Some((updating.clone(), release.to_owned())));
            self.asking.set(false);
        }
        updating.look_released();
        if updating
            .newest()
            .is_some_and(|newest| newer(&newest, release))
        {
            updating.look();
        }
    }

    #[cfg(feature = "views")]
    /// The window's workspace's update, where that's another computer.
    pub fn home(&self) -> Option<Home> {
        let (updating, release) = self.home.cloned()?;
        Some(Home {
            name: updating.name()?,
            newest: updating.newest().filter(|newest| newer(newest, &release)),
            offer: updating.offer(&release),
            asking: *self.asking.get(),
            updating,
        })
    }

    #[cfg(feature = "views")]
    /// Its press: a busy workspace is asked about first, in the row.
    pub fn ask_home(&self, asking: bool) {
        self.asking.set(asking);
    }

    /// The release the workspace's workers are brought to.
    pub fn newest(&self) -> Option<String> {
        self.release.of(self.workers.data().as_deref())
    }

    pub fn workers(&self) -> Vec<UpdatingWorker> {
        updating_workers_of(
            self.workers.data().as_deref(),
            self.newest().as_deref(),
            &self.updates.said(),
        )
    }

    /// The release `kind`'s update is to: what putting it aside is kept by.
    fn version(&self, kind: Kind) -> String {
        match kind {
            Kind::App => self.app().and_then(|glance| glance.ready),
            #[cfg(feature = "views")]
            Kind::Workspace => self.home().and_then(|home| home.updating.newest()),
            #[cfg(not(feature = "views"))]
            Kind::Workspace => None,
            Kind::Workers => self.newest(),
        }
        .unwrap_or_default()
    }

    /// Whether an update was put aside at the release it offers now.
    pub fn hidden(&self, kind: Kind) -> bool {
        hidden_at(&self.saved, kind).is_some_and(|at| at == self.version(kind))
    }

    /// Puts an update aside until its next release; the `last` one left, the bar says for a moment where it still is.
    pub fn hide(&self, kind: Kind, last: bool) {
        hide(&self.saved, kind, &self.version(kind));
        self.still.set(last.then_some(kind));
        if last {
            let (scope, still) = (self.scope.clone(), self.still.clone());
            self.scope.detach(async move {
                scope.sleep(STILL).await;
                still.update_if(|still| still.take().is_some());
            });
        }
    }

    pub fn still(&self) -> Option<Kind> {
        *self.still.get()
    }

    pub fn checking(&self) -> bool {
        *self.checking.get()
    }

    /// Checks for a newer Althar now, as the app menu does; one check at a time.
    pub fn check(&self) {
        if self.checking() {
            return;
        }
        self.checking.set(true);
        let (looking, checking) = (self.host.check_update(), self.checking.clone());
        self.scope.detach(async move {
            looking.await;
            checking.set(false);
        });
    }
}
