//! What a task leaves running once it settles, however it settles (packages/runtime/src/workflow/tasks/leftBehind.ts): merged,
//! marked done, abandoned, its commits after a merge left out, a review posted, a round that made nothing new putting it back
//! where it was; and its project removed, for a task that works in the person's checkout, so it holds that until all of it has
//! stopped (ADR-091). Everything of it stops in the background: every agent on its threads once its turn ends, what each left
//! running first, through the agent, and last whatever still carries the task in its environment, as a server does that left
//! its agent's process group. Nothing waits on it, and nothing fails for it: what wouldn't stop is logged, and said in the
//! task's thread as one line. Opened again meanwhile, a task keeps its agents.
//!
//! Settling only stops what Althar keeps track of now, or finds then. What it lost track of, as what ran before Althar last
//! quit, is found by its mark: a while after Althar starts and every few minutes after (`marked`), with each agent left idle on
//! a settled task.

use std::sync::Arc;
use std::time::Duration;

use althar_kit::background::{First, Loop};
use althar_record::json::Json;
use althar_rt_read::Connection;
use althar_rt_sessions::sessions::Sessions;
use althar_rt_sessions::sessions::running::Running;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError, content};
use futures_util::future::join_all;

use self::marked::{Over, stop_marked};
use crate::going::{SessionsGo, over, stop};

pub mod marked;

/// How long settling waits for an agent's turn to end, so what it says reaches the person, before it stops it all the same.
const TURN_ENDS: Duration = Duration::from_secs(2 * 60);
/// How often it looks whether the turn has.
const LOOKS: Duration = Duration::from_millis(200);
/// How long one task's stopping may take in all.
const WITHIN: Duration = Duration::from_secs(4 * 60);
/// How long its agent is given to stop each thing it left running, before settling says it wouldn't.
const STOPS_WITHIN: Duration = Duration::from_secs(10);
/// When the sweep first looks after Althar starts, and how often after.
const FIRST: Duration = Duration::from_secs(20);
const EVERY: Duration = Duration::from_secs(5 * 60);
/// How long an agent on a settled task must have been idle before the sweep stops it: not one just asked something.
const IDLE_FOR: Duration = Duration::from_secs(60);

/// A task that is settled now, or whose project is removed.
struct Settled {
    project_id: String,
    thread_id: Option<String>,
    removed: bool,
}

/// None where it isn't, as opened again since.
fn settled_now(connection: &Connection, task_id: &str) -> Result<Option<Settled>, ReadError> {
    first(
        connection,
        "SELECT k.project_id, p.archived_at IS NOT NULL,
            (SELECT t.id FROM threads t WHERE t.task_id = k.id AND t.kind = 'task' ORDER BY t.created_at, t.rowid LIMIT 1)
          FROM tasks k JOIN projects p ON p.id = k.project_id
          WHERE k.id = ?1 AND (k.state IN ('done', 'abandoned') OR p.archived_at IS NOT NULL)",
        [task_id],
        |row| {
            Ok(Settled {
                project_id: row.get(0)?,
                removed: row.get(1)?,
                thread_id: row.get(2)?,
            })
        },
    )
}

/// Whether something waits to be said to the agent on a settled task's thread, its project still there.
fn is_written_to(connection: &Connection, thread_id: &str) -> Result<bool, ReadError> {
    let waits = "SELECT 1 FROM user_inputs i JOIN threads t ON t.id = i.thread_id JOIN projects p ON p.id = t.project_id
        WHERE i.thread_id = ?1 AND i.state = 'queued' AND p.archived_at IS NULL LIMIT 1";
    Ok(first(connection, waits, [thread_id], |_| Ok(()))?.is_some())
}

/// What wouldn't stop, in one line: one by its name, more by their number.
fn said_of(stuck: &[String], outlived: &[u32]) -> Option<String> {
    let processes = match outlived.len() {
        0 => None,
        1 => Some("a process".to_owned()),
        many => Some(format!("{many} processes")),
    };
    let what: Vec<&String> = stuck.iter().chain(&processes).collect();
    let what = match what.as_slice() {
        [] => return None,
        [one] => (*one).clone(),
        more => format!("{} things", more.len()),
    };
    Some(format!("Couldn’t stop {what} it left running."))
}

impl SessionsGo {
    /// Stops everything of a settled task's in the background, and looks no second time at one it does already.
    pub(crate) fn settle(&self, task_id: String) {
        let Some(settling) = self.0.settles(&task_id) else {
            return;
        };
        let on = self.clone();
        let (background, scope) = (&self.0.background, &self.0.scope);
        background.run("LeftBehind.settle", scope, |looping| async move {
            let _settling = settling;
            let clock = looping.clock().clone();
            let stopped = tokio::select! {
                stopped = on.stop_task(&looping, &task_id) => stopped,
                () = clock.sleep(WITHIN) => {
                    tracing::warn!(place = "LeftBehind.stop", task = task_id, "What a settled task left running took too long to stop");
                    return;
                }
            };
            if let Err(error) = stopped {
                tracing::error!(place = "LeftBehind.stop", %error, task = task_id, "What a settled task left running couldn't all be stopped");
            }
        });
    }

    async fn stop_task(&self, looping: &Loop, task_id: &str) -> Result<(), ActError> {
        let mut stuck = Vec::new();
        if let Some(sessions) = self.0.sessions.sessions() {
            let mut threads = self.threads(&sessions, task_id);
            let end = looping.clock().now_millis() + TURN_ENDS.as_millis() as i64;
            // Each agent's turn on its own: one goes as its turn ends, whatever the others do.
            while !threads.is_empty() {
                let late = looping.clock().now_millis() >= end;
                let in_turn = |id: &String| sessions.on(id).is_some_and(|on| on.in_turn());
                let (wait, ended) = threads.into_iter().partition(|id| !late && in_turn(id));
                threads = wait;
                let ended: Vec<String> = ended;
                if !ended.is_empty() {
                    let stopping = ended
                        .iter()
                        .map(|id| self.stop_agent(&sessions, task_id, id));
                    let stopping =
                        async { stuck.extend(join_all(stopping).await.into_iter().flatten()) };
                    looping.round(stopping).await;
                }
                if !threads.is_empty() {
                    looping.sleep(LOOKS).await;
                }
            }
        }
        looping.round(self.stop_rest(task_id, &stuck)).await
    }

    /// Whatever still carries the task, as a server that left its agent's group, and the word of what wouldn't stop. Nothing
    /// where it opened again meanwhile.
    async fn stop_rest(&self, task_id: &str, stuck: &[String]) -> Result<(), ActError> {
        let task = task_id.to_owned();
        let read = move |connection: &Connection| settled_now(connection, &task);
        let now = self.0.reads.run(Lane::Background, read).await?;
        let outlived = match &now {
            Some(_) => {
                let its = Over::Task(task_id.to_owned());
                stop_marked(&self.0.reads, &self.0.beside, its).await?
            }
            None => Vec::new(),
        };
        let Some(title) = said_of(stuck, &outlived) else {
            return Ok(());
        };
        tracing::warn!(
            task = task_id,
            ?stuck,
            ?outlived,
            "A settled task left something running that wouldn’t stop"
        );
        // A removed project's thread is seen by no one.
        let Some((project_id, thread_id)) = now
            .filter(|now| !now.removed)
            .and_then(|now| Some((now.project_id, now.thread_id?)))
        else {
            return Ok(());
        };
        let notice = content!(Notice;
            "source" => "runtime",
            "severity" => "info",
            "title" => title,
            "description" => Json::Null,
        );
        let saying = self.0.ledger.write(None, move |writing| {
            add_item(writing, &At::of(&project_id, &thread_id), &notice).map(drop)
        });
        saying.await
    }

    /// Stops the agent on a thread of a settled task: what it left running first, through it, then the agent. What of it
    /// wouldn't stop.
    async fn stop_agent(&self, sessions: &Sessions, task_id: &str, thread_id: &str) -> Vec<String> {
        let reads = &self.0.reads;
        let (task, thread) = (task_id.to_owned(), thread_id.to_owned());
        // Opened again while its turn ended, or written to already, as by the person: its agent stays.
        let read = move |connection: &Connection| over(connection, &task, &thread);
        match reads.run(Lane::Background, read).await {
            Ok(true) => {}
            Ok(false) => return Vec::new(),
            Err(error) => {
                tracing::warn!(place = "LeftBehind.stop", %error, "A settled task couldn't be read, so its agent goes on");
                return Vec::new();
            }
        }
        let Some(running) = sessions.on(thread_id) else {
            return Vec::new();
        };
        let stuck = self.stop_what_it_left(sessions, &running).await;
        // Stopping it stops its process group, with whatever of it is left.
        stop(sessions, thread_id, None).await;
        // Written to as it stopped: what was said starts it again, as it would have found no agent.
        let thread = thread_id.to_owned();
        let read = move |connection: &Connection| is_written_to(connection, &thread);
        if reads.run(Lane::Background, read).await.unwrap_or(false)
            && let Err(error) = sessions.start_last(thread_id).await
        {
            tracing::warn!(%error, thread = thread_id, "An agent written to as it stopped wasn't started again");
        }
        stuck
    }

    async fn stop_what_it_left(&self, sessions: &Sessions, running: &Arc<Running>) -> Vec<String> {
        let left: Vec<(String, String)> = {
            let now = running.now();
            let left = now.background.iter().filter(|left| left.ended.is_none());
            left.map(|left| {
                let named = Some(&left.name).filter(|name| !name.is_empty()).cloned();
                (left.id.clone(), named.unwrap_or_else(|| left.shown().label))
            })
            .collect()
        };
        let mut stuck = Vec::new();
        for (id, name) in left {
            let clock = self.0.background.clock();
            let stopped = tokio::select! {
                stopped = sessions.stop_background(running.thread_id(), &id) => stopped.map_err(|error| error.to_string()),
                () = clock.sleep(STOPS_WITHIN) => Err("it took too long".to_owned()),
            };
            if let Err(error) = stopped {
                tracing::warn!(error, "Could not stop what a settled task left running");
                stuck.push(name);
            }
        }
        stuck
    }

    /// Looks a while after Althar starts, then every few minutes: what ran before it, and what settling missed.
    pub(crate) fn sweeps(&self) {
        let on = self.clone();
        let (background, scope) = (&self.0.background, &self.0.scope);
        background.every("LeftBehind.sweep", scope, EVERY, First::After(FIRST), move || {
            let on = on.clone();
            async move {
                if let Err(error) = on.sweep().await {
                    tracing::error!(place = "LeftBehind.sweep", %error, "What settled work left running couldn't be looked for");
                }
            }
        });
    }

    async fn sweep(&self) -> Result<(), ReadError> {
        for task_id in self.idle().await? {
            self.settle(task_id);
        }
        let outlived = stop_marked(&self.0.reads, &self.0.beside, Over::Recorded).await?;
        if !outlived.is_empty() {
            tracing::warn!(?outlived, "What settled work left running wouldn’t stop");
        }
        Ok(())
    }

    /// The settled tasks with an agent left idle on them, by a settling it outlived: not one written to, nor the reviewer of
    /// what a task merged, who waits between turns on its own.
    async fn idle(&self) -> Result<Vec<String>, ReadError> {
        let Some(sessions) = self.0.sessions.sessions() else {
            return Ok(Vec::new());
        };
        let before = self.0.background.clock().now_millis() - IDLE_FOR.as_millis() as i64;
        let is_idle = |on: &Running| {
            let now = on.now();
            now.turn.is_none() && now.last.turn_ended_at.is_some_and(|ended| ended <= before)
        };
        let on_tasks = sessions.on_tasks().into_iter();
        let idle: Vec<(String, String)> = on_tasks
            .filter(|(_, on)| is_idle(on))
            .map(|(task, on)| (task, on.thread_id().to_owned()))
            .collect();
        if idle.is_empty() {
            return Ok(Vec::new());
        }
        let read = move |connection: &Connection| {
            let mut over_now = Vec::new();
            for (task, thread) in idle {
                if over(connection, &task, &thread)? {
                    over_now.push(task);
                }
            }
            Ok::<_, ReadError>(over_now)
        };
        self.0.reads.run(Lane::Background, read).await
    }
}

#[cfg(test)]
mod tests {
    use super::said_of;

    #[test]
    fn what_wouldnt_stop_is_said_by_its_name_or_by_how_many() {
        let named = |names: &[&str]| {
            names
                .iter()
                .map(|name| (*name).to_owned())
                .collect::<Vec<_>>()
        };
        let said = |stuck: &[&str], outlived: &[u32]| said_of(&named(stuck), outlived);
        assert_eq!(said(&[], &[]), None);
        assert_eq!(
            said(&["Dev server"], &[]).as_deref(),
            Some("Couldn’t stop Dev server it left running.")
        );
        assert_eq!(
            said(&[], &[7]).as_deref(),
            Some("Couldn’t stop a process it left running.")
        );
        assert_eq!(
            said(&[], &[7, 8]).as_deref(),
            Some("Couldn’t stop 2 processes it left running.")
        );
        assert_eq!(
            said(&["Dev server"], &[7, 8]).as_deref(),
            Some("Couldn’t stop 2 things it left running.")
        );
    }
}
