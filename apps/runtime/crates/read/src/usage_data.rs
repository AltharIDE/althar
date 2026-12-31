//! What usage data says happened, read from the record as it grows (packages/runtime/src/read/usage/usageData.ts, ADR-036):
//! setup, tasks, asks and integrations, by counts, words from a short list and agents' and model families' ids, never a name,
//! a path or a title. The app checks the fields and the person's switch before it sends any. What was recorded before this
//! launch is never said. An agent signing in isn't recorded: its sign-in says it.

use althar_kit::js::date_parse;
use althar_rt_store::plan_parameters::{PlanParameters, StepKey};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{Instance, ReadError};
use althar_wire::generated::Product;
use rusqlite::Connection;
use serde_json::{Value, json};

/// How long an account that reached its usage limit is taken as out where the agent gave no reset, so each time it is out is
/// said once.
const OUT: i64 = 60 * 60 * 1000;

/// The records it reads.
const HEARD: &str = "'project.opened', 'task.created', 'task_plan.proposed', 'task_plan.accepted', 'task_plan.declined',
    'run.admitted', 'turn_delivery.delivered', 'turn_delivery.completed', 'turn_delivery.failed', 'turn_delivery.interrupted',
    'task.done', 'task.abandoned', 'task.reopened', 'task.brought_in', 'external_link.change_opened',
    'attention_request.opened', 'attention_request.answered', 'permission_request.judged', 'account_status.limited',
    'connection.added', 'automation.made', 'automation.paused_itself', 'automation_occurrence.ended',
    'automation_occurrence.missed', 'automation_occurrence.skipped'";

/// Model families, as their ids name them (`MODEL_FAMILIES`, packages/contracts/src/agents/models.ts).
const MODEL_FAMILIES: [&str; 17] = [
    "opus", "sonnet", "haiku", "fable", "gpt", "codex", "o3", "o4", "glm", "kimi", "qwen",
    "deepseek", "gemini", "grok", "llama", "mistral", "minimax",
];

/// A model's family by its id (`claude-opus-5`, `opencode-go/glm-5.3`); `default` for the agent's own, and `other` for any
/// it doesn't know, so a model of someone's own is never named.
pub fn family_of(model: Option<&str>) -> &'static str {
    let model = match model {
        None | Some("" | "default") => return "default",
        Some(model) => model.to_lowercase(),
    };
    // Its name without the provider OpenCode puts before it.
    let name = model.rsplit('/').next().unwrap_or_default();
    let words: Vec<&str> = name
        .split(|letter: char| !letter.is_ascii_lowercase() && !letter.is_ascii_digit())
        .collect();
    let named = |family: &&str| words.iter().any(|word| word.starts_with(*family));
    MODEL_FAMILIES.into_iter().find(named).unwrap_or("other")
}

/// How long from `from` to `to`, in milliseconds; none where either isn't a time.
fn between(from: &str, to: &str) -> Option<i64> {
    Some(date_parse(to)? - date_parse(from)?)
}

/// How long it took, as a bucket.
pub fn took_between(from: &str, to: &str) -> &'static str {
    const MINUTE: i64 = 60_000;
    match between(from, to) {
        Some(took) if took < 10 * MINUTE => "under_10m",
        Some(took) if took < 60 * MINUTE => "10m_to_1h",
        Some(took) if took < 24 * 60 * MINUTE => "1h_to_1d",
        _ => "over_1d",
    }
}

fn turn_time(from: &str, to: &str) -> &'static str {
    match between(from, to) {
        Some(took) if took < 10_000 => "under_10s",
        Some(took) if took < 60_000 => "10s_to_1m",
        Some(took) if took < 300_000 => "1m_to_5m",
        _ => "over_5m",
    }
}

/// What happened, and when, in milliseconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Observation {
    pub event: Value,
    pub at: i64,
}

struct Heard {
    sequence: i64,
    kind: String,
    aggregate_id: String,
    actor_id: String,
    payload: String,
    occurred_at: String,
}

type Events = Result<Vec<Value>, ReadError>;

fn event(name: &str, properties: Value) -> Value {
    json!({ "name": name, "properties": properties })
}

fn plain(name: &str) -> Events {
    Ok(vec![event(name, json!({}))])
}

/// Where the record stands.
pub fn latest(connection: &Connection) -> Result<i64, ReadError> {
    let latest = "SELECT coalesce(max(sequence), 0) FROM record_events";
    Ok(first(connection, latest, [], |row| row.get(0))?.unwrap_or(0))
}

/// What happened since `since`, and where the record stands then. One record that can't be read says nothing, and the rest do.
pub fn happened(
    connection: &Connection,
    instance: &Instance,
    since: i64,
) -> Result<(Vec<Observation>, i64), ReadError> {
    let to = latest(connection)?;
    let query = format!(
        "SELECT sequence, type, aggregate_id, actor_id, payload, occurred_at FROM record_events
            WHERE sequence > ?1 AND sequence <= ?2 AND type IN ({HEARD}) ORDER BY sequence"
    );
    let heard: Vec<Heard> = rows(connection, &query, [since, to], |row| {
        Ok(Heard {
            sequence: row.get(0)?,
            kind: row.get(1)?,
            aggregate_id: row.get(2)?,
            actor_id: row.get(3)?,
            payload: row.get(4)?,
            occurred_at: row.get(5)?,
        })
    })?;
    let reading = Usage {
        connection,
        instance,
    };
    let mut observed = Vec::new();
    for one in &heard {
        match reading.events_of(one) {
            Ok(events) => {
                let at = date_parse(&one.occurred_at).unwrap_or_default();
                observed.extend(events.into_iter().map(|event| Observation { event, at }));
            }
            Err(error) => tracing::warn!(%error, "Could not read what usage data says"),
        }
    }
    Ok((observed, to))
}

struct Usage<'a> {
    connection: &'a Connection,
    instance: &'a Instance,
}

impl Usage<'_> {
    /// Who did it, of the three told apart.
    fn by(&self, heard: &Heard, other: &'static str) -> &'static str {
        if heard.actor_id == self.instance.person_id {
            "person"
        } else if heard.actor_id == self.instance.coordinator_id {
            "coordinator"
        } else {
            other
        }
    }

    /// What a record says happened, as usage events: none for most.
    fn events_of(&self, heard: &Heard) -> Events {
        let payload: Value = serde_json::from_str(&heard.payload)
            .map_err(|error| ReadError::unreadable("a record's payload", error))?;
        let says = |field: &str| payload[field] == true;
        match heard.kind.as_str() {
            "project.opened" => self.project_opened(heard),
            "task.created" => {
                let made = if says("brought") {
                    "import"
                } else if payload["reviews"].is_string() {
                    "review"
                } else {
                    "task"
                };
                Ok(vec![event("task_created", json!({ "as": made }))])
            }
            "task_plan.proposed" => plain("plan_proposed"),
            kind @ ("task_plan.accepted" | "task_plan.declined") => {
                let outcome = kind.trim_start_matches("task_plan.");
                let by = self.by(heard, "system");
                let decided = json!({ "outcome": outcome, "by": by });
                Ok(vec![event("plan_decided", decided)])
            }
            // A round of a task that went back to work after it finished (ADR-034) isn't a task starting.
            "run.admitted" if says("round") => Ok(Vec::new()),
            "run.admitted" => self.run_admitted(heard),
            "turn_delivery.delivered" => self.delivered(heard),
            "turn_delivery.completed" | "turn_delivery.failed" | "turn_delivery.interrupted" => {
                self.first_turn(heard)
            }
            "task.reopened" => plain("task_reopened"),
            "task.brought_in" => plain("work_imported"),
            // Merged here, its review posted, done on sight (as Althar once settled a plain task), or marked done by the person
            // or its lead; one whose pull request merged on its host settled as that pull request when it opened, and one a
            // round left as it was (`back`) had settled already.
            "task.done" if says("merged") || payload["here"].is_array() => {
                self.merged(heard, payload["here"].is_array())
            }
            "task.done" if payload["reviewed"].is_string() => {
                self.settled("reviewed", &heard.aggregate_id, heard)
            }
            "task.done" if says("seen") => self.settled("seen", &heard.aggregate_id, heard),
            "task.done" if says("marked") => self.settled("marked", &heard.aggregate_id, heard),
            "task.done" => Ok(Vec::new()),
            "task.abandoned" => self.settled("abandoned", &heard.aggregate_id, heard),
            // A task's first pull request settles it; another of its repositories', or one taken up again, doesn't.
            "external_link.change_opened" => {
                let of = "SELECT task_id FROM external_links WHERE id = ?1";
                let task: Option<Option<String>> =
                    first(self.connection, of, [&heard.aggregate_id], |row| row.get(0))?;
                match task.flatten() {
                    Some(task_id) => self.settled("pull_request", &task_id, heard),
                    None => Ok(Vec::new()),
                }
            }
            "attention_request.opened" | "attention_request.answered" => self.asked(heard),
            // The coordinator answered it in the person's place (ADR-019); one it didn't apply goes on to them.
            "permission_request.judged" if says("applied") => {
                let answered = json!({ "ask": "permission", "by": "coordinator" });
                Ok(vec![event("ask_answered", answered)])
            }
            "connection.added" => {
                let product = serde_json::from_value::<Product>(payload["product"].clone());
                let connected = |product: Product| {
                    event(
                        "integration_connected",
                        json!({ "product": product.as_str() }),
                    )
                };
                Ok(product.ok().map(connected).into_iter().collect())
            }
            "automation.made" => plain("automation_created"),
            "automation.paused_itself" => plain("automation_paused_after_failures"),
            "automation_occurrence.ended" => match payload["state"].as_str() {
                Some(state @ ("made" | "nothing" | "failed" | "skipped" | "missed")) => {
                    self.automation_ran(heard, state)
                }
                _ => Ok(Vec::new()),
            },
            "automation_occurrence.missed" => self.automation_ran(heard, "missed"),
            "automation_occurrence.skipped" => self.automation_ran(heard, "skipped"),
            "account_status.limited" => self.limited(heard, &payload),
            _ => Ok(Vec::new()),
        }
    }

    fn project_opened(&self, heard: &Heard) -> Events {
        // Archiving a project doesn't make the next one the first. Use the ledger order when projects were made together.
        // This computer's place for chats is made by Althar, not the person, so it is no project made, nor counts as one.
        let project: Option<(i64, i64)> = first(
            self.connection,
            "SELECT (SELECT count(*) FROM repository_bindings b WHERE b.project_id = p.id AND b.detached_at IS NULL) AS repositories,
                  EXISTS (SELECT 1 FROM record_events e JOIN projects o ON o.id = e.aggregate_id AND o.kind = 'repository'
                    WHERE e.aggregate_type = 'project' AND e.type = 'project.opened' AND e.sequence < ?2) AS others
                FROM projects p WHERE p.id = ?1 AND p.kind = 'repository'",
            (&heard.aggregate_id, heard.sequence),
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let Some((repositories, others)) = project else {
            return Ok(Vec::new());
        };
        let holding = json!({ "repositories": repositories });
        let mut events = vec![event("project_made", holding.clone())];
        if others == 0 {
            events.push(event("first_screen_done", holding));
        }
        Ok(events)
    }

    fn run_admitted(&self, heard: &Heard) -> Events {
        let run: Option<(String, Option<String>)> = first(
            self.connection,
            "SELECT r.parameters, (SELECT actor_id FROM record_events WHERE aggregate_type = 'task_plan' AND aggregate_id = r.plan_id
                  AND type = 'task_plan.accepted' ORDER BY sequence DESC LIMIT 1) AS accepted_by
                FROM runs r WHERE r.id = ?1 AND NOT EXISTS (
                  SELECT 1 FROM threads t JOIN turn_deliveries d ON d.thread_id = t.id
                  JOIN record_events e ON e.aggregate_type = 'turn_delivery' AND e.aggregate_id = d.id
                  JOIN turn_delivery_inputs i ON i.delivery_id = d.id JOIN user_inputs u ON u.id = i.user_input_id
                  WHERE t.task_id = r.task_id AND t.kind = 'task' AND e.type = 'turn_delivery.delivered'
                    AND e.sequence < ?2 AND u.author_actor_id = ?3)",
            (&heard.aggregate_id, heard.sequence, &self.instance.person_id),
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let Some((parameters, accepted_by)) = run else {
            return Ok(Vec::new());
        };
        // Its lead: the plan's implement step. Only the coordinator's start_task accepts a plan as the coordinator: a mini task.
        let plan = serde_json::from_str::<PlanParameters>(&parameters).ok();
        let steps = plan.map(|plan| plan.steps).unwrap_or_default();
        let lead = steps.iter().find(|step| step.key == StepKey::Implement);
        let mini = accepted_by.as_deref() == Some(self.instance.coordinator_id.as_str());
        let started = lead.map(|lead| {
            let properties = json!({
                "as": if mini { "mini" } else { "planned" },
                "agent": lead.agent_id,
                "family": family_of(lead.model.as_deref()),
            });
            event("task_started", properties)
        });
        Ok(started.into_iter().collect())
    }

    /// What was written reached a lead on a task's own thread, before any run, for the first time: the person started the task by
    /// writing to it, or the lead of a review was told to start. Picking an agent alone starts a session, and says nothing.
    fn delivered(&self, heard: &Heard) -> Events {
        let session: Option<(String, Option<String>, bool, bool)> = first(
            self.connection,
            "SELECT s.agent_id, d.model, c.sequence IS NOT NULL AS review,
                  EXISTS (SELECT 1 FROM turn_delivery_inputs i JOIN user_inputs u ON u.id = i.user_input_id
                    WHERE i.delivery_id = d.id AND u.author_actor_id = ?2) AS person
                FROM turn_deliveries d
                JOIN threads t ON t.id = d.thread_id AND t.kind = 'task'
                JOIN provider_sessions s ON s.id = d.provider_session_id
                LEFT JOIN record_events c ON c.aggregate_type = 'task' AND c.aggregate_id = t.task_id
                  AND c.type = 'task.created' AND json_extract(c.payload, '$.reviews') IS NOT NULL
                WHERE d.id = ?1 AND NOT EXISTS (
                  SELECT 1 FROM runs r JOIN record_events e ON e.aggregate_type = 'run' AND e.aggregate_id = r.id
                  WHERE r.task_id = t.task_id AND e.type = 'run.admitted' AND e.sequence < ?4)
                  AND EXISTS (SELECT 1 FROM turn_delivery_inputs i JOIN user_inputs u ON u.id = i.user_input_id
                    WHERE i.delivery_id = d.id AND u.author_actor_id IN (?2, ?3))
                  AND NOT EXISTS (SELECT 1 FROM record_events e JOIN turn_deliveries o ON o.id = e.aggregate_id
                    JOIN turn_delivery_inputs oi ON oi.delivery_id = o.id JOIN user_inputs ou ON ou.id = oi.user_input_id
                    WHERE e.aggregate_type = 'turn_delivery' AND e.type = 'turn_delivery.delivered' AND o.thread_id = d.thread_id
                      AND (ou.author_actor_id = ?2 OR (ou.author_actor_id = ?3 AND c.sequence IS NOT NULL))
                      AND e.sequence < ?4)",
            (
                &heard.aggregate_id,
                &self.instance.person_id,
                &self.instance.coordinator_id,
                heard.sequence,
            ),
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
        let session = session.filter(|(_, _, review, person)| *review || *person);
        let started = session.map(|(agent, model, review, _)| {
            let properties = json!({
                "as": if review { "review" } else { "direct" },
                "agent": agent,
                "family": family_of(model.as_deref()),
            });
            event("task_started", properties)
        });
        Ok(started.into_iter().collect())
    }

    /// Just the first result on the task's lead thread, failures before dispatch among them.
    fn first_turn(&self, heard: &Heard) -> Events {
        type Turn = (String, Option<String>, String, Option<String>);
        let turn: Option<Turn> = first(
            self.connection,
            "SELECT s.agent_id, d.model, d.requested_at, d.error_class
                FROM turn_deliveries d JOIN threads t ON t.id = d.thread_id AND t.kind = 'task'
                JOIN provider_sessions s ON s.id = d.provider_session_id
                WHERE d.id = ?1 AND NOT EXISTS (
                  SELECT 1 FROM turn_deliveries earlier
                  JOIN record_events e ON e.aggregate_type = 'turn_delivery' AND e.aggregate_id = earlier.id
                  WHERE earlier.thread_id = d.thread_id AND e.sequence < ?2
                    AND e.type IN ('turn_delivery.completed', 'turn_delivery.failed', 'turn_delivery.interrupted'))",
            (&heard.aggregate_id, heard.sequence),
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
        let outcome = heard.kind.trim_start_matches("turn_delivery.");
        let finished = turn.map(|(agent, model, requested_at, error_class)| {
            let mut properties = json!({
                "outcome": outcome,
                "agent": agent,
                "family": family_of(model.as_deref()),
                "took": turn_time(&requested_at, &heard.occurred_at),
            });
            if outcome == "failed" {
                let failure = error_class.unwrap_or_else(|| "unknown".to_owned());
                properties["failure"] = failure.into();
            }
            event("task_first_turn_finished", properties)
        });
        Ok(finished.into_iter().collect())
    }

    fn merged(&self, heard: &Heard, here: bool) -> Events {
        let of = "SELECT created_at FROM tasks WHERE id = ?1";
        let created: Option<String> =
            first(self.connection, of, [&heard.aggregate_id], |row| row.get(0))?;
        let merged = created.map(|created| {
            let properties = json!({
                "where": if here { "here" } else { "host" },
                "took": took_between(&created, &heard.occurred_at),
            });
            event("task_merged", properties)
        });
        let mut events: Vec<Value> = merged.into_iter().collect();
        if here {
            events.extend(self.settled("merged_here", &heard.aggregate_id, heard)?);
        }
        Ok(events)
    }

    /// A task's settling, how long since it was made and how many steps its runs took: once, the first way it settled (merged
    /// here, its first pull request, abandoned, its review posted, done on sight), until it is reopened.
    fn settled(&self, how: &str, task_id: &str, heard: &Heard) -> Events {
        let task: Option<(String, i64)> = first(
            self.connection,
            "SELECT k.created_at, (SELECT count(*) FROM nodes n JOIN workflow_executions x ON x.id = n.execution_id
              JOIN runs r ON r.id = x.run_id WHERE r.task_id = k.id) AS steps
            FROM tasks k WHERE k.id = ?1 AND NOT EXISTS (
              SELECT 1 FROM record_events e LEFT JOIN external_links x ON x.id = e.aggregate_id
              WHERE e.project_id = k.project_id AND e.sequence < ?2
                AND e.sequence > coalesce((SELECT max(o.sequence) FROM record_events o WHERE o.aggregate_type = 'task'
                  AND o.aggregate_id = k.id AND o.type = 'task.reopened' AND o.sequence < ?2), 0)
                AND ((e.aggregate_type = 'task' AND e.aggregate_id = k.id
                    AND (e.type = 'task.abandoned' OR (e.type = 'task.done' AND (json_type(e.payload, '$.here') = 'array'
                      OR json_type(e.payload, '$.reviewed') = 'text' OR json_extract(e.payload, '$.seen') = 1
                      OR json_extract(e.payload, '$.marked') = 1))))
                  OR (e.type = 'external_link.change_opened' AND x.task_id = k.id)))",
            (task_id, heard.sequence),
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let settled = task.map(|(created, steps)| {
            let took = took_between(&created, &heard.occurred_at);
            event(
                "task_settled",
                json!({ "as": how, "took": took, "steps": steps }),
            )
        });
        Ok(settled.into_iter().collect())
    }

    fn asked(&self, heard: &Heard) -> Events {
        let ask: Option<(String, String)> = first(
            self.connection,
            "SELECT kind, created_at FROM attention_requests WHERE id = ?1 AND kind IN ('permission', 'question', 'stuck')",
            [&heard.aggregate_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let Some((ask, created)) = ask else {
            return Ok(Vec::new());
        };
        if heard.kind == "attention_request.opened" {
            return Ok(vec![event("ask_opened", json!({ "ask": ask }))]);
        }
        let by = self.by(heard, "rules");
        if by == "rules" && (ask != "permission" || heard.actor_id != self.instance.system_id) {
            return Ok(Vec::new());
        }
        let took = took_between(&created, &heard.occurred_at);
        let answered = json!({ "ask": ask, "by": by, "took": took });
        Ok(vec![event("ask_answered", answered)])
    }

    fn automation_ran(&self, heard: &Heard, outcome: &str) -> Events {
        let of = "SELECT cause FROM automation_occurrences WHERE id = ?1 AND subject = ''";
        let cause: Option<String> =
            first(self.connection, of, [&heard.aggregate_id], |row| row.get(0))?;
        let ran = cause.map(|cause| {
            let properties = json!({ "trigger": cause, "outcome": outcome });
            event("automation_run_finished", properties)
        });
        Ok(ran.into_iter().collect())
    }

    /// Each time an account is out is said once: not again before the last time it was out ends, at its reset, or an hour after
    /// where the agent gave none.
    fn limited(&self, heard: &Heard, payload: &Value) -> Events {
        let account = payload["accountId"].as_str().unwrap_or_default();
        let before: Option<(String, String)> = first(
            self.connection,
            "SELECT payload, occurred_at FROM record_events WHERE type = 'account_status.limited'
                  AND json_extract(payload, '$.accountId') = ?1 AND sequence < ?2
                ORDER BY sequence DESC LIMIT 1",
            (account, heard.sequence),
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let is_out = before.is_some_and(|(was, occurred_at)| {
            let was: Value = serde_json::from_str(&was).unwrap_or_default();
            let until = match was["resetsAt"].as_str() {
                Some(resets) => date_parse(resets),
                None => date_parse(&occurred_at).map(|at| at + OUT),
            };
            // Out until a time that can't be read, it is out still.
            until.is_none_or(|until| date_parse(&heard.occurred_at).is_none_or(|at| at < until))
        });
        if is_out {
            return Ok(Vec::new());
        }
        let agent = payload["agentId"].as_str().unwrap_or_default();
        Ok(vec![event("usage_limit_hit", json!({ "agent": agent }))])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_a_models_family_and_never_a_model_of_someones_own() {
        for (model, family) in [
            (None, "default"),
            (Some(""), "default"),
            (Some("default"), "default"),
            (Some("claude-opus-5"), "opus"),
            (Some("gpt-6-astra"), "gpt"),
            (Some("opencode-go/GLM-5.3"), "glm"),
            (Some("acme/gpt/our-own"), "other"),
            (Some("qwen3-coder"), "qwen"),
            (Some("my-notopus"), "other"),
        ] {
            assert_eq!(family_of(model), family, "{model:?}");
        }
    }

    #[test]
    fn says_how_long_as_a_bucket() {
        let from = "2026-11-01T10:00:00.000Z";
        for (to, took, turn) in [
            ("2026-11-01T10:00:09.999Z", "under_10m", "under_10s"),
            ("2026-11-01T10:00:10.000Z", "under_10m", "10s_to_1m"),
            ("2026-11-01T10:01:00.000Z", "under_10m", "1m_to_5m"),
            ("2026-11-01T10:10:00.000Z", "10m_to_1h", "over_5m"),
            ("2026-11-01T11:00:00.000Z", "1h_to_1d", "over_5m"),
            ("2026-11-02T10:00:00.000Z", "over_1d", "over_5m"),
        ] {
            assert_eq!((took_between(from, to), turn_time(from, to)), (took, turn));
        }
    }
}
