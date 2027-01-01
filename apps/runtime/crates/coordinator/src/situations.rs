//! What goes on around a task's thread that its lead hears of (packages/runtime/src/workflow/tasks/situations.ts).
//!
//! A task a lead started (`start_task`) that ends where it never reaches the lead by itself, settled without a change,
//! failed, or stopped by the person: the lead is told once, kept in the record (`task.parent_told`), and wakes to take it
//! in. Its chat gets no line for it. One whose change went to a pull request is said by the review's and the pull request's
//! own ways.
//!
//! A call that waits while the person is away: one that reached a device of theirs and has waited past [`AWAY_AFTER`] since
//! holds its lead's turn no longer. The lead is refused it with a word saying so, and told when they answer
//! (`saying.rs`, and a task's lead by its runs).

use std::time::Duration;

use althar_domain::AggregateType;
use althar_kit::background::{Background, First, Scope};
use althar_kit::js::{self, date_parse};
use althar_record::json::sha256_hex;
use althar_record::rusqlite::Connection;
use althar_record::{Envelope, Fact, Ledger, fields};
use althar_rt_place::policy::permissions::Permissions;
use althar_rt_sessions::sessions::Sessions;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Instance, Lane, ReadError, Reads};

/// How long a request that reached the person's device waits before its lead goes on without the answer: three minutes.
const AWAY_AFTER: i64 = 3 * 60 * 1000;

/// How often both are looked at.
const LOOK_EVERY: Duration = Duration::from_secs(15);

/// How much of a report's first sentence its line says.
const LINE: usize = 160;

/// What it stands on.
#[derive(Clone)]
pub struct Parts {
    pub ledger: Ledger,
    pub reads: Reads,
    pub instance: Instance,
    pub sessions: Sessions,
    pub permissions: Permissions,
}

/// What goes on around the threads. Cloning it shares it.
#[derive(Clone)]
pub struct Situations(Parts);

/// How a child ended, as its parent's news says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ended {
    Unchanged,
    Failed,
    Stopped,
}

impl Ended {
    fn as_str(self) -> &'static str {
        match self {
            Self::Unchanged => "unchanged",
            Self::Failed => "failed",
            Self::Stopped => "stopped",
        }
    }
}

/// A child that ended and whose parent hasn't been told.
struct Child {
    id: String,
    slug: String,
    title: String,
    thread_id: String,
    project_id: String,
    revision: i64,
    how: Ended,
    parent_id: String,
    parent_thread_id: String,
    parent_open: bool,
}

fn ended(connection: &Connection, person_id: &str) -> Result<Vec<Child>, ReadError> {
    let found = rows(
        connection,
        "SELECT k.id, k.slug, k.title, t.id, k.project_id, k.revision, k.state,
            (SELECT state FROM runs WHERE task_id = k.id ORDER BY created_at DESC, rowid DESC LIMIT 1),
            (SELECT count(*) FROM external_links l WHERE l.task_id = k.id AND l.kind = 'change'),
            k.parent_task_id, pt.id, p.state,
            (SELECT actor_id FROM record_events e WHERE e.aggregate_type = 'task' AND e.aggregate_id = k.id AND e.type = 'task.abandoned'
              ORDER BY e.sequence DESC LIMIT 1)
          FROM tasks k
          JOIN tasks p ON p.id = k.parent_task_id
          JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
          JOIN threads pt ON pt.task_id = p.id AND pt.kind = 'task'
          WHERE k.parent_task_id IS NOT NULL
            AND NOT EXISTS (SELECT 1 FROM record_events e WHERE e.aggregate_type = 'task' AND e.aggregate_id = k.id AND e.type = 'task.parent_told')",
        [],
        |row| {
            let (state, run): (String, Option<String>) = (row.get(6)?, row.get(7)?);
            let (changes, stopped_by): (i64, Option<String>) = (row.get(8)?, row.get(12)?);
            let how = match state.as_str() {
                "abandoned" => (stopped_by.as_deref() == Some(person_id)).then_some(Ended::Stopped),
                "done" => (changes == 0).then_some(Ended::Unchanged),
                _ => (run.as_deref() == Some("failed")).then_some(Ended::Failed),
            };
            let Some(how) = how else {
                return Ok(None);
            };
            Ok(Some(Child {
                id: row.get(0)?,
                slug: row.get(1)?,
                title: row.get(2)?,
                thread_id: row.get(3)?,
                project_id: row.get(4)?,
                revision: row.get(5)?,
                how,
                parent_id: row.get(9)?,
                parent_thread_id: row.get(10)?,
                parent_open: row.get::<_, String>(11)? == "open",
            }))
        },
    )?;
    Ok(found.into_iter().flatten().collect())
}

/// What a child's last report said, in a line.
fn report_of(connection: &Connection, thread_id: &str) -> Result<Option<String>, ReadError> {
    let said: Option<Option<String>> = first(
        connection,
        "SELECT json_extract(content, '$.summary') FROM thread_items
          WHERE thread_id = ?1 AND kind = 'step_result' ORDER BY sequence DESC LIMIT 1",
        [thread_id],
        |row| row.get(0),
    )?;
    Ok(said.flatten().and_then(|summary| report_line(&summary)))
}

/// A report in a line: its first sentence, cut short.
fn report_line(summary: &str) -> Option<String> {
    let words: Vec<&str> = (summary.split(js::is_space))
        .filter(|word| !word.is_empty())
        .collect();
    let ends = words
        .iter()
        .position(|word| word.ends_with(['.', '!', '?']));
    let line = words[..ends.map_or(words.len(), |at| at + 1)].join(" ");
    if line.is_empty() {
        return None;
    }
    if js::length(&line) <= LINE {
        return Some(line);
    }
    let cut = js::slice_to(&line, LINE - 3);
    Some(format!("{}…", js::trim_end(&cut)))
}

fn ended_news(child: &Child, why: Option<&str>) -> String {
    let Child { title, slug, .. } = child;
    let ended = match child.how {
        Ended::Stopped => "was stopped by the person",
        Ended::Failed => "failed",
        Ended::Unchanged => "is settled without a change",
    };
    let report = why.map_or_else(String::new, |why| format!(" Its report: {why}"));
    format!(
        "News from Althar: {title} ({slug}), the task you started, {ended}.{report} read_task shows the rest. Take it into your work, and say in your report what it means for it."
    )
}

/// The calls that wait, not set aside, which reached a device of the person's by `before`.
fn left_waiting(connection: &Connection, before: i64) -> Result<Vec<String>, ReadError> {
    let reached = rows(
        connection,
        "SELECT id, json_extract(payload, '$.reached.at') FROM attention_requests
          WHERE kind = 'permission' AND state = 'open' AND coalesce(json_extract(payload, '$.setAside'), 0) != 1
            AND json_extract(payload, '$.reached.at') IS NOT NULL",
        [],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    let waited = |at: &str| date_parse(at).is_some_and(|at| at <= before);
    let ids = reached.into_iter().filter(|(_, at)| waited(at));
    Ok(ids.map(|(id, _)| id).collect())
}

impl Situations {
    pub fn new(parts: Parts) -> Self {
        Self(parts)
    }

    /// Looks at the children that ended and the calls that wait, now and from now on.
    pub fn begin(&self, background: &Background, scope: &Scope) {
        let (on, clock) = (self.clone(), background.clock().clone());
        background.every(
            "Situations.look",
            scope,
            LOOK_EVERY,
            First::Now,
            move || {
                let (on, now) = (on.clone(), clock.now_millis());
                Box::pin(async move {
                    if let Err(error) = on.look(now).await {
                        tracing::warn!(%error, "Could not look at the work around a thread");
                    }
                })
            },
        );
    }

    async fn look(&self, now: i64) -> Result<(), SessionError> {
        let person = self.0.instance.person_id.clone();
        let children = (self.0.reads).run(Lane::Background, move |connection| {
            ended(connection, &person)
        });
        for child in children.await? {
            // Each on its own: one whose lead can't be told, or started, keeps none of the others waiting.
            if let Err(error) = self.tell_parent(child).await {
                tracing::warn!(%error, "Could not tell a lead how a task it started ended");
            }
        }
        let waiting = (self.0.reads).run(Lane::Background, move |connection| {
            left_waiting(connection, now - AWAY_AFTER)
        });
        for call in waiting.await? {
            self.0.permissions.set_aside(&call).await?;
        }
        Ok(())
    }

    /// Tells a child's parent how it ended, once: its lead, after its turn, started again where it stopped.
    async fn tell_parent(&self, child: Child) -> Result<(), SessionError> {
        let Parts {
            ledger,
            reads,
            instance,
            sessions,
            ..
        } = &self.0;
        let on = child.thread_id.clone();
        let why = reads.run(Lane::Background, move |connection| {
            report_of(connection, &on)
        });
        let body = ended_news(&child, why.await?.as_deref());
        let system = instance.system_id.clone();
        let (thread_id, open) = (child.parent_thread_id.clone(), child.parent_open);
        let led = sessions.on(&thread_id).is_some();
        // Told before it is kept as told, by a command of the child's, so one that couldn't be is told at the next look, and
        // never twice.
        if open {
            let once = once_of("parent_told", &[&child.id, &child.parent_id]);
            let told = said_by_althar(instance, (&thread_id, &once), &body);
            sessions.send(told).await?;
        }
        let keeping = ledger.write(None, move |writing| {
            writing.record(&Fact {
                project_id: Some(&child.project_id),
                aggregate_type: AggregateType::Task,
                aggregate_id: &child.id,
                revision: child.revision,
                kind: "task.parent_told",
                payload: fields! {
                    "how" => child.how.as_str(),
                    "parent" => child.parent_id.as_str(),
                },
                actor_id: &system,
                command_id: None,
            })?;
            Ok::<_, ActError>(())
        });
        keeping.await?;
        if open && !led {
            sessions.start_last(&thread_id).await?;
        }
        Ok(())
    }
}

/// The command of something Althar tells a lead once, by what it is and whom it is of: told again, it is the same message.
pub(crate) fn once_of(what: &str, of: &[&str]) -> String {
    let of: Vec<&str> = std::iter::once(what).chain(of.iter().copied()).collect();
    format!("cmd_{}", &sha256_hex(&of.join("\0"))[..32])
}

/// Something Althar tells a thread's agent after its turn, by its command, which its thread doesn't show.
pub(crate) fn said_by_althar(
    instance: &Instance,
    (thread_id, once): (&str, &str),
    body: &str,
) -> Message {
    let envelope = Envelope {
        command_id: once.to_owned(),
        command_type: "thread.send",
        actor_id: instance.system_id.clone(),
        on_behalf_of: None,
        device_id: instance.device_id.clone(),
        aggregate_id: None,
        payload: fields! { "threadId" => thread_id },
    };
    Message {
        quiet: true,
        ..Message::of(envelope, thread_id, body)
    }
}

#[cfg(test)]
mod tests {
    use super::report_line;

    #[test]
    fn a_childs_report_is_one_short_line() {
        let said = "Codex’s sandbox has no\n network switch. I tried two other ways.";
        let line = report_line(said);
        assert_eq!(
            line.as_deref(),
            Some("Codex’s sandbox has no network switch.")
        );
        assert_eq!(report_line(" \n "), None);
        assert_eq!(report_line("v1.2 is out").as_deref(), Some("v1.2 is out"));
        let long = report_line(&"x".repeat(200)).unwrap();
        assert_eq!(long.chars().count(), 158);
    }
}
