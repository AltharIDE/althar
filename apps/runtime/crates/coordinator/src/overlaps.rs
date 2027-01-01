//! A heads-up for leads whose work meets (packages/runtime/src/coordinator/overlaps.ts; docs/architecture/04, "What a lead
//! sees of other tasks"). Where a lead changes files another running task of its project is changing too, by the paths in
//! their changes, uncommitted work included, it is told once which task and which files, so it can read that task's work
//! before it builds a conflict; and the other lead the same of it. Once for each pair, for as long as the tasks last: kept in
//! the record (`task.overlap_noticed`), so neither more edits nor a relaunch say it again. Neither task's chat gets a line
//! for it, as it is about another task.
//!
//! It looks as a lead's call that may change files ends, an edit or a command; as a turn ends, for the other lead at work;
//! and as one starts. Looks wait their turn, one at a time, and a task that asks again while it waits is looked at once. A
//! lead is told only while it is in a turn, and by a note: it starts no turn of its own, and is read with the next.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_agents::connection::{SessionEvent, ToolCallStatus, ToolKind};
use althar_domain::AggregateType;
use althar_git::Git;
use althar_kit::background::{Background, Scope};
use althar_record::json::Json;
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

use crate::situations::{once_of, said_by_althar};

/// What it stands on.
pub struct Parts {
    pub ledger: Ledger,
    pub reads: Reads,
    pub instance: Instance,
    pub git: Git,
    pub sessions: Sessions,
    pub live: Live,
    pub background: Background,
    pub scope: Scope,
}

/// The looks at whether leads' work meets. Cloning it shares it.
#[derive(Clone)]
pub struct Overlaps(Arc<Inner>);

struct Inner {
    parts: Parts,
    /// One look at a time.
    one: tokio::sync::Mutex<()>,
    kept: Mutex<Kept>,
}

#[derive(Default)]
struct Kept {
    /// The tasks waiting for a look: one asking again meanwhile is looked at once.
    waiting: HashSet<String>,
    /// The edits under way, by thread and call: one is looked at as it ends.
    editing: HashSet<(String, String)>,
    /// Each thread's task, where it is a task's own.
    tasks: HashMap<String, Option<String>>,
}

/// An open task of a project, as it is told of.
#[derive(Clone)]
struct Open {
    id: String,
    slug: String,
    title: String,
    project_id: String,
    thread_id: String,
}

/// Another running task, and which of the two leads hasn't been told.
struct Pair {
    other: Open,
    to_me: bool,
    to_them: bool,
}

fn told(connection: &Connection, task_id: &str, other_id: &str) -> Result<bool, ReadError> {
    let found = first(
        connection,
        "SELECT 1 FROM record_events WHERE aggregate_type = 'task' AND aggregate_id = ?1
          AND type = 'task.overlap_noticed' AND json_extract(payload, '$.other') = ?2 LIMIT 1",
        [task_id, other_id],
        |_| Ok(()),
    )?;
    Ok(found.is_some())
}

/// A task's own, and the pairs it makes with the project's other running ones where a lead at work isn't told yet.
fn pairs(
    connection: &Connection,
    task_id: &str,
    running: &HashSet<String>,
    at_work: &HashSet<String>,
) -> Result<Option<(Open, Vec<Pair>)>, ReadError> {
    let mut open = rows(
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
    )?;
    let Some(at) = open.iter().position(|one| one.id == task_id) else {
        return Ok(None);
    };
    let task = open.remove(at);
    let mut pairs = Vec::new();
    for other in open {
        if !running.contains(&other.id) {
            continue;
        }
        let to_me = at_work.contains(task_id) && !told(connection, task_id, &other.id)?;
        let to_them = at_work.contains(&other.id) && !told(connection, &other.id, task_id)?;
        if to_me || to_them {
            pairs.push(Pair {
                other,
                to_me,
                to_them,
            });
        }
    }
    Ok(Some((task, pairs)))
}

/// The heads-up a lead gets of another task changing the files it changes.
fn overlap_words(other: &Open, files: &[String]) -> String {
    let Open { slug, title, .. } = other;
    let named = &files[..files.len().min(8)];
    let more = match files.len() - named.len() {
        0 => String::new(),
        more => format!(" and {more} more"),
    };
    let what = if files.len() == 1 { "a file" } else { "files" };
    let named = named.join(", ");
    format!(
        "Heads-up: another running task, {title} ({slug}), is changing {what} you are changing too: {named}{more}. Before you go further there, read its work with read_task_diff and read_task (read_thread for what it was asked), so yours doesn't conflict with it. You can't message its lead; where you need it to change course, say so in your report. Althar won't say it again for that task."
    )
}

/// Whether a call's end is one: done, or failed, which may have written something first.
fn is_over(status: Option<ToolCallStatus>) -> bool {
    matches!(
        status,
        Some(ToolCallStatus::Completed | ToolCallStatus::Failed)
    )
}

impl Overlaps {
    pub fn new(parts: Parts) -> Self {
        Self(Arc::new(Inner {
            parts,
            one: tokio::sync::Mutex::default(),
            kept: Mutex::default(),
        }))
    }

    /// Hears the leads' calls and turns from now on.
    pub fn begin(&self) {
        let Parts {
            background,
            scope,
            live,
            ..
        } = &self.0.parts;
        let (on, heard) = (self.clone(), live.listen());
        background.run("Overlaps.heard", scope, move |looping| async move {
            let each = |event| on.hears(event);
            Box::pin(looping.stream(&heard, each))
                .await
                .unwrap_or_default();
        });
    }

    /// Hears no more, as the runtime quits: before its agents stop, so no turn the quit ends is looked at as one of theirs.
    pub async fn close(&self) {
        self.0.parts.scope.close().await;
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.0.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn hears(&self, event: LiveEvent) {
        let Some(thread_id) = self.look_after(event) else {
            return;
        };
        match self.task_of(&thread_id).await {
            Ok(Some(task_id)) => self.ask(task_id),
            Ok(None) => {}
            Err(error) => {
                tracing::warn!(%error, "Could not look at whether a lead’s change meets another task’s");
            }
        }
    }

    /// The thread whose task to look at after an event: a call of its that may have changed files ended, or a turn of its
    /// started or ended.
    fn look_after(&self, event: LiveEvent) -> Option<String> {
        let (thread_id, event) = match event {
            LiveEvent::TurnEnded(turn) => return Some(turn.thread_id),
            LiveEvent::TurnStarted(turn) => return Some(turn.thread_id),
            LiveEvent::Agent { thread_id, event } => (thread_id, event),
            _ => return None,
        };
        let changed = match event.as_ref() {
            SessionEvent::ToolCall(call) => {
                let changes = matches!(
                    call.kind,
                    ToolKind::Edit | ToolKind::Delete | ToolKind::Move | ToolKind::Execute
                );
                let over = is_over(Some(call.status));
                if changes && !over {
                    let call = (thread_id.clone(), call.tool_call_id.clone());
                    self.kept().editing.insert(call);
                }
                changes && over
            }
            SessionEvent::ToolCallUpdate(call) if is_over(call.status) => {
                let call = (thread_id.clone(), call.tool_call_id.clone());
                self.kept().editing.remove(&call)
            }
            _ => false,
        };
        changed.then_some(thread_id)
    }

    async fn task_of(&self, thread_id: &str) -> Result<Option<String>, ReadError> {
        if let Some(known) = self.kept().tasks.get(thread_id) {
            return Ok(known.clone());
        }
        let on = thread_id.to_owned();
        let read = (self.0.parts.reads).run(Lane::Background, move |connection| {
            let sql = "SELECT task_id FROM threads WHERE id = ?1 AND kind = 'task'";
            first(connection, sql, [on], |row| row.get(0))
        });
        let task_id: Option<String> = read.await?;
        let mut kept = self.kept();
        kept.tasks.insert(thread_id.to_owned(), task_id.clone());
        Ok(task_id)
    }

    /// Looks at a task once its turn comes; asked again while it waits, still once.
    fn ask(&self, task_id: String) {
        if !self.kept().waiting.insert(task_id.clone()) {
            return;
        }
        let (
            on,
            Parts {
                background, scope, ..
            },
        ) = (self.clone(), &self.0.parts);
        background.fork("Overlaps.look", scope, async move {
            let _one = on.0.one.lock().await;
            on.kept().waiting.remove(&task_id);
            if let Err(error) = Box::pin(on.look(&task_id)).await {
                tracing::warn!(%error, "Could not look at whether a lead’s change meets another task’s");
            }
        });
    }

    /// The tasks with a lead here, and those whose lead is in a turn: one between turns would be told of nothing it is doing.
    fn led(&self) -> (HashSet<String>, HashSet<String>) {
        let (mut running, mut at_work) = (HashSet::new(), HashSet::new());
        for (task_id, on) in self.0.parts.sessions.on_tasks() {
            if matches!(on.thread, ThreadContext::Reviewer(_)) {
                continue;
            }
            if on.in_turn() {
                at_work.insert(task_id.clone());
            }
            running.insert(task_id);
        }
        (running, at_work)
    }

    async fn change_of(&self, task_id: &str) -> Result<TaskChange, ReadError> {
        let Parts {
            reads,
            instance,
            git,
            ..
        } = &self.0.parts;
        let (device, of) = (instance.device_id.clone(), task_id.to_owned());
        let places = reads.run(Lane::Background, move |connection| {
            places_of(connection, &device, &of)
        });
        change_of(git, &places.await?).await
    }

    /// Looks at whether a task's change meets another running task's, and tells both leads of a pair once.
    async fn look(&self, task_id: &str) -> Result<(), SessionError> {
        let (running, at_work) = self.led();
        if !running.contains(task_id) {
            return Ok(());
        }
        let of = task_id.to_owned();
        let read = (self.0.parts.reads).run(Lane::Background, move |connection| {
            pairs(connection, &of, &running, &at_work)
        });
        // Only pairs with a lead at work not told yet: nothing is read for the rest.
        let Some((task, pairs)) = read.await?.filter(|(_, pairs)| !pairs.is_empty()) else {
            return Ok(());
        };
        let mine = self.change_of(task_id).await?;
        if mine.repositories.iter().all(|one| one.files.is_empty()) {
            return Ok(());
        }
        for pair in pairs {
            let Ok(theirs) = self.change_of(&pair.other.id).await else {
                continue;
            };
            if pair.to_me {
                let files = shared_paths(&mine, &theirs);
                self.tell(&task, &pair.other, files).await?;
            }
            if pair.to_them {
                let files = shared_paths(&theirs, &mine);
                self.tell(&pair.other, &task, files).await?;
            }
        }
        Ok(())
    }

    /// Tells a task's lead, once, of another task changing the files it changes, and keeps that it was told.
    async fn tell(&self, to: &Open, about: &Open, files: Vec<String>) -> Result<(), SessionError> {
        // Still in its turn as it is told: reading the changes takes a while, and a turn may have ended meanwhile.
        if files.is_empty() || !self.led().1.contains(&to.id) {
            return Ok(());
        }
        let Parts {
            ledger,
            instance,
            sessions,
            ..
        } = &self.0.parts;
        let body = overlap_words(about, &files);
        let (to_id, about_id) = (to.id.clone(), about.id.clone());
        let known = self.0.parts.reads.run(Lane::Background, move |connection| {
            told(connection, &to_id, &about_id)
        });
        if known.await? {
            return Ok(());
        }
        // A heads-up needs nothing done now: it starts no turn after this one, and waits for no agent's place. Told before it is
        // kept as told, by a command of the pair's, so one that couldn't be is told at a later look, and never twice.
        let once = once_of("overlap", &[&to.id, &about.id]);
        let said = said_by_althar(instance, (&to.thread_id, &once), &body);
        sessions.send(Message { note: true, ..said }).await?;
        let (to_id, project_id) = (to.id.clone(), to.project_id.clone());
        let (about_id, system) = (about.id.clone(), instance.system_id.clone());
        let keeping = ledger.write(None, move |writing| {
            let revision = writing.read(|connection| {
                let sql = "SELECT revision FROM tasks WHERE id = ?1";
                let revision = first(connection, sql, [&to_id], |row| row.get::<_, i64>(0));
                Ok::<_, ActError>(revision?.unwrap_or(1))
            })?;
            let files = Json::List(files.iter().map(|file| file.as_str().into()).collect());
            writing.record(&Fact {
                project_id: Some(&project_id),
                aggregate_type: AggregateType::Task,
                aggregate_id: &to_id,
                revision,
                kind: "task.overlap_noticed",
                payload: fields! { "other" => about_id.as_str(), "files" => files },
                actor_id: &system,
                command_id: None,
            })?;
            Ok::<_, ActError>(())
        });
        Ok(keeping.await?)
    }
}
