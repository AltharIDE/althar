//! A task's rounds of work as its graph has them (`graphFor`, packages/runtime/src/read/queries/thread.ts): its newest
//! runs, their steps and each step's tries with the agent each ran on, what each began with and when a change added to it,
//! what started each follow-up, whether the run under way ends in publishing, and the helpers each round had.

use althar_rt_store::ReadError;
use althar_rt_store::plan_parameters::PlanParameters;
use althar_rt_store::reads::{first, rows};
use serde_json::{Value, json};

use super::graph::{KEYS, Run, Step, Try};
use super::host::end_for;
use crate::json::{is_true, parse, text, text_or_none};
use crate::standing::facts::Facts;

/// How many of a task's rounds its graph reads, newest: far more than a task has.
const GRAPH_ROUNDS: i64 = 100;

/// A run, with how it goes and what its execution is.
struct Row {
    id: String,
    plan_id: Option<String>,
    created_at: String,
    ended_at: Option<String>,
    parameters: String,
    execution_id: String,
}

/// A try at a step, or a step with none.
struct Tried {
    id: String,
    execution_id: String,
    key: String,
    iteration: i64,
    state: String,
    tried: Option<Try>,
}

/// A revision of a run's graph: why it was made, and what it has.
struct Revision {
    execution_id: String,
    cause: String,
    graph: String,
    created_at: String,
}

fn runs(facts: &Facts<'_>, task_id: &str) -> Result<Vec<Row>, ReadError> {
    rows(
        facts.connection,
        "SELECT id, plan_id, created_at, ended_at, parameters, execution_id FROM (
          SELECT r.id, r.plan_id, r.created_at, r.ended_at, r.parameters, e.id AS execution_id, r.rowid AS n
          FROM runs r JOIN workflow_executions e ON e.run_id = r.id WHERE r.task_id = ?1
          ORDER BY r.created_at DESC, r.rowid DESC LIMIT ?2
        ) ORDER BY created_at, n",
        (task_id, GRAPH_ROUNDS),
        |row| {
            Ok(Row {
                id: row.get(0)?,
                plan_id: row.get(1)?,
                created_at: row.get(2)?,
                ended_at: row.get(3)?,
                parameters: row.get(4)?,
                execution_id: row.get(5)?,
            })
        },
    )
}

fn tries(facts: &Facts<'_>, executions: &str) -> Result<Vec<Tried>, ReadError> {
    rows(
        facts.connection,
        "SELECT n.id, n.execution_id, n.node_key, n.iteration, n.state, a.state AS try_state, a.hold_reason, s.agent_id,
              -- The model it ran on, as its session's last turn in it was given: a session's own is what it is on now, and
              -- a switch would move what it did before to the new one; else that, as for a try not given a turn yet. The
              -- person's turn that opens a follow-up comes just before its first step does, and is marked as that step's.
              COALESCE((
                SELECT t.model FROM turn_deliveries t
                WHERE t.provider_session_id = a.provider_session_id AND t.model IS NOT NULL
                  AND (t.node_attempt_id = a.id
                    OR (t.requested_at >= a.admitted_at AND (a.ended_at IS NULL OR t.requested_at <= a.ended_at)))
                ORDER BY t.requested_at DESC, t.rowid DESC LIMIT 1
              ), s.model) AS model,
              a.started_at, a.ended_at
            FROM nodes n LEFT JOIN node_attempts a ON a.node_id = n.id LEFT JOIN provider_sessions s ON s.id = a.provider_session_id
            WHERE n.execution_id IN (SELECT value FROM json_each(?1))
            ORDER BY n.created_at, n.iteration, n.rowid, a.attempt_number",
        [executions],
        |row| {
            let state: Option<String> = row.get(5)?;
            let tried = match state {
                None => None,
                Some(state) => Some(Try {
                    state,
                    hold: row.get(6)?,
                    agent_id: row.get(7)?,
                    model: row.get(8)?,
                    started_at: row.get(9)?,
                    ended_at: row.get(10)?,
                }),
            };
            Ok(Tried {
                id: row.get(0)?,
                execution_id: row.get(1)?,
                key: row.get(2)?,
                iteration: row.get(3)?,
                state: row.get(4)?,
                tried,
            })
        },
    )
}

fn revisions(facts: &Facts<'_>, executions: &str) -> Result<Vec<Revision>, ReadError> {
    rows(
        facts.connection,
        "SELECT execution_id, cause, graph, created_at FROM execution_graph_revisions
            WHERE execution_id IN (SELECT value FROM json_each(?1)) ORDER BY revision",
        [executions],
        |row| {
            Ok(Revision {
                execution_id: row.get(0)?,
                cause: row.get(1)?,
                graph: row.get(2)?,
                created_at: row.get(3)?,
            })
        },
    )
}

/// The steps a graph has that aren't skipped, by kind; none where it doesn't read.
fn began(graph: &str) -> Vec<String> {
    let graph = parse(graph);
    let steps = graph.get("steps").and_then(Value::as_array);
    let steps = steps.map_or(&[][..], Vec::as_slice);
    let reads = |step: &Value| {
        text_or_none(step, "key").is_some() && step.get("skipped").is_none_or(Value::is_boolean)
    };
    if !steps.iter().all(reads) {
        return Vec::new();
    }
    let runs = steps.iter().filter(|step| !is_true(step, "skipped"));
    runs.map(|step| text(step, "key").to_owned()).collect()
}

/// What started a follow-up, in the words its thread shows: the person's message, or what the coordinator passed on.
fn said_of(id: &str, kind: &str, content: &str) -> Value {
    let content = parse(content);
    let may_be = |key: &str, null: bool| {
        content
            .get(key)
            .is_none_or(|one| one.is_string() || (null && one.is_null()))
    };
    let reads = content.is_object()
        && may_be("text", false)
        && may_be("title", false)
        && may_be("description", true);
    let relayed = kind == "notice";
    let words = if relayed {
        text_or_none(&content, "description").or_else(|| text_or_none(&content, "title"))
    } else {
        text_or_none(&content, "text")
    };
    match words.filter(|_| reads) {
        Some(words) => json!({ "itemId": id, "text": words, "relayed": relayed }),
        None => Value::Null,
    }
}

/// What the person said, or the coordinator passed on, last before a follow-up began and after the round before it did.
fn said_before(
    facts: &Facts<'_>,
    thread_id: &str,
    began: &str,
    before: &str,
) -> Result<Value, ReadError> {
    let said: Option<(String, String, String)> = first(
        facts.connection,
        "SELECT id, kind, content FROM thread_items
                  WHERE thread_id = ?1 AND created_at <= ?2 AND created_at > ?3
                    AND (kind = 'user_message' OR (kind = 'notice' AND json_extract(content, '$.role') = 'relayed'))
                  ORDER BY sequence DESC LIMIT 1",
        [thread_id, began, before],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    Ok(said.map_or(Value::Null, |(id, kind, content)| {
        said_of(&id, &kind, &content)
    }))
}

/// A run's steps, each with its tries in order.
fn steps_of(tries: &[Tried], execution_id: &str) -> Vec<Step> {
    let mut steps: Vec<Step> = Vec::new();
    for row in tries {
        if row.execution_id != execution_id || !KEYS.contains(&row.key.as_str()) {
            continue;
        }
        match steps.last_mut().filter(|step| step.id == row.id) {
            Some(step) => step.tries.extend(row.tried.clone()),
            None => steps.push(Step {
                id: row.id.clone(),
                key: row.key.clone(),
                iteration: row.iteration,
                state: row.state.clone(),
                tries: row.tried.clone().into_iter().collect(),
            }),
        }
    }
    steps
}

/// The task a graph is of.
#[derive(Clone, Copy)]
pub struct Graphed<'a> {
    pub project_id: &'a str,
    pub task_id: &'a str,
    pub thread_id: &'a str,
}

/// Its rounds, oldest first; empty before its first run.
pub fn rounds(facts: &Facts<'_>, of: Graphed<'_>) -> Result<Vec<Value>, ReadError> {
    let runs = runs(facts, of.task_id)?;
    if runs.is_empty() {
        return Ok(Vec::new());
    }
    let executions: Vec<&str> = runs.iter().map(|run| run.execution_id.as_str()).collect();
    let executions = json!(executions).to_string();
    let tries = tries(facts, &executions)?;
    let revisions = revisions(facts, &executions)?;
    let mut rounds = Vec::new();
    for (index, run) in runs.iter().enumerate() {
        let kept = parse(&run.parameters);
        // A plan's own, or none of it.
        let read = serde_json::from_str::<PlanParameters>(&run.parameters).ok();
        let kept = if read.is_some() { kept } else { Value::Null };
        let mut mine = revisions
            .iter()
            .filter(|one| one.execution_id == run.execution_id);
        let ships = kept.get("ships").is_some();
        // A run under way publishes as its end would decide now: a follow-up only where it was made a change in.
        let may_publish = run.ended_at.is_none()
            && (run.plan_id.is_some() || is_true(&kept, "publishes") || ships);
        let publishes = match &read {
            Some(plan) if may_publish => match (&plan.end, plan.here) {
                (Some(_), _) => true,
                (None, true) => false,
                (None, false) => {
                    let end = end_for(facts, of.project_id, of.task_id)?;
                    end.is_some_and(|end| end != "here")
                }
            },
            _ => false,
        };
        // A Ship is started by the person's press, not by what they said last.
        let said = if run.plan_id.is_none() && !ships {
            let before = index.checked_sub(1).and_then(|one| runs.get(one));
            let before = before.map_or("", |run| run.created_at.as_str());
            said_before(facts, of.thread_id, &run.created_at, before)?
        } else {
            Value::Null
        };
        let planned = kept.get("steps").and_then(Value::as_array);
        let first = mine.clone().next();
        rounds.push(Run {
            id: run.id.clone(),
            plan_id: run.plan_id.clone(),
            created_at: run.created_at.clone(),
            ended_at: run.ended_at.clone(),
            planned: planned.cloned().unwrap_or_default(),
            publishes,
            ships,
            began: first.map(|one| began(&one.graph)).unwrap_or_default(),
            changed_at: (mine.find(|one| one.cause == "patch")).map(|one| one.created_at.clone()),
            said,
            steps: steps_of(&tries, &run.execution_id),
        });
    }
    let rounds: Vec<Value> = rounds.iter().map(Run::round).collect();
    with_helpers(facts, of.task_id, rounds)
}

/// Each helper on the round it started in, a lane of its model's on the Graph face (ADR-087).
fn with_helpers(
    facts: &Facts<'_>,
    task_id: &str,
    mut rounds: Vec<Value>,
) -> Result<Vec<Value>, ReadError> {
    let helpers: Vec<(String, Value)> = rows(
        facts.connection,
        "SELECT id, name, agent_id, model, state, started_at, ended_at FROM helpers WHERE task_id = ?1 ORDER BY started_at",
        [task_id],
        |row| {
            let started: String = row.get(5)?;
            let helper = json!({
                "id": row.get::<_, String>(0)?,
                "name": row.get::<_, String>(1)?,
                "agentId": row.get::<_, String>(2)?,
                "model": row.get::<_, Option<String>>(3)?,
                "state": row.get::<_, String>(4)?,
                "startedAt": started,
                "endedAt": row.get::<_, Option<String>>(6)?,
            });
            Ok((started, helper))
        },
    )?;
    let begins: Vec<String> = (rounds.iter())
        .map(|round| text(round, "createdAt").to_owned())
        .collect();
    for (started, helper) in helpers {
        // One from before the first is on the first.
        let on = begins.iter().rposition(|begins| *begins <= started);
        let Some(round) = rounds.get_mut(on.unwrap_or(0)) else {
            continue;
        };
        match round.get_mut("helpers").and_then(Value::as_array_mut) {
            Some(helpers) => helpers.push(helper),
            None => round["helpers"] = json!([helper]),
        }
    }
    Ok(rounds)
}
