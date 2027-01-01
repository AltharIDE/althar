//! A heads-up for leads whose work meets (packages/runtime/src/coordinator/overlaps.ts; docs/architecture/04, "What a lead sees of
//! other tasks"). When a lead changes files another running task of the project is changing too, by the paths in their changes,
//! uncommitted work included, Althar tells it once which task and which files, so it can read that task's work before it builds a
//! conflict; and tells the other lead the same of it. Once for each pair of tasks, for as long as the tasks last: the record keeps
//! it (`task.overlap_noticed`), so neither more edits nor a relaunch say it again. The lead hears it as a quiet message; neither
//! task's chat gets a line for it, as it is about another task.
//!
//! It looks as a lead's call that may change files ends, an edit or a command, while the lead is still in its turn; as a turn ends,
//! for the other lead at work; and as a lead's turn starts. Looks wait their turn, one at a time, and a task that asks again while
//! it waits is looked at once. A lead is told only while it is in a turn, at work on the task. The heads-up is a note: it starts no
//! turn of its own, nor waits for a place among the agents at work, and the lead reads it with its next turn.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_agents::connection::{SessionEvent, ToolCallStatus, ToolKind};
use althar_domain::AggregateType;
use althar_git::Git;
use althar_kit::background::{Background, KeyedLock, Scope};
use althar_record::rusqlite::Connection;
use althar_record::{Fact, Ledger, fields};
use althar_rt_place::worktrees::other_tasks::{TaskChange, change_of, places_of, shared_paths};
use althar_rt_sessions::sessions::Sessions;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_sessions::state::thread::ThreadContext;
use althar_rt_store::live::{Live, LiveEvent};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Instance, Lane, ReadError, Reads};

use crate::situations::own_word;

/// How many files the heads-up names.
const NAMED: usize = 8;

/// What they stand on.
#[derive(Clone)]
pub struct Parts {
    pub ledger: Ledger,
    pub reads: Reads,
    pub instance: Instance,
    pub sessions: Sessions,
    pub git: Git,
    pub background: Background,
    pub scope: Arc<Scope>,
}

/// Cloning it shares it.
#[derive(Clone)]
pub struct Overlaps(Arc<Inner>);

struct Inner {
    parts: Parts,
    /// One look at a time.
    one: KeyedLock,
    heard: Mutex<Heard>,
}

#[derive(Default)]
struct Heard {
    /// The tasks waiting for a look: one asking again meanwhile is looked at once.
    waiting: HashSet<String>,
    /// The edits under way, by thread and call: one is looked at as it ends.
    editing: HashSet<(String, String)>,
    /// The task of each thread heard from; none for a thread that is no task's own.
    tasks: HashMap<String, Option<String>>,
}

/// An open task, as its lead is told of it or hears of another.
#[derive(Clone, Debug)]
struct Open {
    id: String,
    slug: String,
    title: String,
    project_id: String,
    thread_id: String,
}

/// The project's open tasks, a task's own among them, the first made first.
fn open_beside(connection: &Connection, task_id: &str) -> Result<Vec<Open>, ReadError> {
    rows(
        connection,
        "SELECT k.id, k.slug, k.title, k.project_id, t.id FROM tasks k
            JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
            WHERE k.state = 'open' AND k.project_id = (SELECT project_id FROM tasks WHERE id = ?1)
            ORDER BY k.created_at, k.rowid",
        [task_id],
        |row| {
            Ok(Open {
                id: row.get(0)?,
                slug: row.get(1)?,
                title: row.get(2)?,
                project_id: row.get(3)?,
                thread_id: row.get(4)?,
            })
        },
    )
}

/// Whether a task's lead was told of another task's work once already.
fn was_told(connection: &Connection, task_id: &str, other_id: &str) -> Result<bool, ReadError> {
    let told = "SELECT 1 FROM record_events WHERE aggregate_type = 'task' AND aggregate_id = ?1
              AND type = 'task.overlap_noticed' AND json_extract(payload, '$.other') = ?2 LIMIT 1";
    let told: Option<i64> = first(connection, told, [task_id, other_id], |row| row.get(0))?;
    Ok(told.is_some())
}

/// The heads-up a lead gets of another task changing the files it changes.
fn overlap_words((title, slug): (&str, &str), files: &[String]) -> String {
    let named = files[..files.len().min(NAMED)].join(", ");
    let more = match files.len().saturating_sub(NAMED) {
        0 => String::new(),
        more => format!(" and {more} more"),
    };
    let what = if files.len() == 1 { "a file" } else { "files" };
    format!(
        "Heads-up: another running task, {title} ({slug}), is changing {what} you are changing too: {named}{more}. Before you go further there, read its work with read_task_diff and read_task (read_thread for what it was asked), so yours doesn't conflict with it. You can't message its lead; where you need it to change course, say so in your report. Althar won't say it again for that task."
    )
}

/// The tasks with a session on them that isn't a reviewer's, and those of them in a turn.
struct Running {
    on: HashSet<String>,
    at_work: HashSet<String>,
}

impl Overlaps {
    /// Listens for what agents do from now on, for as long as its scope lasts.
    pub fn begin(parts: Parts, live: &Live) -> Self {
        let this = Self(Arc::new(Inner {
            parts,
            one: KeyedLock::default(),
            heard: Mutex::default(),
        }));
        let (on, events) = (this.clone(), live.listen());
        let Parts {
            background, scope, ..
        } = &this.0.parts;
        background.run("Overlaps.heard", scope, move |looping| async move {
            let each = |event| on.hears(event);
            Box::pin(looping.stream(&events, each)).await.unwrap_or(())
        });
        this
    }

    /// Listens no more, as Althar quits: a turn its stop ends is no time to look.
    pub async fn close(&self) {
        self.0.parts.scope.close().await;
    }

    fn heard(&self) -> MutexGuard<'_, Heard> {
        // Each change of it is one call, so a panic while it was held left it whole.
        self.0.heard.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The thread of an event that is a time to look: a call that may have changed files ended, an edit or a command (one that
    /// failed may have written something first), while its lead is still in its turn; a turn ended, for the other lead at work; or
    /// a turn started, for a lead that was between turns when its overlap was first seen.
    fn looks_at(&self, event: LiveEvent) -> Option<String> {
        let ended = |status: Option<ToolCallStatus>| {
            matches!(
                status,
                Some(ToolCallStatus::Completed | ToolCallStatus::Failed)
            )
        };
        let changes = |kind: ToolKind| {
            matches!(
                kind,
                ToolKind::Edit | ToolKind::Delete | ToolKind::Move | ToolKind::Execute
            )
        };
        match event {
            LiveEvent::TurnEnded(turn) => Some(turn.thread_id),
            LiveEvent::TurnStarted(turn) => Some(turn.thread_id),
            LiveEvent::Agent { thread_id, event } => match event.as_ref() {
                SessionEvent::ToolCall(call) if changes(call.kind) => {
                    if ended(Some(call.status)) {
                        return Some(thread_id);
                    }
                    let call = (thread_id, call.tool_call_id.clone());
                    self.heard().editing.insert(call);
                    None
                }
                SessionEvent::ToolCallUpdate(call) if ended(call.status) => {
                    let call = (thread_id, call.tool_call_id.clone());
                    self.heard().editing.remove(&call).then_some(call.0)
                }
                _ => None,
            },
            _ => None,
        }
    }

    async fn hears(&self, event: LiveEvent) {
        let Some(thread_id) = self.looks_at(event) else {
            return;
        };
        match self.task_of(thread_id).await {
            Ok(Some(task_id)) => self.asks(task_id),
            Ok(None) => {}
            Err(error) => warn(&error),
        }
    }

    async fn task_of(&self, thread_id: String) -> Result<Option<String>, ReadError> {
        if let Some(known) = self.heard().tasks.get(&thread_id) {
            return Ok(known.clone());
        }
        let id = thread_id.clone();
        let read = self.0.parts.reads.run(Lane::Background, move |connection| {
            let task = "SELECT task_id FROM threads WHERE id = ?1 AND kind = 'task'";
            first(connection, task, [&id], |row| row.get::<_, String>(0))
        });
        let task_id = read.await?;
        self.heard().tasks.insert(thread_id, task_id.clone());
        Ok(task_id)
    }

    /// Looks at a task once its turn comes; asked again while it waits, still once.
    fn asks(&self, task_id: String) {
        if !self.heard().waiting.insert(task_id.clone()) {
            return;
        }
        let on = self.clone();
        let Parts {
            background, scope, ..
        } = &self.0.parts;
        background.fork("Overlaps.look", scope, async move {
            let looking = async {
                on.heard().waiting.remove(&task_id);
                if let Err(error) = Box::pin(on.look(&task_id)).await {
                    warn(&error);
                }
            };
            on.0.one.with_lock("look", looking).await;
        });
    }

    fn running(&self) -> Running {
        let on = self.0.parts.sessions.on_tasks().into_iter();
        let leads: Vec<_> = on
            .filter(|(_, on)| !matches!(on.thread, ThreadContext::Reviewer(_)))
            .collect();
        Running {
            at_work: (leads.iter().filter(|(_, on)| on.in_turn()))
                .map(|(task, _)| task.clone())
                .collect(),
            on: leads.into_iter().map(|(task, _)| task).collect(),
        }
    }

    async fn changed(&self, task_id: &str) -> Result<TaskChange, ReadError> {
        let Parts {
            reads,
            instance,
            git,
            ..
        } = &self.0.parts;
        let (device_id, task_id) = (instance.device_id.clone(), task_id.to_owned());
        let places = reads.run(Lane::Background, move |connection| {
            places_of(connection, &device_id, &task_id)
        });
        change_of(git, &places.await?).await
    }

    /// Looks at whether a task's change meets another running task's, and tells both leads of a pair once.
    async fn look(&self, task_id: &str) -> Result<(), SessionError> {
        let Running { on, at_work } = self.running();
        if !on.contains(task_id) {
            return Ok(());
        }
        let id = task_id.to_owned();
        // Only pairs with a lead at work not told yet: nothing is read for the rest.
        let read = self.0.parts.reads.run(Lane::Background, move |connection| {
            let open = open_beside(connection, &id)?;
            let Some(task) = open.iter().find(|one| one.id == id).cloned() else {
                return Ok(None);
            };
            let mut others = Vec::new();
            for other in open {
                if other.id == id || !on.contains(&other.id) {
                    continue;
                }
                let to_me = at_work.contains(&id) && !was_told(connection, &id, &other.id)?;
                let to_them = at_work.contains(&other.id) && !was_told(connection, &other.id, &id)?;
                if to_me || to_them {
                    others.push((other, to_me, to_them));
                }
            }
            Ok(Some((task, others)))
        });
        let Some((task, others)) = read.await? else {
            return Ok(());
        };
        if others.is_empty() {
            return Ok(());
        }
        let mine = self.changed(task_id).await?;
        if mine.repositories.iter().all(|one| one.files.is_empty()) {
            return Ok(());
        }
        for (other, to_me, to_them) in others {
            let Ok(theirs) = self.changed(&other.id).await else {
                continue;
            };
            let shared = shared_paths(&mine, &theirs);
            if shared.is_empty() {
                continue;
            }
            if to_me {
                self.tells(&task, &other, shared).await?;
            }
            if to_them {
                self.tells(&other, &task, shared_paths(&theirs, &mine))
                    .await?;
            }
        }
        Ok(())
    }

    /// Tells a task's lead, once, of another task changing the files it changes, and keeps that it was told.
    async fn tells(&self, to: &Open, about: &Open, files: Vec<String>) -> Result<(), SessionError> {
        let Parts {
            ledger,
            reads,
            instance,
            sessions,
            ..
        } = &self.0.parts;
        let (to_id, about_id) = (to.id.clone(), about.id.clone());
        let told = reads.run(Lane::Background, move |connection| {
            was_told(connection, &to_id, &about_id)
        });
        // Still in its turn as it is told: reading the changes takes a while, and a turn may have ended meanwhile.
        if files.is_empty() || told.await? || !self.running().at_work.contains(&to.id) {
            return Ok(());
        }
        let body = overlap_words((&about.title, &about.slug), &files);
        let (task, other_id) = (to.clone(), about.id.clone());
        let system_id = instance.system_id.clone();
        let kept = ledger.write(None, move |writing| {
            let revision: Option<i64> = writing.read(|connection| {
                let revision = "SELECT revision FROM tasks WHERE id = ?1";
                let read = first(connection, revision, [&task.id], |row| row.get(0));
                read.map_err(ActError::from)
            })?;
            writing.record(&Fact {
                project_id: Some(&task.project_id),
                aggregate_type: AggregateType::Task,
                aggregate_id: &task.id,
                revision: revision.unwrap_or(1),
                kind: "task.overlap_noticed",
                payload: fields! { "other" => other_id.as_str(), "files" => files },
                actor_id: &system_id,
                command_id: None,
            })?;
            Ok::<_, ActError>(())
        });
        kept.await?;
        // Only the lead hears of it, quietly. It needs nothing done now: it starts no turn after this one, and waits for no agent's
        // place, but is read with the lead's next turn.
        let envelope = own_word(ledger, instance, &to.thread_id, &body)?;
        let heads_up = Message {
            quiet: true,
            note: true,
            ..Message::of(envelope, &to.thread_id, &body)
        };
        sessions.send(heads_up).await?;
        Ok(())
    }
}

fn warn(error: &dyn std::fmt::Display) {
    tracing::warn!(%error, "Could not look at whether a lead’s change meets another task’s");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_heads_up_names_a_few_files_and_how_many_more() {
        let files = |count: usize| (1..=count).map(|n| format!("{n}.ts")).collect::<Vec<_>>();
        let words = |count| overlap_words(("Round it", "round-it"), &files(count));
        assert!(words(1).contains(
            "Round it (round-it), is changing a file you are changing too: 1.ts. Before"
        ));
        assert!(words(8).contains("changing files you are changing too: 1.ts, 2.ts, 3.ts, 4.ts, 5.ts, 6.ts, 7.ts, 8.ts. Before"));
        assert!(words(10).contains("8.ts and 2 more. Before"));
    }
}
