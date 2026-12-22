//! A worker's update, as the window offers and runs it (`shared/computers/workerUpdates.ts`): the release its workspace
//! brings its workers to (`WorkspaceWorkers.release`), each worker's release against it, and what its workspace says of
//! its update (`WorkspaceWorker.update`).
//!
//! What the person pressed shows at once and holds, by worker, until a read the workspace answered after taking it says
//! so: a read that left before it can't put Update or Cancel back meanwhile. Where the workspace refuses an update, that
//! worker's update says why until it's asked again; a Cancel too late says so on the update under way.
//!
//! Not ported: the newest worker release published, for an older workspace that names none (`host.workers.release`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use althar_client::elsewhere::model::newer;
use althar_client::reads::keys;
use althar_client::{Workspace, command_id};
use althar_contract::{
    CancelWorkerUpdatePayload, Lane, UpdateWorkerPayload, WorkerUpdate, WorkerUpdateAsked,
    WorkerUpdateStarted, WorkerUpdateWaitWhy, WorkspaceWorker, WorkspaceWorkerBehind,
    WorkspaceWorkerTask, WorkspaceWorkers, calls,
};
use althar_words::words;
use futures_lite::future::FutureExt;

use crate::features::project::worker_placement::worker_name_of;
use crate::model::Scope;

/// How soon a confirming read that failed is tried again, in milliseconds, doubling up to the last.
const FIRST: u64 = 1_000;
const MOST: u64 = 30_000;

/// How far a worker's running update has got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Starting,
    Restarting,
}

/// What of its workspace's a worker's update waits for: a task, by its title, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wait {
    pub title: String,
    pub why: WorkerUpdateWaitWhy,
}

/// Where a worker's update stands, as the window shows it.
// kit: setup/WorkerUpdateView once the kit is a dependency without GPUI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateView {
    Offer {
        to: String,
        from: Option<String>,
    },
    ByItself {
        to: String,
    },
    AfterTask {
        to: String,
        waits_for: Vec<Wait>,
        /// Whether Update anyway can move it sooner.
        anyway: bool,
        busy: bool,
    },
    WhenOnline {
        to: String,
    },
    Running {
        to: String,
        step: Step,
        note: Option<String>,
    },
    Done {
        version: String,
    },
    Failed {
        to: String,
        message: String,
    },
}

/// A worker, as its update needs it.
// kit: setup/UpdatingWorker once the kit is a dependency without GPUI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdatingWorker {
    pub id: String,
    pub name: String,
    pub tasks: Vec<String>,
    pub update: Option<UpdateView>,
}

/// An update asked, asked anyway, or taken back: held until a read the workspace answered after taking it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intent {
    Update,
    Anyway,
    Cancel,
}

/// What was pressed, and what the workspace refused, by worker.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said {
    /// Pressed, and not yet confirmed by a fresh read.
    pub intents: HashMap<String, Intent>,
    /// Why the workspace refused to ask a worker, as it said: until it's asked again.
    pub refused: HashMap<String, String>,
    /// A Cancel the workspace refused, as the update had started: said on it until it ends, or the next press.
    pub cancel_refused: HashMap<String, String>,
}

/// The tasks at work on a worker.
pub fn tasks_of(worker: &WorkspaceWorker) -> Vec<&WorkspaceWorkerTask> {
    match &worker.tasks {
        Some(tasks) => tasks.iter().collect(),
        None => worker.task.iter().collect(),
    }
}

/// A worker as the window names it: as the person added it, where they did; else by its system and the end of its id.
pub fn name_of(worker: &WorkspaceWorker) -> String {
    worker.name.clone().unwrap_or_else(|| {
        worker_name_of(
            &worker.worker_id,
            worker.capacity.as_ref().map(|capacity| capacity.platform),
        )
    })
}

/// A worker as a read says it, with what was pressed and not yet confirmed laid over: an update asked shows asked where
/// the read doesn't yet say it's under way; one taken back shows none where the read still has it asked.
fn with_intent(worker: &WorkspaceWorker, intent: Option<Intent>) -> WorkspaceWorker {
    let update = &worker.update;
    let started = matches!(update, Some(WorkerUpdate::Started(_)));
    let held = matches!(
        update,
        Some(WorkerUpdate::Asked(_) | WorkerUpdate::Waiting(_))
    );
    let update = match intent {
        Some(Intent::Update) if !started && !held => {
            Some(WorkerUpdate::Asked(WorkerUpdateAsked::default()))
        }
        // Anyway: told now, whatever runs there.
        Some(Intent::Anyway) if !started => {
            Some(WorkerUpdate::Started(WorkerUpdateStarted::default()))
        }
        Some(Intent::Cancel) if held => None,
        _ => update.clone(),
    };
    WorkspaceWorker {
        update,
        ..worker.clone()
    }
}

/// Where a worker's update stands, as the window shows it: none where it runs the newest and none was asked for, or
/// neither its release nor the newest is known.
pub fn worker_update_of(
    worker: &WorkspaceWorker,
    newest: Option<&str>,
    refused: Option<&str>,
    cancel_refused: Option<&str>,
) -> Option<UpdateView> {
    // Behind the newest release; where it doesn't say its own, behind its workspace's, as one its workspace serves a
    // version behind is. One turned away for its release isn't connected, and its reach says to update it.
    let behind = newest.is_some_and(|newest| match &worker.release {
        None => worker.connected && worker.behind == Some(WorkspaceWorkerBehind::Worker),
        Some(release) => newer(newest, release),
    });
    let to = newest
        .or(worker.release.as_deref())
        .unwrap_or_default()
        .to_owned();
    // Update anyway moves only a worker whose updater can: an older one's waits for its runs whatever it's told.
    let anyway = worker.takes_named_release == Some(true);
    if let Some(refused) = refused {
        return Some(UpdateView::Failed {
            to,
            message: refused.to_owned(),
        });
    }
    let after = |to, waits_for, busy| UpdateView::AfterTask {
        to,
        waits_for,
        anyway,
        busy,
    };
    Some(match &worker.update {
        // Asked and not yet told, or told and waiting: nothing is got until its updater runs, so it never shows as
        // getting, and Update anyway moves it now.
        Some(WorkerUpdate::Asked(_) | WorkerUpdate::Waiting(_)) if !worker.connected => {
            UpdateView::WhenOnline { to }
        }
        Some(WorkerUpdate::Asked(_)) => after(to, Vec::new(), false),
        Some(WorkerUpdate::Waiting(waiting)) => {
            let waits_for: Vec<Wait> = waiting
                .r#for
                .iter()
                .flatten()
                .map(|wait| Wait {
                    title: wait.title.clone(),
                    why: wait.why.clone(),
                })
                .collect();
            // Where it knows none of its workspace's it waits for, something still runs on it.
            let busy = waits_for.is_empty() && tasks_of(worker).is_empty();
            after(to, waits_for, busy)
        }
        // Told: gone from its workspace while its updater restarts it.
        Some(WorkerUpdate::Started(_)) => UpdateView::Running {
            to,
            step: if worker.connected {
                Step::Starting
            } else {
                Step::Restarting
            },
            note: cancel_refused.map(str::to_owned),
        },
        Some(WorkerUpdate::Done(done)) => UpdateView::Done {
            version: done.version.clone(),
        },
        Some(WorkerUpdate::Failed(failed)) => UpdateView::Failed {
            to,
            message: failed.message.clone(),
        },
        Some(WorkerUpdate::Current(_)) => {
            if !behind {
                return None;
            }
            UpdateView::Failed {
                to,
                message: words().app.connections.worker_updates.none_newer.to_owned(),
            }
        }
        None => {
            if !behind {
                return None;
            }
            if worker.updates_on_request == Some(true) {
                UpdateView::Offer {
                    to,
                    from: worker.release.clone(),
                }
            } else {
                UpdateView::ByItself { to }
            }
        }
    })
}

/// Where a worker's update stands, with what was pressed and not yet confirmed laid over what the read says.
pub fn updated_of(
    worker: &WorkspaceWorker,
    newest: Option<&str>,
    said: &Said,
) -> Option<UpdateView> {
    let id = &worker.worker_id;
    worker_update_of(
        &with_intent(worker, said.intents.get(id).copied()),
        newest,
        said.refused.get(id).map(String::as_str),
        said.cancel_refused.get(id).map(String::as_str),
    )
}

/// The workspace's workers as their updates need them.
pub fn updating_workers_of(
    workers: Option<&WorkspaceWorkers>,
    newest: Option<&str>,
    said: &Said,
) -> Vec<UpdatingWorker> {
    workers
        .map(|workers| &workers.workers)
        .into_iter()
        .flatten()
        .map(|worker| {
            let id = &worker.worker_id;
            UpdatingWorker {
                name: name_of(worker),
                tasks: tasks_of(worker)
                    .iter()
                    .map(|task| task.title.clone())
                    .collect(),
                update: updated_of(worker, newest, said),
                id: id.clone(),
            }
        })
        .collect()
}

/// Whether any worker's update is asked for or under way: its workspace is read more often then.
pub fn updating(workers: Option<&WorkspaceWorkers>) -> bool {
    workers.is_some_and(|workers| {
        workers.workers.iter().any(|one| {
            matches!(
                one.update,
                Some(WorkerUpdate::Asked(_) | WorkerUpdate::Started(_) | WorkerUpdate::Waiting(_))
            )
        })
    })
}

#[derive(Default)]
struct Inner {
    said: Said,
    /// Each worker's last press, by a number of its own: a confirmation for an earlier one lets nothing go.
    presses: HashMap<String, u64>,
    count: u64,
    heard: Vec<Weak<Scope>>,
}

/// The updates pressed for in a workspace, the same for everything in the window that shows them.
#[derive(Clone)]
pub struct WorkerUpdates {
    workspace: Weak<Workspace>,
    inner: Rc<RefCell<Inner>>,
}

thread_local! {
    static SHARED: RefCell<Vec<WorkerUpdates>> = const { RefCell::new(Vec::new()) };
}

impl WorkerUpdates {
    pub fn of(workspace: &Rc<Workspace>) -> WorkerUpdates {
        SHARED.with(|shared| {
            let mut shared = shared.borrow_mut();
            shared.retain(|one| one.workspace.strong_count() > 0);
            if let Some(one) = shared
                .iter()
                .find(|one| Weak::ptr_eq(&one.workspace, &Rc::downgrade(workspace)))
            {
                return one.clone();
            }
            let one = WorkerUpdates {
                workspace: Rc::downgrade(workspace),
                inner: Rc::default(),
            };
            shared.push(one.clone());
            one
        })
    }

    /// Tells `scope` as what was pressed changes, while what this gives is held.
    #[must_use]
    pub fn hear(&self, scope: &Scope) -> Rc<Scope> {
        let held = Rc::new(scope.clone());
        self.inner.borrow_mut().heard.push(Rc::downgrade(&held));
        held
    }

    pub fn said(&self) -> Said {
        self.inner.borrow().said.clone()
    }

    fn change(&self, change: impl FnOnce(&mut Said)) {
        let heard: Vec<Rc<Scope>> = {
            let mut inner = self.inner.borrow_mut();
            change(&mut inner.said);
            inner.heard.retain(|scope| scope.strong_count() > 0);
            inner.heard.iter().filter_map(Weak::upgrade).collect()
        };
        for scope in heard {
            scope.changed();
        }
    }

    fn press(&self, worker_id: &str) -> u64 {
        let mut inner = self.inner.borrow_mut();
        inner.count += 1;
        let at = inner.count;
        inner.presses.insert(worker_id.to_owned(), at);
        at
    }

    fn latest(&self, worker_id: &str, at: u64) -> bool {
        self.inner.borrow().presses.get(worker_id) == Some(&at)
    }

    /// Asks these workers to update: each shows asked at once; `anyway`, under way at once, what runs there stopping.
    /// One the workspace refuses says why.
    pub fn update(&self, worker_ids: &[String], anyway: bool) {
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        self.change(|said| {
            for id in worker_ids {
                let intent = if anyway {
                    Intent::Anyway
                } else {
                    Intent::Update
                };
                said.intents.insert(id.clone(), intent);
                said.refused.remove(id);
                said.cancel_refused.remove(id);
            }
        });
        for id in worker_ids {
            let (at, updates, id) = (self.press(id), self.clone(), id.clone());
            let sent = workspace
                .calls()
                .call::<calls::UpdateWorker>(UpdateWorkerPayload {
                    anyway: anyway.then_some(true),
                    command_id: command_id(),
                    worker_id: id.clone(),
                    extra: Default::default(),
                });
            workspace.runtime().spawn.spawn(
                async move {
                    if let Err(failed) = sent.await {
                        let why = failed.words();
                        updates.change(|said| {
                            said.refused.insert(id.clone(), why);
                        });
                    }
                    updates.confirm(id, at).await;
                }
                .boxed_local(),
            );
        }
    }

    /// Takes back an update asked of a worker that hasn't started: at once, back with why where the workspace refuses.
    pub fn cancel(&self, worker_id: &str) {
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        let id = worker_id.to_owned();
        self.change(|said| {
            said.intents.insert(id.clone(), Intent::Cancel);
            said.cancel_refused.remove(&id);
        });
        let (at, updates) = (self.press(&id), self.clone());
        let sent = workspace
            .calls()
            .call::<calls::CancelWorkerUpdate>(CancelWorkerUpdatePayload {
                command_id: command_id(),
                worker_id: id.clone(),
                extra: Default::default(),
            });
        workspace.runtime().spawn.spawn(
            async move {
                if sent.await.is_err() {
                    // Told already: it goes on, and says so where Cancel was pressed.
                    let why = words().app.connections.worker_updates.cancel_refused;
                    updates.change(|said| {
                        said.intents.remove(&id);
                        said.cancel_refused.insert(id.clone(), why.to_owned());
                    });
                }
                updates.confirm(id, at).await;
            }
            .boxed_local(),
        );
    }

    /// The workspace took a press, or refused it: a read of its own, sent now, and only its answer lets the press go.
    /// Where it fails, as on a dropped connection, the press holds and it's read again, more slowly each time. Pressed
    /// again since, that press settles itself.
    async fn confirm(&self, worker_id: String, at: u64) {
        let mut wait = FIRST;
        while self.latest(&worker_id, at) {
            let Some(workspace) = self.workspace.upgrade() else {
                return;
            };
            let read = workspace
                .calls()
                .call_in::<calls::GetWorkers>(althar_contract::NoPayload, Lane::Immediate)
                .await;
            if let Ok(workers) = read {
                if self.latest(&worker_id, at) {
                    workspace
                        .reads()
                        .set::<WorkspaceWorkers>(&keys::workers().key, move |_| Some(workers));
                    self.change(|said| {
                        said.intents.remove(&worker_id);
                    });
                }
                return;
            }
            let sleeping = workspace.runtime().clock.sleep(wait);
            drop(workspace);
            sleeping.await;
            wait = (wait * 2).min(MOST);
        }
    }
}
