//! The session on a thread, as its screen shows it (`sessionOf`, packages/runtime/src/read/queries/thread.ts): the one
//! recorded with what this runtime holds of it, whether what the person sends next waits its turn (`placement`,
//! sessions/turns/turns.ts), and whether its last turn can be tried again (`retryOf`, sessions/sessions.ts).

use althar_kit::clock::iso_of_millis;
use althar_rt_place::agents::Agents;
use althar_rt_place::agents::accounts::limits::{Choice, SameModels};
use althar_rt_sessions::briefs::compact::COMPACT;
use althar_rt_sessions::input::admission::{Accepting, UnderWay, accepting_of};
use althar_rt_sessions::lead_choice::LeadChoice;
use althar_rt_sessions::stand_in::{StandIn, stand_in_of};
use althar_rt_store::ReadError;
use althar_rt_store::reads::first;
use rusqlite::Connection;
use serde_json::{Map, Value, json};

use super::held::Held;
use crate::json::{parse, text_or_none};

/// A session as recorded.
struct Row {
    id: String,
    agent_id: String,
    state: String,
    model: Option<String>,
    effort: Option<String>,
    config: String,
    account: Option<String>,
}

/// What a session is read with, beside the record.
pub struct Beside<'a> {
    pub agents: &'a Agents,
    pub held: Option<&'a Held>,
    pub handing_over: Option<&'a LeadChoice>,
    /// The agents' models, once they were asked for.
    pub models: Option<&'a SameModels>,
}

/// The agents' models are needed first, to tell whether a session stands in for its task's lead.
pub struct NeedsModels;

/// The session a thread's screen shows: the one held, which a switch's newer, still starting row isn't; else the newest
/// recorded that is live.
fn row(
    connection: &Connection,
    thread_id: &str,
    held: Option<&Held>,
) -> Result<Option<Row>, ReadError> {
    first(
        connection,
        "SELECT s.id, s.agent_id, s.state, s.model, s.effort, s.config, a.name AS account FROM provider_sessions s
        LEFT JOIN agent_accounts a ON a.id = s.account_id
        WHERE s.thread_id = ?1 AND s.state IN ('starting', 'active', 'waiting_approval', 'cancelling')
        ORDER BY s.id = ?2 DESC, s.started_at DESC LIMIT 1",
        (thread_id, held.map_or("", |held| &held.session_id)),
        |row| {
            Ok(Row {
                id: row.get(0)?,
                agent_id: row.get(1)?,
                state: row.get(2)?,
                model: row.get(3)?,
                effort: row.get(4)?,
                config: row.get(5)?,
                account: row.get(6)?,
            })
        },
    )
}

/// The models its agent offered it, by the option of its config the agent's entry says is its model.
fn models(config: &str, option: Option<&str>) -> Vec<String> {
    let config = parse(config);
    let options = config.get("options").and_then(Value::as_array);
    let model = options
        .into_iter()
        .flatten()
        .find(|one| text_or_none(one, "id") == option);
    let values = model.and_then(|one| one.get("values")?.as_array());
    let values = values.into_iter().flatten().filter_map(Value::as_str);
    values.map(str::to_owned).collect()
}

/// Who it stands in for: handed the thread by a usage limit, it stands in for the lead the task was given, which takes
/// over again at its reset.
fn stands_in(
    connection: &Connection,
    session_id: &str,
    models: Option<&SameModels>,
) -> Result<Result<Option<StandIn>, NeedsModels>, ReadError> {
    let Some(standing) = stand_in_of(connection, session_id)? else {
        return Ok(Ok(None));
    };
    if standing.needs_models() && models.is_none() {
        return Ok(Err(NeedsModels));
    }
    fn choice(lead: &LeadChoice) -> Choice<'_> {
        Choice {
            agent_id: &lead.agent_id,
            model: lead.model.as_deref(),
        }
    }
    Ok(Ok(standing.read(|a, b| {
        models.is_some_and(|models| models.is_same(choice(a), choice(b)))
    })))
}

fn stood_in_for(stands_in: StandIn) -> Value {
    let mut said = json!({
        "agentId": stands_in.agent_id,
        "model": stands_in.model,
        "effort": stands_in.effort,
        "until": stands_in.until,
    });
    if let Some(why) = stands_in.why {
        said["why"] = json!(why);
    }
    said
}

/// The session working on a thread now, as a screen shows it; none where there is none.
pub fn session(
    connection: &Connection,
    thread_id: &str,
    beside: &Beside<'_>,
) -> Result<Result<Option<Map<String, Value>>, NeedsModels>, ReadError> {
    let Some(session) = row(connection, thread_id, beside.held)? else {
        return Ok(Ok(None));
    };
    let agent = beside.agents.find(&session.agent_id);
    let entry = agent.as_ref().map(|agent| agent.entry());
    let stands_in = match stands_in(connection, &session.id, beside.models)? {
        Ok(stands_in) => stands_in.map(stood_in_for),
        Err(needs) => return Ok(Err(needs)),
    };
    // What the runtime holds, said of the row it is of only.
    let its = (beside.held).filter(|held| held.session_id == session.id);
    let at = |at: Option<i64>| at.map(iso_of_millis);
    let mut said = Map::new();
    let mut put = |key: &str, value: Value| said.insert(key.to_owned(), value);
    put("id", session.id.into());
    let name = entry.map_or(session.agent_id.as_str(), |entry| &entry.name);
    put("agentName", name.into());
    put("agentId", session.agent_id.clone().into());
    put("state", session.state.into());
    put("model", session.model.into());
    put("account", session.account.into());
    put("effort", session.effort.into());
    let option = entry.map(|entry| entry.options.model.as_str());
    put("models", models(&session.config, option).into());
    put(
        "turnRunning",
        its.is_some_and(|its| its.turn_running).into(),
    );
    let started = its.and_then(|its| at(its.turn_started_at));
    put("turnStartedAt", started.into());
    let ended = its.and_then(|its| at(its.turn_ended_at));
    put("turnEndedAt", ended.into());
    // Whether the runtime holds a session on this thread, which takes a note and makes a start refuse.
    put("held", beside.held.is_some().into());
    if beside.handing_over.is_some() {
        put("handover", true.into());
    }
    // Let go by the one going out, the thread leads as the session taking it over will.
    let next = match beside.held {
        Some(held) => held.next_lead.as_ref(),
        None => beside.handing_over,
    };
    let next = next.map(
        |lead| json!({ "agentId": lead.agent_id, "model": lead.model, "effort": lead.effort }),
    );
    put("nextLead", next.into());
    put("standsIn", stands_in.into());
    let context = its.and_then(|its| its.context.clone());
    put("context", context.into());
    let background = its.map(|its| its.background.clone());
    put("background", background.unwrap_or_default().into());
    Ok(Ok(Some(said)))
}

/// Whether what the person sends next waits behind work already claimed.
pub fn accepting(
    connection: &Connection,
    thread_id: &str,
    held: Option<&Held>,
) -> Result<Accepting, ReadError> {
    let claimed = is_there(
        connection,
        "SELECT 1 AS one FROM turn_deliveries
            WHERE thread_id = ?1 AND state IN ('pending', 'delivered') LIMIT 1",
        [thread_id],
    )?;
    let compact_queued = is_there(
        connection,
        "SELECT id FROM user_inputs WHERE thread_id = ?1 AND state = 'queued' AND body = ?2 LIMIT 1",
        [thread_id, COMPACT],
    )?;
    // No session holds the thread, and its task waits for a place of its own to start one.
    let waiting_for_place = held.is_none()
        && is_there(
            connection,
            "SELECT 1 AS one FROM threads WHERE id = ?1 AND waits_for_place IS NOT NULL
            UNION ALL
            SELECT 1 AS one FROM node_attempts a
            JOIN nodes n ON n.id = a.node_id
            JOIN workflow_executions e ON e.id = n.execution_id
            JOIN runs r ON r.id = e.run_id
            JOIN threads h ON h.task_id = r.task_id
            WHERE h.id = ?1 AND a.state = 'held' AND a.hold_reason = 'machine_busy' LIMIT 1",
            [thread_id],
        )?;
    Ok(accepting_of(UnderWay {
        turn_running: held.is_some_and(|held| held.turn_running),
        handing_over: held.is_some_and(|held| held.handing_over),
        next_lead: held.is_some_and(|held| held.next_lead.is_some()),
        moved: held.is_some_and(|held| held.moved),
        claimed,
        compact_queued,
        waiting_for_place,
    }))
}

/// Whether a thread's last turn, or a start that never made a session, can be tried again.
pub fn retryable(
    connection: &Connection,
    thread_id: &str,
    held: Option<&Held>,
) -> Result<bool, ReadError> {
    let last: Option<String> = first(
        connection,
        "SELECT d.state FROM turn_deliveries d WHERE d.thread_id = ?1 ORDER BY d.requested_at DESC, d.rowid DESC LIMIT 1",
        [thread_id],
        |row| row.get(0),
    )?;
    let session: Option<String> = first(
        connection,
        "SELECT state FROM provider_sessions WHERE thread_id = ?1 ORDER BY started_at DESC, rowid DESC LIMIT 1",
        [thread_id],
        |row| row.get(0),
    )?;
    let Some(session) = session else {
        // No session ever recorded, as where its first start failed before one was: that start is tried again.
        return Ok(held.is_none() && failed_to_start(connection, thread_id)?);
    };
    let last = last.unwrap_or_default();
    let busy = held.is_some_and(|held| held.stopping || held.turn_running);
    let ready =
        session != "starting" && !busy && !["pending", "delivered"].contains(&last.as_str());
    Ok(ready && (last == "failed" || held.is_none_or(|held| held.held_for_recovery)))
}

/// Whether the last start of a thread that failed was said, with the agent it was of.
fn failed_to_start(connection: &Connection, thread_id: &str) -> Result<bool, ReadError> {
    let said: Option<String> = first(
        connection,
        "SELECT json_extract(content, '$.startFailed') AS started FROM thread_items
            WHERE thread_id = ?1 AND kind = 'notice' AND json_extract(content, '$.startFailed') IS NOT NULL
            ORDER BY sequence DESC LIMIT 1",
        [thread_id],
        |row| row.get(0),
    )?;
    Ok(said.is_some_and(|said| text_or_none(&parse(&said), "agentId").is_some()))
}

fn is_there(
    connection: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
) -> Result<bool, ReadError> {
    Ok(first(connection, sql, params, |_| Ok(()))?.is_some())
}
