//! A project's coordinator as its screen opens on it (`coordinator`, packages/runtime/src/read/queries/thread.ts): the agent
//! on it, a page of its conversation within its view, and what the project runs and where it is hosted.

use std::sync::Arc;

use althar_kit::clock::iso_of_millis;
use althar_kit::time::{Slot, Zone, instant_of, local_of};
use althar_rt_place::agents::Agents;
use althar_rt_place::agents::accounts::limits::SameModels;
use althar_rt_place::agents::models::coordinator::suggested_coordinator;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError, chat_view};
use althar_wire::generated::{
    ConversationView, CoordinatorSnapshot, CoordinatorSnapshotAccepting,
    CoordinatorSnapshotProject, CoordinatorSnapshotSuggested,
};
use rusqlite::Connection;
use serde_json::Value;

use super::held::HeldSessions;
use super::host::host_for;
use super::page::{Asking, conversation};
use super::runnables::runnables;
use super::session::{self, NeedsModels, session};
use super::snapshot::Beside;
use super::spending::{SpendingOf, spending};
use crate::cards::{Cards, whole};
use crate::json::made;
use crate::nulls::with_nulls;
use crate::standing::facts::Facts;
use crate::{Queries, Reading, feed};

/// The project's coordinator, a page of its conversation at a time. What Althar runs of the project isn't the record's:
/// whoever answers with this says it.
pub async fn coordinator(
    queries: &Queries,
    lane: Lane,
    beside: &Beside,
    project_id: String,
    asking: Asking,
) -> Result<CoordinatorSnapshot, ActError> {
    let mut models: Option<Arc<SameModels>> = None;
    let mut opened = loop {
        let (project_id, held) = (project_id.clone(), beside.held.clone());
        let (agents, asked) = (beside.paying.agents.clone(), models.clone());
        let read = queries.read_cards(lane, move |connection, reading| {
            let opening = Opening {
                project_id: &project_id,
                asking,
                agents: &agents,
                held: &*held,
                models: asked.as_deref(),
            };
            opening.read(connection, reading)
        });
        match read.await? {
            Ok(opened) => break opened,
            Err(NeedsModels) => {
                models = Some(Arc::new(beside.limits.same_models().await?));
            }
        }
    };
    let suggested = suggested_coordinator(&beside.limits, &project_id).await?;
    opened.suggested = suggested.map(|one| CoordinatorSnapshotSuggested {
        agent_id: one.agent_id,
        agent_name: one.agent_name,
        available: one.available,
        effort: one.effort,
        model: one.model,
        ..Default::default()
    });
    // What it used today of each account it ran on: a reading that fails leaves it out, never the thread (ADR-084).
    let today = SpendingOf::Thread {
        id: opened.thread_id.clone(),
        since: iso_of_millis(midnight(queries.reading.clock.now_millis(), &Zone::local())),
    };
    let used = spending(queries, lane, &beside.paying, today).await;
    let used = used.unwrap_or_else(|error| {
        tracing::warn!(error = %error, "Could not read what a coordinator used of its accounts");
        Vec::new()
    });
    opened.usage = Some(made(
        || "a coordinator's usage".to_owned(),
        Value::Array(used),
    )?);
    Ok(opened)
}

/// When this computer's day began.
fn midnight(now: i64, zone: &Zone) -> i64 {
    let day = local_of(now, zone).date();
    Slot::new(day.year(), day.month(), day.day(), 0, 0).map_or(now, |slot| instant_of(slot, zone))
}

struct Opening<'a> {
    project_id: &'a str,
    asking: Asking,
    agents: &'a Agents,
    held: &'a dyn HeldSessions,
    models: Option<&'a SameModels>,
}

impl Opening<'_> {
    fn read(
        &self,
        connection: &Connection,
        reading: &Reading,
    ) -> Result<Result<CoordinatorSnapshot, NeedsModels>, ReadError> {
        let now = reading.clock.now_millis();
        let facts = Facts::new(connection, &reading.instance, now, &reading.asked, true);
        let (cursor, _) = feed::standing_now(connection, &reading.instance)?;
        let (name, thread_id) = self.found(connection, reading)?;
        let thread_id = thread_id.as_str();
        let (held, handing_over) = (self.held.on(thread_id), self.held.handing_over(thread_id));
        let with = session::Beside {
            agents: self.agents,
            held: held.as_ref(),
            handing_over: handing_over.as_ref(),
            models: self.models,
        };
        let mut session = match session(connection, thread_id, &with)? {
            Ok(session) => session,
            Err(needs) => return Ok(Err(needs)),
        };
        let accepting = session::accepting(connection, thread_id, held.as_ref())?;
        if let Some(session) = &mut session {
            session.insert("accepting".to_owned(), accepting.as_str().into());
        }
        let view = chat_view::view(connection, thread_id)?;
        let cards = Cards::new(connection, reading)?;
        let page = conversation(&facts, &cards, thread_id, view, self.asking)?;
        let mut turns = Value::Array(page.turns);
        whole(&mut turns);
        let of = |part: &str| format!("{part} of thread {thread_id}");
        let session = session.map(|session| {
            with_nulls(&Value::Object(session))
                .map_err(|error| ReadError::unreadable(of("the session"), error))
        });
        let runs = runnables(&facts, self.project_id, None)?;
        Ok(Ok(CoordinatorSnapshot {
            accepting: Some(match accepting.as_str() {
                "now" => CoordinatorSnapshotAccepting::Now,
                _ => CoordinatorSnapshotAccepting::Queued,
            }),
            cursor,
            earlier: page.earlier,
            host: made(|| of("the host"), host_for(&facts, self.project_id)?)?,
            items: page.items,
            launches: Vec::new(),
            project: CoordinatorSnapshotProject {
                id: self.project_id.to_owned(),
                name,
                ..Default::default()
            },
            retryable: Some(session::retryable(connection, thread_id, held.as_ref())?),
            runnables: made(|| of("what runs"), Value::Array(runs))?,
            session: session.transpose()?,
            suggested: None,
            thread_id: thread_id.to_owned(),
            turns: Some(made(|| of("the turns"), turns)?),
            usage: None,
            view: ConversationView {
                clearable: view.clearable,
                cleared: view.from.is_some(),
                earlier_open: view.earlier_shown,
                forgettable: view.forgettable,
                from: view.from,
                version: view.version,
                extra: Default::default(),
            },
            extra: Default::default(),
        }))
    }

    /// The project's name, and its coordinator's thread, the person's own.
    fn found(
        &self,
        connection: &Connection,
        reading: &Reading,
    ) -> Result<(String, String), ReadError> {
        let found = first(
            connection,
            "SELECT p.name, t.id FROM projects p JOIN threads t ON t.project_id = p.id AND t.kind = 'coordinator'
            WHERE p.id = ?1 AND t.owner_actor_id = ?2",
            [self.project_id, &reading.instance.person_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        found.ok_or_else(|| ReadError::not_found("project", self.project_id))
    }
}
