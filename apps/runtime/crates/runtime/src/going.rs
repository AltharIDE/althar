//! What goes on for the person's work in this runtime, as the layers below ask it to stop (`Going`): its agents' sessions,
//! and what a project or a task launches, the person's terminals too. What a settled task's agents left running goes with them
//! (`left_behind`).

use std::collections::{HashMap, HashSet};
use std::ops::Deref;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_kit::background::{Background, Scope};
use althar_record::Ledger;
use althar_rt_place::going::{Going, Quiet};
use althar_rt_place::launches::LaunchesGo;
use althar_rt_read::Connection;
use althar_rt_sessions::sessions::Sessions;
use althar_rt_sessions::sessions::beside::Later;
use althar_rt_store::live::TurnStopper;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{Lane, ReadError, Reads};
use futures_util::future::{BoxFuture, join, join_all};

use crate::left_behind::marked::Beside;

/// All that goes on for the person's work: each part is told what the others are, at once, so none waits for another's.
pub struct AllGo {
    pub launches: LaunchesGo,
    pub sessions: SessionsGo,
}

impl AllGo {
    fn both<'a>(launches: BoxFuture<'a, ()>, sessions: BoxFuture<'a, ()>) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            join(launches, sessions).await;
        })
    }
}

impl Going for AllGo {
    fn project_removed(&self, project_id: String, threads: Vec<String>) -> BoxFuture<'static, ()> {
        Self::both(
            (self.launches).project_removed(project_id.clone(), threads.clone()),
            self.sessions.project_removed(project_id, threads),
        )
    }

    fn task_settled(
        &self,
        project_id: String,
        task_id: String,
        at_once: bool,
    ) -> BoxFuture<'static, ()> {
        Self::both(
            (self.launches).task_settled(project_id.clone(), task_id.clone(), at_once),
            self.sessions.task_settled(project_id, task_id, at_once),
        )
    }

    fn task_stopped(&self, task_id: String) -> BoxFuture<'static, ()> {
        Self::both(
            self.launches.task_stopped(task_id.clone()),
            self.sessions.task_stopped(task_id),
        )
    }

    fn at_work(&self) -> HashSet<String> {
        let mut at_work = self.launches.at_work();
        at_work.extend(self.sessions.at_work());
        at_work
    }

    fn at_turn(&self, thread_id: &str) -> bool {
        self.launches.at_turn(thread_id) || self.sessions.at_turn(thread_id)
    }

    fn moved(&self, thread_id: String) -> BoxFuture<'static, ()> {
        Self::both(
            self.launches.moved(thread_id.clone()),
            self.sessions.moved(thread_id),
        )
    }

    fn runs_from(&self, task_id: &str, settled_at: &str) -> bool {
        self.launches.runs_from(task_id, settled_at) || self.sessions.runs_from(task_id, settled_at)
    }

    /// None where either has something at work: what the other gave is let go of with it.
    fn keep_quiet(&self, task_id: String) -> BoxFuture<'static, Option<Quiet>> {
        let launches = self.launches.keep_quiet(task_id.clone());
        let sessions = self.sessions.keep_quiet(task_id);
        Box::pin(async move {
            let launches = launches.await?;
            let sessions = sessions.await?;
            Some(Box::new((launches, sessions)) as Quiet)
        })
    }

    fn folders_go(&self, project_id: String, task_id: String) -> BoxFuture<'static, ()> {
        Self::both(
            (self.launches).folders_go(project_id.clone(), task_id.clone()),
            self.sessions.folders_go(project_id, task_id),
        )
    }

    fn folders_gone(&self, task_id: String) -> BoxFuture<'static, ()> {
        Self::both(
            self.launches.folders_gone(task_id.clone()),
            self.sessions.folders_gone(task_id),
        )
    }
}

/// The sessions, as what goes on for the person's work. Cloning it shares it.
#[derive(Clone)]
pub struct SessionsGo(pub(crate) Arc<Shared>);

/// What they are made of.
pub struct Parts {
    /// The sessions, once they are open.
    pub sessions: Later,
    pub reads: Reads,
    pub ledger: Ledger,
    /// What runs beside this runtime, spared as what settled work left running stops.
    pub beside: Beside,
    pub background: Background,
    pub scope: Scope,
}

pub(crate) struct Shared {
    of: Parts,
    /// The settled tasks whose agents are being stopped, and by how many tellings.
    stopping: Mutex<HashMap<String, usize>>,
    /// Those being settled now: one told of twice is stopped once.
    settling: Mutex<HashSet<String>>,
}

impl Deref for Shared {
    type Target = Parts;

    fn deref(&self) -> &Parts {
        &self.of
    }
}

/// A settled task's stopping, counted until it is over, however it ends.
pub(crate) struct Stopping(Arc<Shared>, String);

/// A settled task's settling, counted as its stopping is.
pub(crate) struct Settling(Stopping);

impl Shared {
    fn stopping(&self) -> MutexGuard<'_, HashMap<String, usize>> {
        self.stopping.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn begin(self: &Arc<Self>, task_id: &str) -> Stopping {
        *self.stopping().entry(task_id.to_owned()).or_default() += 1;
        Stopping(self.clone(), task_id.to_owned())
    }

    fn settling(&self) -> MutexGuard<'_, HashSet<String>> {
        self.settling.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// None where it is being settled already.
    pub(crate) fn settles(self: &Arc<Self>, task_id: &str) -> Option<Settling> {
        let first = self.settling().insert(task_id.to_owned());
        first.then(|| Settling(self.begin(task_id)))
    }
}

impl Drop for Settling {
    fn drop(&mut self) {
        let Stopping(shared, task_id) = &self.0;
        shared.settling().remove(task_id);
    }
}

impl Drop for Stopping {
    fn drop(&mut self) {
        let mut stopping = self.0.stopping();
        if let Some(count) = stopping.get_mut(&self.1) {
            *count -= 1;
            if *count == 0 {
                stopping.remove(&self.1);
            }
        }
    }
}

/// Whether a task's agent on a thread is over with it now: not one of a task opened again since, or written to already, as by the
/// person, whose agent stays, nor the reviewer of what it merged, who goes once it reports. In a removed project it always is.
pub(crate) fn over(
    connection: &Connection,
    task_id: &str,
    thread_id: &str,
) -> Result<bool, ReadError> {
    let found = first(
        connection,
        "SELECT p.archived_at IS NOT NULL
          OR NOT (EXISTS (SELECT 1 FROM user_inputs WHERE thread_id = ?2 AND state = 'queued')
            OR EXISTS (SELECT 1 FROM threads t JOIN merge_reviews r ON r.task_id = t.task_id
              WHERE t.id = ?2 AND t.kind = 'step' AND t.node_key = 'merge_review' AND r.state IN ('owed', 'running')))
        FROM tasks k JOIN projects p ON p.id = k.project_id
        WHERE k.id = ?1 AND (k.state IN ('done', 'abandoned') OR p.archived_at IS NOT NULL)",
        [task_id, thread_id],
        |row| row.get(0),
    )?;
    Ok(found.unwrap_or(false))
}

/// Stops the agent on a thread, or finds it gone already.
pub(crate) async fn stop(sessions: &Sessions, thread_id: &str, by: Option<TurnStopper>) {
    if sessions.on(thread_id).is_none() {
        return;
    }
    if let Err(error) = sessions.stop_agent(thread_id, by).await {
        tracing::debug!(%error, thread = thread_id, "An agent wasn't stopped, as it was gone");
    }
}

impl SessionsGo {
    pub fn new(parts: Parts) -> Self {
        Self(Arc::new(Shared {
            of: parts,
            stopping: Mutex::default(),
            settling: Mutex::default(),
        }))
    }

    /// Stops every agent of a task, on whichever of its threads, one still starting too: a stop calls its start off.
    async fn stop_all(&self, task_id: String) {
        let Some(sessions) = self.0.sessions.sessions() else {
            return;
        };
        let _counted = self.0.begin(&task_id);
        let read = move |connection: &Connection| {
            let its = "SELECT id FROM threads WHERE task_id = ?1";
            rows(connection, its, [task_id], |row| row.get::<_, String>(0))
        };
        let threads = match self.0.reads.run(Lane::Interactive, read).await {
            Ok(threads) => threads,
            Err(error) => {
                tracing::error!(%error, "A task's threads couldn't be read, so its agents weren't stopped");
                return;
            }
        };
        join_all(threads.iter().map(|thread_id| {
            let sessions = &sessions;
            async move {
                if let Err(error) = sessions.stop(thread_id, TurnStopper::TaskStop).await {
                    tracing::debug!(%error, thread = thread_id, "No agent was stopped, as none was there");
                }
            }
        }))
        .await;
    }

    /// The threads of a task's with an agent on them.
    pub(crate) fn threads(&self, sessions: &Sessions, task_id: &str) -> Vec<String> {
        let on = sessions.on_tasks().into_iter();
        on.filter(|(of, _)| of == task_id)
            .map(|(_, on)| on.thread_id().to_owned())
            .collect()
    }
}

impl Going for SessionsGo {
    fn project_removed(&self, _: String, threads: Vec<String>) -> BoxFuture<'static, ()> {
        let sessions = self.0.sessions.sessions();
        Box::pin(async move {
            let Some(sessions) = sessions else { return };
            for thread in &threads {
                stop(&sessions, thread, Some(TurnStopper::Person)).await;
            }
        })
    }

    fn task_settled(&self, _: String, task_id: String, at_once: bool) -> BoxFuture<'static, ()> {
        let on = self.clone();
        Box::pin(async move {
            let counted = on.0.begin(&task_id);
            if at_once {
                on.stop_all(task_id.clone()).await;
            }
            // What they left running goes after them, in the background.
            on.settle(task_id);
            drop(counted);
        })
    }

    fn task_stopped(&self, task_id: String) -> BoxFuture<'static, ()> {
        let on = self.clone();
        Box::pin(async move { on.stop_all(task_id).await })
    }

    fn at_work(&self) -> HashSet<String> {
        let mut at_work: HashSet<String> = self.0.stopping().keys().cloned().collect();
        if let Some(sessions) = self.0.sessions.sessions() {
            at_work.extend(sessions.on_tasks().into_iter().map(|(task, _)| task));
        }
        at_work
    }

    fn at_turn(&self, thread_id: &str) -> bool {
        self.0.sessions.in_turn(thread_id)
    }

    /// What is said to its lead next starts a fresh session in the folder it works in now, handed the work so far.
    fn moved(&self, thread_id: String) -> BoxFuture<'static, ()> {
        let sessions = self.0.sessions.sessions();
        Box::pin(async move {
            if let Some(sessions) = sessions {
                sessions.moved(&thread_id, None);
            }
        })
    }

    fn runs_from(&self, task_id: &str, _: &str) -> bool {
        self.0.sessions.sessions().is_some_and(|sessions| {
            let on = sessions.on_tasks().into_iter();
            on.filter(|(of, _)| of == task_id)
                .any(|(_, on)| sessions.is_at_work(&on))
        })
    }

    fn keep_quiet(&self, task_id: String) -> BoxFuture<'static, Option<Quiet>> {
        let on = self.clone();
        Box::pin(async move {
            // Before the sessions are open there is nothing to ask whether one is at work.
            let sessions = on.0.sessions.sessions()?;
            if on.runs_from(&task_id, "") {
                return None;
            }
            for thread_id in on.threads(&sessions, &task_id) {
                stop(&sessions, &thread_id, None).await;
            }
            let read = move |connection: &Connection| {
                first(
                    connection,
                    "SELECT id FROM threads WHERE task_id = ?1 AND kind = 'task' ORDER BY created_at, rowid LIMIT 1",
                    [task_id],
                    |row| row.get::<_, String>(0),
                )
            };
            let lead = on.0.reads.run(Lane::Background, read).await;
            let lead = lead
                .inspect_err(|error| tracing::warn!(%error, "A task's thread couldn't be read"))
                .ok()?;
            let Some(lead) = lead else {
                return Some(Box::new(()) as Quiet);
            };
            let quiet = sessions.quiet(&lead).await?;
            Some(Box::new(quiet) as Quiet)
        })
    }

    fn folders_go(&self, _: String, _: String) -> BoxFuture<'static, ()> {
        Box::pin(async {})
    }

    fn folders_gone(&self, _: String) -> BoxFuture<'static, ()> {
        Box::pin(async {})
    }
}
