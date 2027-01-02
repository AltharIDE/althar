//! A task's folder closing on its worker, as its task moves off it or settles, and what each worker is told to keep
//! (`closeFolder`, `settleFolders` and `tellKeeps`, packages/runtime/src/api/workerWorkspace/execution.ts).

use std::time::Duration;

use futures_util::future::join_all;

use super::Execution;
use super::holds::Hold;
use crate::runs::pool::Pool;
use crate::runs::settled::Refused;
use crate::runs::state::TaskFolder;

/// How long a move waits for what is starting in a task's folder to start, so it stops that too.
const STARTS_FOR: Duration = Duration::from_secs(30);
const STARTS_EVERY: Duration = Duration::from_millis(50);

/// How often a worker is told again which folders to keep, where its connection went before it said which it let go, and how soon.
const TOLD_AGAIN: usize = 5;
const TOLD_AGAIN_AFTER: Duration = Duration::from_secs(1);

/// How a task's folder closed on its worker for a move.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClosedFolder {
    /// How many commands and agents it stopped there.
    pub stopped: usize,
    /// It is still open, with work something there may have changed since it was last pushed: nothing runs there now, so a push takes
    /// all of it, and the folder closes as it is asked again.
    pub again: bool,
}

/// What holds a task's folder on a worker now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldFolder {
    pub folder_id: String,
    pub agents: usize,
    pub commands: usize,
}

impl Execution {
    /// What holds the first task folder open on a worker.
    pub fn held(&self, worker_id: &str) -> Option<HeldFolder> {
        let first = self.holds_on(worker_id).into_iter().next()?;
        let (agents, commands) = self.counts(&first)?;
        Some(HeldFolder {
            folder_id: first.folder_id.clone(),
            agents,
            commands,
        })
    }

    /// Closes a task's folder on a worker it moves off: nothing opens it there again until [`Self::unbars`]. All that runs in it stops,
    /// each confirmed by the worker, and its work was all pushed; or it is refused, and the folder stays there with it. `from_last_push`,
    /// as the person said, it closes without that while its worker is away.
    pub async fn closes_folder(
        &self,
        worker_id: &str,
        worktree: &str,
        from_last_push: bool,
    ) -> Result<ClosedFolder, Refused> {
        // Not while the task opens there: an opening under way finishes first, and then sees it moved.
        let closes = async {
            {
                let mut holds = self.holds();
                let one = (worker_id.to_owned(), worktree.to_owned());
                holds.barred.insert(one);
                *holds.moves.entry(worktree.to_owned()).or_default() += 1;
            }
            let found = self.found(worktree);
            let Some(found) = found.filter(|found| found.hold.worker_id == worker_id) else {
                return Ok(ClosedFolder::default());
            };
            let hold = found.hold;
            // From its last push only while it is away, judged as each confirmation fails: one back meanwhile closes with all of its
            // work pushed, or not at all.
            let is_waived = || {
                let connected = self.pool().map(|pool| pool.connected()).unwrap_or_default();
                from_last_push && connected.iter().all(|one| one.worker_id != worker_id)
            };
            // Nothing writes there once it is brought back: what is starting in it starts, refused anything more, and then all that runs
            // in it stops, each confirmed stopped by the worker.
            let until = tokio::time::Instant::now() + STARTS_FOR;
            while self.starting_in(&hold) > 0 && tokio::time::Instant::now() < until {
                tokio::time::sleep(STARTS_EVERY).await;
            }
            let running = self.takes_running(&hold);
            let stopped = running.len();
            let stops = join_all(running.iter().map(|stops| stops())).await;
            let is_unconfirmed = self.starting_in(&hold) > 0 || stops.iter().any(Result::is_err);
            let name = self.name_of(worker_id);
            if is_unconfirmed && !is_waived() {
                return Err(Refused::new(format!(
                    "{} couldn’t confirm that what ran in the task’s folder stopped, so the folder stays there with it.",
                    name.starts()
                )));
            }
            if self.is_unpushed(&hold) && !is_waived() {
                // Its work there pushed while something ran there, which may have changed it since: nothing runs there now, so a push
                // takes all of it. The folder stays open for it, and closes as the move asks again.
                if self.stills(&hold) == Some(false) {
                    return Ok(ClosedFolder {
                        stopped,
                        again: true,
                    });
                }
                return Err(Refused::new(format!(
                    "{} hasn’t pushed everything done in the task’s folder there, so its folder stays there with it. Push it from there first, or move from its last push.",
                    name.starts()
                )));
            }
            // Moved from its last push while its worker is away: its run there is stopped once it's back, never taken up.
            self.closes(&hold).cancelled().await;
            Ok(ClosedFolder {
                stopped,
                again: false,
            })
        };
        self.0.openings.with_lock(worktree, closes).await
    }

    /// A settled task's folders close once nothing uses them, pushed or not, and its workers let them go.
    pub fn settles_folders(&self, worktrees: &[String]) {
        for worktree in worktrees {
            self.holds().carried.remove(worktree);
            if let Some(found) = self.found(worktree) {
                self.settles(&found.hold);
            }
        }
        let closing: Vec<_> = {
            let holds = self.holds();
            let closing = worktrees.iter().filter_map(|one| holds.closing.get(one));
            closing.cloned().collect()
        };
        // Closed, its run there stopped, the worker lets the task's folder go: it keeps those of tasks still at work alone.
        let own = self.clone();
        self.background()
            .fork("Workers.settleFolders", &self.0.scope, async move {
                for one in closing {
                    one.cancelled().await;
                }
                own.tells_all_keeps();
            });
    }

    /// Nothing opens a task's folder on a worker until it is let.
    pub fn bars(&self, worker_id: &str, worktree: &str) {
        let one = (worker_id.to_owned(), worktree.to_owned());
        self.holds().barred.insert(one);
    }

    pub fn unbars(&self, worker_id: &str, worktree: &str) {
        let one = (worker_id.to_owned(), worktree.to_owned());
        self.holds().barred.remove(&one);
    }

    /// A task was placed on a worker, or on the workspace (none): a start that read its place before doesn't open it where it no longer
    /// works, and the worker it left lets its folder there go.
    pub fn places(&self, worktrees: &[String], worker_id: Option<&str>) {
        {
            let mut holds = self.holds();
            for worktree in worktrees {
                let on = worker_id.map(str::to_owned);
                holds.placed.insert(worktree.clone(), on);
            }
        }
        self.tells_all_keeps();
    }

    /// Tells each connected worker that keeps task folders which to keep: once a task settles or moves, any of them may hold it.
    pub(super) fn tells_all_keeps(&self) {
        let connected = self.pool().map(|pool| pool.connected()).unwrap_or_default();
        for one in connected {
            self.tells_keeps(&one.worker_id);
        }
    }

    /// Tells a connected worker that keeps task folders which of them to keep: its tasks the runtime finds placed there and not settled,
    /// and any it has open now for this workspace. Each other of the workspace's projects there it lets go, save one a run of its has
    /// open. One at a time, and once more where asked meanwhile.
    pub(super) fn tells_keeps(&self, worker_id: &str) {
        let Ok(pool) = self.pool() else { return };
        if self.folders().is_none() || !self.keeps_folders(worker_id) {
            return;
        }
        {
            let mut holds = self.holds();
            if let Some(again) = holds.telling.get_mut(worker_id) {
                *again = true;
                return;
            }
            holds.telling.insert(worker_id.to_owned(), false);
        }
        let (own, worker_id) = (self.clone(), worker_id.to_owned());
        self.background()
            .run("Workers.keepFolders", &self.0.scope, |looping| async move {
                let mut lost = 0;
                loop {
                    let told = looping.round(own.tells(&pool, &worker_id)).await;
                    if let Err(error) = told {
                        // The stream it was told on may end first, as a run's does once it stopped there, another beside it.
                        if error.worker_gone && lost < TOLD_AGAIN {
                            lost += 1;
                            looping.sleep(TOLD_AGAIN_AFTER).await;
                            continue;
                        }
                        let error = error.message;
                        tracing::warn!(error, "Could not tell a worker which task folders to keep");
                    }
                    lost = 0;
                    let mut holds = own.holds();
                    match holds.telling.get_mut(&worker_id) {
                        Some(again) if *again => *again = false,
                        _ => {
                            holds.telling.remove(&worker_id);
                            return;
                        }
                    }
                }
            });
    }

    async fn tells(&self, pool: &Pool, worker_id: &str) -> Result<(), Refused> {
        let Some(folders) = self.folders() else {
            return Ok(());
        };
        let mut owned = folders.owned_on(worker_id).await.map_err(Refused::new)?;
        let of = |hold: &std::sync::Arc<Hold>| TaskFolder {
            project_id: hold.project_id.clone(),
            folder_id: hold.folder_id.clone(),
        };
        owned
            .folders
            .extend(self.holds_on(worker_id).iter().map(of));
        let told = pool
            .keep_folders(worker_id, &owned.project_ids, &owned.folders)
            .await;
        let gone = told?;
        if !gone.dropped.is_empty() {
            let name = self.name_of(worker_id);
            tracing::info!(
                "{} let go {} task folders",
                name.starts(),
                gone.dropped.len()
            );
        }
        // Each torn down first, where it kept a teardown: one that didn't go through is said in its task's thread.
        if !gone.torn.is_empty() {
            folders.torn(worker_id, gone.torn).await;
        }
        Ok(())
    }
}
