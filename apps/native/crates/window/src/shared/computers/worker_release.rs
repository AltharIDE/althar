//! The release a workspace's workers are brought to (`useWorkerRelease` in `workerUpdates.ts`): the workspace's own, as it
//! says it; from an older workspace, which names none, the newest published, where the app can find it. Asked for only
//! where it is wanted, and again every half an hour while it is.

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::elsewhere::model::WorkerReleaseState;
use althar_contract::WorkspaceWorkers;

use super::worker_host::WorkersHost;
use crate::model::{Scope, State, Task};

const AGAIN: u64 = 30 * 60_000;

pub struct WorkerRelease {
    host: Option<Rc<dyn WorkersHost>>,
    newest: State<Option<String>>,
    asking: RefCell<Option<Task>>,
    scope: Scope,
}

impl WorkerRelease {
    pub fn new(host: Option<Rc<dyn WorkersHost>>, scope: &Scope) -> WorkerRelease {
        WorkerRelease {
            host,
            newest: State::new(None, scope),
            asking: RefCell::default(),
            scope: scope.clone(),
        }
    }

    /// The release for the workers as last read; the newest published is asked for where only it can say. None where
    /// neither is known.
    pub fn of(&self, workers: Option<&WorkspaceWorkers>) -> Option<String> {
        let workers = workers?;
        if let Some(named) = &workers.release {
            self.asking.take();
            return Some(named.clone());
        }
        if (workers.workers.iter()).any(|one| one.release.is_some() || one.connected) {
            self.ask();
        } else {
            self.asking.take();
        }
        self.newest.cloned()
    }

    fn ask(&self) {
        let Some(host) = self.host.clone().filter(|_| self.asking.borrow().is_none()) else {
            return;
        };
        let (newest, scope) = (self.newest.clone(), self.scope.clone());
        let asking = self.scope.spawn(async move {
            loop {
                // What can't be found out leaves what was found before.
                if let Ok(found) = host.release(false).await {
                    newest.set(match found {
                        WorkerReleaseState::Ready { version, .. } => Some(version),
                        WorkerReleaseState::None { .. } => None,
                    });
                }
                scope.sleep(AGAIN).await;
            }
        });
        *self.asking.borrow_mut() = Some(asking);
    }
}
