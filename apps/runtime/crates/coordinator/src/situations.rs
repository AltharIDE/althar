//! What Althar tells a lead of the work around it (packages/runtime/src/workflow/tasks/situations.ts; ADR-097, "Situations"): that
//! a task it started ended without reaching it, and to go on without a call that waits while the person is away. What the person
//! then answers of that call is told by what follows from the answer (`Situations.answered`, `saying.rs` and the runs').
//!
//! A task a lead started that is settled without a change, failed, or stopped by the person doesn't reach its parent by itself.
//! Once, its lead is given the news, which starts it if it stopped, as `message_lead` does. The parent's chat has no line for it:
//! its one line about the child is where the lead started it. The record keeps that it was told (`task.parent_told`), so neither a
//! later look nor a relaunch says it again.

use std::time::Duration;

use althar_domain::AggregateType;
use althar_kit::background::{Background, First, Scope};
use althar_kit::clock::SharedClock;
use althar_kit::js;
use althar_record::rusqlite::Connection;
use althar_record::{Envelope, Fact, Ledger, fields};
use althar_rt_place::policy::permissions::Permissions;
use althar_rt_sessions::sessions::Sessions;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Instance, Lane, ReadError, Reads};

/// How long a request waits after it reached the person's device before its lead is let go on without it.
const AWAY_AFTER: Duration = Duration::from_mins(3);
/// How often both are looked at.
const LOOK_EVERY: Duration = Duration::from_secs(15);
/// How much of a child's report is said.
const REPORT: usize = 160;

/// What they stand on.
#[derive(Clone)]
pub struct Parts {
    pub ledger: Ledger,
    pub reads: Reads,
    pub instance: Instance,
    pub sessions: Sessions,
    pub permissions: Permissions,
    pub clock: SharedClock,
}

/// Cloning it shares it.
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

/// A task a lead started that ended.
#[derive(Debug)]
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
    parent_is_open: bool,
}

/// The children that ended and whose parent hasn't been told, by how.
fn ended(connection: &Connection, person_id: &str) -> Result<Vec<Child>, ReadError> {
    let children = "SELECT k.id, k.slug, k.title, t.id, k.project_id, k.revision, k.state,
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
            AND NOT EXISTS (SELECT 1 FROM record_events e WHERE e.aggregate_type = 'task' AND e.aggregate_id = k.id AND e.type = 'task.parent_told')";
    let found = rows(connection, children, [], |row| {
        let (state, run): (String, Option<String>) = (row.get(6)?, row.get(7)?);
        let (changes, stopped_by): (i64, Option<String>) = (row.get(8)?, row.get(12)?);
        let how = match state.as_str() {
            "abandoned" => (stopped_by.as_deref() == Some(person_id)).then_some(Ended::Stopped),
            "done" => (changes == 0).then_some(Ended::Unchanged),
            _ => (run.as_deref() == Some("failed")).then_some(Ended::Failed),
        };
        let Some(how) = how else { return Ok(None) };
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
            parent_is_open: row.get::<_, String>(11)? == "open",
        }))
    })?;
    Ok(found.into_iter().flatten().collect())
}

/// What a child's last report said: its summary.
fn summary_of(connection: &Connection, thread_id: &str) -> Result<Option<String>, ReadError> {
    let report = "SELECT json_extract(content, '$.summary') FROM thread_items
            WHERE thread_id = ?1 AND kind = 'step_result' ORDER BY sequence DESC LIMIT 1";
    let summary = first(connection, report, [thread_id], |row| row.get(0))?;
    Ok(summary.flatten())
}

/// What a child's report said, in a line: its first sentence, cut short.
fn report_line(summary: &str) -> Option<String> {
    let words = summary.split(js::is_space).filter(|word| !word.is_empty());
    let line = words.collect::<Vec<_>>().join(" ");
    let end = line
        .match_indices(' ')
        .map(|(at, _)| at)
        .find(|at| line[..*at].ends_with(['.', '!', '?']));
    let sentence = end.map_or(line.as_str(), |end| &line[..end]);
    if sentence.is_empty() {
        return None;
    }
    Some(match js::length(sentence) > REPORT {
        true => {
            let cut = js::slice_to(sentence, REPORT - 3);
            format!("{}…", js::trim_end(&cut))
        }
        false => sentence.to_owned(),
    })
}

/// What the parent's lead is told: the child, how it ended, its report.
fn ended_news((title, slug): (&str, &str), how: Ended, report: Option<&str>) -> String {
    let ended = match how {
        Ended::Stopped => "was stopped by the person",
        Ended::Failed => "failed",
        Ended::Unchanged => "is settled without a change",
    };
    let report = report.map_or(String::new(), |report| format!(" Its report: {report}"));
    format!(
        "News from Althar: {title} ({slug}), the task you started, {ended}.{report} read_task shows the rest. Take it into your work, and say in your report what it means for it."
    )
}

/// The calls that wait on the person since they reached one of their devices, each with when it did.
fn reached(connection: &Connection) -> Result<Vec<(String, Option<String>)>, ReadError> {
    rows(
        connection,
        "SELECT id, json_extract(payload, '$.reached.at') FROM attention_requests
          WHERE kind = 'permission' AND state = 'open' AND coalesce(json_extract(payload, '$.setAside'), 0) != 1
            AND json_extract(payload, '$.reached.at') IS NOT NULL",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
}

/// A word of Althar's own to a thread, a new one each time.
pub(crate) fn own_word(
    ledger: &Ledger,
    instance: &Instance,
    thread_id: &str,
    body: &str,
) -> Result<Envelope, ActError> {
    Ok(Envelope {
        command_id: ledger.making().id_as("cmd")?,
        command_type: "thread.send",
        actor_id: instance.system_id.clone(),
        on_behalf_of: None,
        device_id: instance.device_id.clone(),
        aggregate_id: None,
        payload: fields! { "threadId" => thread_id, "body" => body },
    })
}

impl Situations {
    pub fn new(parts: Parts) -> Self {
        Self(parts)
    }

    /// Looks at both now, and every little while for as long as `scope` lasts.
    pub fn begin(&self, background: &Background, scope: &Scope) {
        let situations = self.clone();
        background.every(
            "Situations.look",
            scope,
            LOOK_EVERY,
            First::Now,
            move || {
                let situations = situations.clone();
                async move {
                    if let Err(error) = Box::pin(situations.look()).await {
                        tracing::warn!(%error, "Could not look at the work around a thread");
                    }
                }
            },
        );
    }

    async fn look(&self) -> Result<(), SessionError> {
        let person_id = self.0.instance.person_id.clone();
        let children = (self.0.reads).run(Lane::Background, move |connection| {
            ended(connection, &person_id)
        });
        for child in children.await? {
            self.tells_parent(child).await?;
        }
        self.goes_on_without().await
    }

    async fn tells_parent(&self, child: Child) -> Result<(), SessionError> {
        let Parts {
            ledger,
            reads,
            instance,
            sessions,
            ..
        } = &self.0;
        let thread_id = child.thread_id.clone();
        let summary = reads.run(Lane::Background, move |connection| {
            summary_of(connection, &thread_id)
        });
        let report = summary.await?.as_deref().and_then(report_line);
        let body = ended_news((&child.title, &child.slug), child.how, report.as_deref());
        let (parent, is_open) = (child.parent_thread_id.clone(), child.parent_is_open);
        let system_id = instance.system_id.clone();
        let told = ledger.write(None, move |writing| {
            writing.record(&Fact {
                project_id: Some(&child.project_id),
                aggregate_type: AggregateType::Task,
                aggregate_id: &child.id,
                revision: child.revision,
                kind: "task.parent_told",
                payload: fields! { "how" => child.how.as_str(), "parent" => child.parent_id.as_str() },
                actor_id: &system_id,
                command_id: None,
            })?;
            Ok::<_, ActError>(())
        });
        told.await?;
        // News that wakes the parent's lead: after its turn, starting it if it stopped.
        if !is_open {
            return Ok(());
        }
        let leads = sessions.on(&parent).is_some();
        let envelope = own_word(ledger, instance, &parent, &body)?;
        let news = Message {
            quiet: true,
            ..Message::of(envelope, &parent, &body)
        };
        sessions.send(news).await?;
        if !leads {
            sessions.start_last(&parent).await?;
        }
        Ok(())
    }

    /// Lets the leads of requests that reached the person's device, and waited, go on without the answer.
    async fn goes_on_without(&self) -> Result<(), SessionError> {
        let waiting = self.0.reads.run(Lane::Background, reached).await?;
        let now = self.0.clock.now_millis();
        let long = i64::try_from(AWAY_AFTER.as_millis()).unwrap_or(i64::MAX);
        for (attention_id, at) in waiting {
            let at = at.as_deref().and_then(js::date_parse);
            if at.is_some_and(|at| now - at >= long) {
                self.0.permissions.set_aside(&attention_id).await?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "situations_tests.rs"]
mod tests;
