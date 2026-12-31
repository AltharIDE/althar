//! Agents at rest on the workspace's workers, let go of for what waits for theirs (`letWorkerGo` and `letGoForUpdates`,
//! packages/runtime/src/workflow/busy/busy.ts). The next thing said to one starts it again, on its worker, waiting for it as any.

use std::sync::Arc;
use std::time::Duration;

use althar_kit::background::{Background, First, Scope};
use althar_rt_read::Connection;
use althar_rt_read::standing::line::on_workers::{placed_on, worker_of};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError};

use super::Inner;
use super::agents::OnTask;

/// How often agents at rest on a worker that waits to update are looked for.
const EVERY: Duration = Duration::from_secs(5);

/// The thread of a task's lead whose run is no longer under way, and which asks the person nothing.
fn done_lead(connection: &Connection, task_id: &str) -> Result<Option<String>, ReadError> {
    let task = "SELECT t.id, (SELECT state FROM runs WHERE task_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 1) AS run_state,
              EXISTS (SELECT 1 FROM attention_requests q WHERE q.task_id = ?1 AND q.state = 'open') AS asking
            FROM threads t WHERE t.task_id = ?1 AND t.kind = 'task' LIMIT 1";
    let task = first(connection, task, [task_id], |row| {
        let (run, is_asking): (Option<String>, bool) = (row.get(1)?, row.get(2)?);
        Ok((row.get::<_, String>(0)?, run, is_asking))
    })?;
    let is_done = |(_, run, is_asking): &(String, Option<String>, bool)| {
        !is_asking && !matches!(run.as_deref(), Some("running" | "admitted"))
    };
    Ok(task.filter(is_done).map(|(thread_id, _, _)| thread_id))
}

impl Inner {
    /// Lets go of the older release's worker a finished task's lead still holds, for what waits for that worker: it runs one task at a
    /// time, and keeps its task's session between turns, after its run too. Only where its lead is idle with nothing left running.
    pub(super) fn lets_worker_go(self: &Arc<Self>, task_id: String) {
        let releasing = Releasing {
            inner: self.clone(),
            task_id,
        };
        let Some((background, scope)) = self.begun.get() else {
            return;
        };
        background.fork("Busy.letWorkerGo", scope, async move {
            if let Err(error) = releasing.inner.releases(&releasing.task_id).await {
                tracing::warn!(error = %error, "Could not let a finished task’s worker go");
            }
        });
    }

    async fn releases(&self, task_id: &str) -> Result<(), ActError> {
        let task = task_id.to_owned();
        let lead = (self.reads).run(Lane::Background, move |connection| {
            done_lead(connection, &task)
        });
        let Some(thread_id) = lead.await? else {
            return Ok(());
        };
        let agents = self.mind.agents();
        let on = agents.on_tasks().into_iter().map(|on| on.session);
        let lead = { on }.find(|on| on.thread_id == thread_id && !on.in_turn);
        if let Some(lead) = lead
            && agents.retire_idle(&thread_id, &lead.session_id).await
        {
            tracing::info!("Let a finished task’s worker go for the work that waits for it");
        }
        Ok(())
    }

    /// A worker asked to update updates before its next task, and waits for no agent at rest there: an agent of a task placed on it,
    /// between turns, with nothing left running and nothing to be said to it, lets its session go.
    pub(super) fn lets_go_for_updates(self: &Arc<Self>, background: &Background, scope: &Scope) {
        let inner = Arc::downgrade(self);
        let look = move || {
            let inner = inner.upgrade();
            async move {
                let Some(inner) = inner else { return };
                if let Err(error) = inner.rests_for_updates().await {
                    tracing::warn!(error = %error, "Could not let what rests on an updating worker go");
                }
            }
        };
        background.every("Busy.updates", scope, EVERY, First::Now, look);
    }

    async fn rests_for_updates(self: &Arc<Self>) -> Result<(), ReadError> {
        let resting = self.mind.agents().on_tasks().into_iter().filter(|on| {
            let is_reviewer = on.session.agent.review;
            !is_reviewer && !on.session.in_turn && !on.has_left()
        });
        let resting: Vec<OnTask> = resting.collect();
        if resting.is_empty() {
            return Ok(());
        }
        let inner = self.clone();
        let going = (self.reads).run(Lane::Background, move |connection| {
            let enrolled = inner.minding.workers().enrolled().unwrap_or_default();
            let asked = enrolled
                .iter()
                .filter(|one| one.is_connected() && one.is_update_pending());
            let asked: Vec<&str> = asked.map(|one| one.worker_id.as_str()).collect();
            if asked.is_empty() {
                return Ok(Vec::new());
            }
            let tasks = resting.iter().map(|on| on.session.agent.task_id.as_str());
            let placed = placed_on(connection, tasks)?;
            let mut going = resting;
            going.retain(|on| {
                worker_of(&on.session.agent, &placed).is_some_and(|worker| asked.contains(&worker))
            });
            Ok(going)
        });
        let going = going.await?;
        let Some((background, scope)) = self.begun.get() else {
            return Ok(());
        };
        for on in going {
            let (thread_id, session_id) = (on.session.thread_id, on.session.session_id);
            if !self.mind.kept().resting.insert(thread_id.clone()) {
                continue;
            }
            let rests = Resting {
                inner: self.clone(),
                thread_id,
            };
            background.fork("Busy.letGoForUpdate", scope, async move {
                let agents = rests.inner.mind.agents();
                if agents.retire_idle(&rests.thread_id, &session_id).await {
                    tracing::info!("Let an agent at rest go, so its worker updates");
                }
            });
        }
        Ok(())
    }
}

/// A finished task whose lead is being let go of, until that is done.
struct Releasing {
    inner: Arc<Inner>,
    task_id: String,
}

impl Drop for Releasing {
    fn drop(&mut self) {
        self.inner.mind.kept().releasing.remove(&self.task_id);
    }
}

/// A thread whose agent at rest is being let go of, until that is done.
struct Resting {
    inner: Arc<Inner>,
    thread_id: String,
}

impl Drop for Resting {
    fn drop(&mut self) {
        self.inner.mind.kept().resting.remove(&self.thread_id);
    }
}
