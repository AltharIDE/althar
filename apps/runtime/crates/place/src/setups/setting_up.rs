//! One thing at a time in a task's folder that gets it ready or takes it away
//! (packages/runtime/src/workspace/launches/settingUp.ts): its setup, or its going, torn down first. As it goes, or its task
//! settles, the setup under way is stopped and waited for, with those that wait to run after it, so nothing they start
//! comes up once the folder is torn down. One asked for meanwhile waits, and finds the folder gone, or sets it up again
//! where it stayed.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_kit::background::{KeyedLock, Scope};
use althar_rt_store::reads::rows;
use althar_rt_store::{Lane, ReadError};
use futures_util::future::{BoxFuture, join_all};
use rusqlite::Connection;

use super::Setups;

/// The setups asked for and not over, by their folders.
#[derive(Default)]
pub(super) struct SettingUp {
    locks: KeyedLock,
    asked: Mutex<HashMap<String, Vec<Arc<Asked>>>>,
}

/// A setup asked for.
struct Asked {
    /// What it runs in: closed, it stops, or never begins.
    scope: Scope,
    under_way: AtomicBool,
}

/// One asked for, on the list for as long as it isn't over, however its work ends, interrupted included.
struct Listed<'a> {
    of: &'a SettingUp,
    folder_id: &'a str,
    one: Arc<Asked>,
}

impl Drop for Listed<'_> {
    fn drop(&mut self) {
        let mut asked = self.of.asked();
        if let Some(all) = asked.get_mut(self.folder_id) {
            all.retain(|one| !Arc::ptr_eq(one, &self.one));
            if all.is_empty() {
                asked.remove(self.folder_id);
            }
        }
    }
}

impl SettingUp {
    fn asked(&self) -> MutexGuard<'_, HashMap<String, Vec<Arc<Asked>>>> {
        self.asked.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn of(&self, folder_id: &str) -> Vec<Arc<Asked>> {
        self.asked().get(folder_id).cloned().unwrap_or_default()
    }

    fn is_under_way(&self, folder_id: &str) -> bool {
        let all = self.of(folder_id);
        all.iter().any(|one| one.under_way.load(Ordering::Relaxed))
    }

    /// Runs a folder's setup once no other of it runs, in a scope of its own inside `within`. None where that closed first.
    pub(super) async fn set_up<T>(
        &self,
        folder_id: &str,
        within: &Scope,
        setup: impl AsyncFnOnce(&Scope) -> T,
    ) -> Option<T> {
        let one = Arc::new(Asked {
            scope: within.child(),
            under_way: AtomicBool::new(false),
        });
        {
            let mut asked = self.asked();
            let all = asked.entry(folder_id.to_owned()).or_default();
            all.push(one.clone());
        }
        let listed = Listed {
            of: self,
            folder_id,
            one,
        };
        let work = async {
            let one = &listed.one;
            if one.scope.is_closed() {
                return None;
            }
            one.under_way.store(true, Ordering::Relaxed);
            Some(setup(&one.scope).await)
        };
        self.locks.with_lock(folder_id, work).await
    }

    fn held<'a, T: Send + 'a>(
        &'a self,
        mut folder_ids: VecDeque<&'a str>,
        work: BoxFuture<'a, T>,
    ) -> BoxFuture<'a, T> {
        Box::pin(async move {
            let Some(folder_id) = folder_ids.pop_front() else {
                return work.await;
            };
            for one in self.of(folder_id) {
                one.scope.close().await;
            }
            let inner = self.held(folder_ids, work);
            self.locks.with_lock(folder_id, inner).await
        })
    }
}

impl Setups {
    /// Whether a folder's setup is under way now.
    pub fn is_setting_up(&self, folder_id: &str) -> bool {
        self.0.setting_up.is_under_way(folder_id)
    }

    /// Runs `work`, which takes folders away, once their setups are stopped, with none beginning meanwhile.
    pub async fn while_they_go<'a, T: Send + 'a>(
        &'a self,
        folder_ids: impl IntoIterator<Item = &'a str>,
        work: impl Future<Output = T> + Send + 'a,
    ) -> T {
        let folder_ids = folder_ids.into_iter().collect();
        self.0.setting_up.held(folder_ids, Box::pin(work)).await
    }

    /// Stops the setups of a task's folders as it settles, or a project's as it is removed, and waits for them. Never fails.
    pub async fn stop_all(&self, project_id: &str, task_id: Option<&str>) {
        if self.0.setting_up.asked().is_empty() {
            return;
        }
        let (project, task) = (project_id.to_owned(), task_id.map(str::to_owned));
        let read = move |connection: &Connection| -> Result<Vec<String>, ReadError> {
            let theirs =
                "SELECT id FROM folders WHERE project_id = ?1 AND (?2 IS NULL OR task_id = ?2)";
            rows(connection, theirs, (project, task), |row| row.get(0))
        };
        match self.0.reads.run(Lane::Interactive, read).await {
            Ok(folders) => {
                let each = folders
                    .iter()
                    .map(|id| self.while_they_go([id.as_str()], async {}));
                join_all(each).await;
            }
            Err(error) => tracing::warn!(%error, "Could not stop the setups of what is over"),
        }
    }
}
