//! Parts of a card that each read as one thing (packages/runtime/src/read/queries/standing.ts): its plan, what its held
//! step waits for, what it said, what it waits for among other tasks, and what a plain one handed back.

use althar_kit::js::{date_parse, slice_to, trim};
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use althar_wire::generated::LimitChoice;
use rusqlite::Connection;
use serde_json::{Map, Value, json};

use super::facts::Facts;
use super::local::{taken_by, toward_choices};
use super::task::Task;
use crate::items::handed::{evidence_of, files_of};
use crate::json::{decoded, is_true, parse, text, text_or_none, text_or_null};
use crate::presets;

/// A plan's steps, as its card has them: a step of any other kind is its lead's.
pub fn planned(parameters: &Value) -> Vec<Value> {
    let steps = parameters.get("steps").and_then(Value::as_array);
    let step = |step: &Value| {
        let mut said = json!({
            "key": if text(step, "key") == "review" { "review" } else { "implement" },
            "agentId": text(step, "agentId"),
            "model": text_or_none(step, "model"),
            "skipped": is_true(step, "skipped"),
        });
        if let Some(effort) = text_or_none(step, "effort") {
            said["effort"] = effort.into();
        }
        said
    };
    steps.into_iter().flatten().map(step).collect()
}

/// The plan's card, its steps those of who leads from here.
pub fn plan(
    facts: &Facts<'_>,
    task: &Task,
    planned: &[Value],
    steps: Vec<Value>,
    waits: bool,
) -> Result<Value, ReadError> {
    let Some(plan_id) = &task.plan_id else {
        return Ok(Value::Null);
    };
    let proposed = task.proposed();
    let mut plan = Map::new();
    let mut say = |key: &str, value: Value| plan.insert(key.to_owned(), value);
    say("id", plan_id.as_str().into());
    say("steps", steps.into());
    if proposed {
        // What a worker would need to run it (`workerRequirementFields`).
        let here = task.says("here");
        let only = task
            .parameters
            .get("workspaceOnly")
            .and_then(Value::as_bool);
        let count = "SELECT count(*) FROM task_repository_requirements WHERE task_id = ?1";
        let repositories: Option<i64> =
            first(facts.connection, count, [&task.id], |row| row.get(0))?;
        say(
            "workerRequirements",
            json!({
                "workspaceOnly": only.unwrap_or(here),
                "readOnly": task.says("reads"),
                "repositoryCount": repositories.unwrap_or(0),
            }),
        );
        // Where it runs, and when that was chosen (`placedOn`).
        if let Some(on) = text_or_null(&task.parameters, "runsOn") {
            say("runsOn", on.into());
        }
        let chosen = task.parameters.get("runsOnChosenAt");
        if let Some(chosen) = chosen.filter(|chosen| chosen.is_number()) {
            say("runsOnChosenAt", chosen.clone());
        }
    }
    let starts_at = task.starts_at.as_deref().filter(|_| proposed);
    say("startsAt", starts_at.into());
    let after = starts_at
        .and_then(date_parse)
        .zip(task.proposed_at.as_deref().and_then(date_parse));
    if let Some((starts, proposed)) = after {
        // Rounded as `Math.round`, a half up.
        say(
            "startsAfter",
            ((starts - proposed + 500).div_euclid(1000)).max(0).into(),
        );
    }
    say("reason", text_or_null(&task.parameters, "reason").into());
    let end = match task.said("end") {
        end @ ("draft" | "ready" | "none") => Some(end),
        _ if task.says("here") => Some("here"),
        _ => None,
    };
    say("end", end.into());
    if task.says("reviewAfterMerge") {
        say("reviewAfterMerge", true.into());
    }
    say(
        "preset",
        presets::of_a_plan(facts.connection, plan_id)?.into(),
    );
    // Any agent may lead a review: the card offers them all.
    if !task.says("reads") {
        let checkout = task.said("worksIn") == "checkout";
        say(
            "worksIn",
            if checkout { "checkout" } else { "worktree" }.into(),
        );
        say(
            "worksInWhy",
            text_or_null(&task.parameters, "worksInWhy").into(),
        );
        if let Some(note) = reviewer_note(&task.parameters, planned) {
            say("reviewerNote", note.into());
        }
        if proposed || waits {
            say("localTaken", taken_by(facts, &task.id)?);
            plan.append(&mut toward_choices(facts, &task.id, proposed)?);
        } else {
            say("toward", task.toward.as_deref().into());
        }
    }
    Ok(plan.into())
}

/// Why a plan's reviewer isn't the one it had, while the reviewer put on then still reviews it.
fn reviewer_note<'a>(parameters: &'a Value, planned: &[Value]) -> Option<&'a str> {
    let instead = parameters.get("reviewerNote")?;
    let why = text_or_none(instead, "why").filter(|why| !why.is_empty())?;
    let review = planned.iter().find(|step| text(step, "key") == "review")?;
    let same = text(review, "agentId") == text(instead, "agentId")
        && text_or_none(review, "model") == text_or_none(instead, "model");
    same.then_some(why)
}

/// What a held step waits for: the agent and account out of usage, when it is back, why it waits, and who could take it over.
pub fn waits(held: Option<&str>) -> Value {
    let held = held.map_or(Value::Null, parse);
    let (Some(agent), Some(until)) = (text_or_null(&held, "heldFor"), text_or_null(&held, "until"))
    else {
        return Value::Null;
    };
    let mut waits = json!({ "agentId": agent, "until": until });
    if let Some(account) = text_or_none(&held, "account") {
        waits["accountId"] = account.into();
    }
    let why = text(&held, "why");
    if ["waits", "nothing_free", "asked"].contains(&why) {
        waits["why"] = why.into();
    }
    if let Some(choices) = held.get("choices").and_then(Value::as_array) {
        let reads = |choice: &&Value| decoded::<LimitChoice>(Some(choice)).is_some();
        waits["choices"] = choices
            .iter()
            .filter(reads)
            .cloned()
            .collect::<Vec<_>>()
            .into();
    }
    if let Some(left) = held.get("left").filter(|left| left.is_number()) {
        waits["left"] = left.clone();
    }
    waits
}

/// What a step held for the connection waits for: its agent and service, and whether for the connection or a try again.
pub fn reconnects(held: Option<&str>) -> Value {
    let held = held.map_or(Value::Null, parse);
    let Some(agent) = text_or_null(&held, "heldFor") else {
        return Value::Null;
    };
    let offline = is_true(&held, "offline");
    let service = text_or_null(&held, "service").unwrap_or_else(|| agent.clone());
    let mut reconnects = json!({
        "agentId": agent,
        "service": service,
        "offline": offline,
        "next": text_or_null(&held, "until").filter(|_| !offline),
        "failure": text_or_none(&held, "failure"),
    });
    if let Some(local) = held
        .get("local")
        .and_then(|local| text_or_none(local, "words"))
    {
        reconnects["local"] = local.into();
    }
    reconnects
}

/// A message, as a list shows it: its first line, so much of it.
fn shown(message: &str) -> String {
    slice_to(trim(message).split('\n').next().unwrap_or_default(), 400)
}

/// What an aside's row says: its latest exchange, its lead's answer, and whether its person hasn't said anything in it yet.
#[derive(Default)]
pub struct Aside {
    pub latest: Option<Value>,
    pub answer: Option<String>,
    pub unsaid: bool,
}

/// `report` is its lead's latest report's summary, with its place in the thread.
pub fn aside(
    connection: &Connection,
    task: &Task,
    report: Option<(&str, i64)>,
) -> Result<Aside, ReadError> {
    let latest = first(
        connection,
        "SELECT kind, json_extract(content, '$.text') AS text, created_at FROM thread_items
              WHERE thread_id = ?1 AND kind IN ('agent_message', 'user_message') ORDER BY sequence DESC LIMIT 1",
        [&task.thread_id],
        |row| {
            let person = row.get::<_, String>(0)? == "user_message";
            let said = shown(&row.get::<_, Option<String>>(1)?.unwrap_or_default());
            Ok(json!({
                "at": row.get::<_, String>(2)?,
                "by": if person { "person" } else { "lead" },
                "said": slice_to(&said, 200),
            }))
        },
    )?;
    // Its lead's latest report, unless the person asked it more since, when it is what its lead said after they last did.
    let since: Option<(Option<i64>, Option<String>)> = first(
        connection,
        "SELECT u.sequence AS askedAt, (SELECT json_extract(a.content, '$.text') FROM thread_items a
                WHERE a.thread_id = ?1 AND a.kind = 'agent_message' AND a.sequence > u.sequence
                  AND trim(coalesce(json_extract(a.content, '$.text'), '')) != ''
                ORDER BY a.sequence DESC LIMIT 1) AS text
              FROM (SELECT max(sequence) AS sequence FROM thread_items
                WHERE thread_id = ?1 AND kind = 'user_message') u",
        [&task.thread_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let (asked, said) = since.unwrap_or_default();
    let reported = report
        .map(|(summary, _)| trim(summary))
        .filter(|said| !said.is_empty());
    let asked_since = asked.is_some_and(|asked| report.is_none_or(|(_, at)| asked > at));
    let answer = match reported {
        Some(reported) if !asked_since => Some(reported.to_owned()),
        _ => Some(shown(&said.unwrap_or_default()))
            .filter(|said| !said.is_empty())
            .or_else(|| reported.map(str::to_owned)),
    };
    // One opened with +: its lead waits for the person's first words.
    let unsaid: Option<bool> = match latest {
        Some(_) => None,
        None => first(
            connection,
            "SELECT (k.request IS NULL OR trim(k.request) = '')
                AND NOT EXISTS (SELECT 1 FROM user_inputs u WHERE u.thread_id = ?2)
                AND EXISTS (SELECT 1 FROM task_plans p WHERE p.task_id = k.id AND p.state != 'replaced'
                  AND json_extract(p.parameters, '$.aside') = 1) AS unsaid
              FROM tasks k WHERE k.id = ?1",
            (&task.id, &task.thread_id),
            |row| row.get(0),
        )?,
    };
    Ok(Aside {
        latest,
        answer,
        unsaid: unsaid == Some(true),
    })
}

/// What a plain task handed back: the pictures its lead showed as evidence when it last reported, kept ones only, and the
/// files it named in what it said since its latest run began, each once, in that order (`handedOf`).
pub fn handed(
    connection: &Connection,
    task: &Task,
    report: Option<&Value>,
) -> Result<Value, ReadError> {
    let evidence = evidence_of(report.and_then(|report| report.get("evidence")));
    let pictures: Vec<Value> = (evidence.into_iter())
        .filter_map(|mut piece| piece.get_mut("picture").map(Value::take))
        .filter(|picture| text_or_none(picture, "digest").is_some())
        .collect();
    let said: Vec<Value> = rows(
        connection,
        "SELECT content FROM thread_items WHERE thread_id = ?1 AND kind = 'agent_message'
          AND created_at >= ?2 AND json_array_length(json_extract(content, '$.files')) > 0
        ORDER BY sequence",
        (&task.thread_id, task.run_at.as_deref().unwrap_or_default()),
        |row| Ok(parse(&row.get::<_, String>(0)?)),
    )?;
    let mut files: Vec<Value> = Vec::new();
    for file in said
        .iter()
        .flat_map(|message| files_of(message.get("files")))
    {
        let file = json!({ "path": file["path"], "add": null });
        if !files.contains(&file) {
            files.push(file);
        }
    }
    if pictures.is_empty() && files.is_empty() {
        return Ok(Value::Null);
    }
    Ok(json!({ "pictures": pictures, "files": files }))
}

/// Another task, as a card links it.
fn linked(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    Ok(json!({
        "taskId": row.get::<_, String>(0)?,
        "slug": row.get::<_, String>(1)?,
        "title": row.get::<_, String>(2)?,
        "threadId": row.get::<_, String>(3)?,
    }))
}

/// The tasks it waits for, in the order named, each with how it stands, `stands` read from its card where it is open.
pub fn blockers(
    connection: &Connection,
    task_id: &str,
    stands: impl Fn(&str) -> &'static str,
) -> Result<Vec<Value>, ReadError> {
    let found: Vec<(Value, String)> = rows(
        connection,
        "SELECT b.id AS task_id, b.slug, b.title, t.id AS thread_id,
          CASE WHEN w.cleared_at IS NULL THEN b.state ELSE 'done' END AS state FROM task_waits w
        JOIN tasks b ON b.id = w.on_task_id JOIN threads t ON t.task_id = b.id AND t.kind = 'task'
        WHERE w.task_id = ?1 ORDER BY w.created_at, w.rowid",
        [task_id],
        |row| Ok((linked(row)?, row.get(4)?)),
    )?;
    let with = |(mut one, state): (Value, String)| {
        let how = match state.as_str() {
            "done" => "merged",
            "abandoned" => "abandoned",
            _ => stands(text(&one, "taskId")),
        };
        one["stands"] = how.into();
        one
    };
    Ok(found.into_iter().map(with).collect())
}

/// The open tasks that wait for it, before they start.
pub fn waiters(connection: &Connection, task_id: &str) -> Result<Vec<Value>, ReadError> {
    rows(
        connection,
        "SELECT k.id AS task_id, k.slug, k.title, t.id AS thread_id FROM task_waits w
        JOIN tasks k ON k.id = w.task_id JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
        WHERE w.on_task_id = ?1 AND w.cleared_at IS NULL AND k.state IN ('draft', 'open')
          AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.task_id = k.id)
        ORDER BY w.created_at, w.rowid",
        [task_id],
        linked,
    )
}

/// The automation whose run a task is, by its name now; null where none started it.
pub fn automation(connection: &Connection, task_id: &str) -> Result<Value, ReadError> {
    let found = first(
        connection,
        "SELECT a.id, d.name FROM automation_occurrences o JOIN automations a ON a.id = o.automation_id
        JOIN automation_definitions d ON d.automation_id = a.id AND d.number = a.definition
        WHERE o.task_id = ?1 LIMIT 1",
        [task_id],
        |row| Ok(json!({ "id": row.get::<_, String>(0)?, "name": row.get::<_, String>(1)? })),
    )?;
    Ok(found.unwrap_or_default())
}
