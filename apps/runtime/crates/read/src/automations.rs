//! A project's automations, their definitions and their runs (packages/runtime/src/workflow/tasks/automations.ts, `list`
//! and `read`). What one is, as the store keeps it, is read by its schema's own rules (packages/contracts/src/automations),
//! a few of which the wire's types weren't made with, as `api.schema.json` doesn't say them.

mod words;

use althar_kit::clock::iso_of_millis;
use althar_kit::js::is_space;
use althar_kit::time::{TimedSchedule, Zone, comes_at, next_to_come, stagger_of};
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use althar_tools::takes::reads_as_pattern;
use althar_wire::generated::{
    AutomationDefinition, AutomationRun, AutomationSnapshot, AutomationsSnapshot, Schedule,
};
use rusqlite::{Connection, Row};
use serde_json::{Value, json};

use crate::json::{made, parse};
use crate::{Reading, feed};

pub use words::in_line;

/// An automation as it is now, by the definition it has.
#[derive(Clone)]
pub struct Automation {
    pub id: String,
    pub project_id: String,
    pub state: String,
    paused_by: Option<String>,
    pause_reason: Option<String>,
    /// Which of its definitions it has, by number.
    pub revision: i64,
    pub posts_reviews: bool,
    /// Since when it has been on as it is: only what comes after runs it.
    pub since: Option<String>,
    pub name: String,
    prompt: String,
    parts: String,
}

impl Automation {
    /// One that isn't deleted, of a project that is still there: refused where it is gone.
    pub fn load(connection: &Connection, automation_id: &str) -> Result<Self, ReadError> {
        Self::there(connection, automation_id)?
            .ok_or_else(|| ReadError::not_found("automation", automation_id))
    }

    /// One that isn't deleted, of a project that is still there; none where it is gone.
    pub fn there(connection: &Connection, automation_id: &str) -> Result<Option<Self>, ReadError> {
        let sql = format!(
            "SELECT {COLUMNS}
            FROM automations a JOIN automation_definitions d ON d.automation_id = a.id AND d.number = a.definition
            JOIN projects p ON p.id = a.project_id AND p.archived_at IS NULL
            WHERE a.id = ?1 AND a.state <> 'deleted'"
        );
        first(connection, &sql, [automation_id], Self::read)
    }

    /// One wherever it stands, a deleted one's too, as its cards say it.
    pub fn standing(
        connection: &Connection,
        automation_id: &str,
    ) -> Result<Option<Self>, ReadError> {
        let sql = format!(
            "SELECT {COLUMNS}
            FROM automations a JOIN automation_definitions d ON d.automation_id = a.id AND d.number = a.definition
            WHERE a.id = ?1"
        );
        first(connection, &sql, [automation_id], Self::read)
    }

    /// Those on, on this computer, of projects still there, the oldest first.
    pub fn on_device(connection: &Connection, device_id: &str) -> Result<Vec<Self>, ReadError> {
        let sql = format!(
            "SELECT {COLUMNS}
            FROM automations a JOIN automation_definitions d ON d.automation_id = a.id AND d.number = a.definition
            JOIN projects p ON p.id = a.project_id AND p.archived_at IS NULL
            WHERE a.state = 'on' AND a.device_id = ?1
            ORDER BY a.created_at, a.rowid"
        );
        rows(connection, &sql, [device_id], Self::read)
    }

    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            project_id: row.get(1)?,
            state: row.get(3)?,
            paused_by: row.get(4)?,
            pause_reason: row.get(5)?,
            revision: row.get(6)?,
            posts_reviews: row.get::<_, i64>(7)? == 1,
            since: row.get(8)?,
            name: row.get(9)?,
            prompt: row.get(10)?,
            parts: row.get(11)?,
        })
    }

    /// Its definition, from its name, its prompt and its parts (`definitionOf`); none where they don't read.
    pub fn definition(&self) -> Option<Value> {
        let mut whole = parse(&self.parts);
        let parts = whole.as_object_mut()?;
        parts.insert("name".to_owned(), json!(self.name));
        parts.insert("prompt".to_owned(), json!(self.prompt));
        definition(whole.clone()).map(|_| whole)
    }

    /// Its definition, or why there is none.
    pub fn defined(&self) -> Result<Value, ReadError> {
        self.definition().ok_or_else(|| ReadError::Refused {
            by: "AutomationRefused",
            words: format!("“{}” can't be read; make it again.", self.name),
        })
    }

    /// When it runs next: its next slot's time and stagger, where it is on and nothing stops it; or, proposed, when it
    /// would first.
    pub fn next_at(&self, now: i64, definition: &Value, paused: bool) -> Option<String> {
        let runs = matches!(self.state.as_str(), "on" | "proposed") && !paused;
        // One on an event is no schedule at a time, and has no next.
        let schedule: TimedSchedule = serde_json::from_value(definition["schedule"].clone())
            .ok()
            .filter(|_| runs)?;
        let (zone, stagger) = (Zone::local(), stagger_of(&self.id));
        let next = next_to_come(&schedule, now, &zone, stagger);
        Some(iso_of_millis(comes_at(next, &zone, stagger)))
    }

    /// Its card (`summaryOf`), with its latest runs.
    fn summary(
        &self,
        reading: &Reading,
        definition: &Value,
        paused: bool,
        latest: &[AutomationRun],
    ) -> Value {
        let work = &definition["work"];
        let mut card = json!({
            "id": self.id,
            "projectId": self.project_id,
            "name": self.name,
            "prompt": self.prompt,
            "schedule": definition["schedule"],
            "work": work["kind"],
            "state": self.state,
            "pausedBy": self.paused_by.as_ref().filter(|_| self.state == "paused"),
            "pauseReason": self.pause_reason.as_ref().filter(|_| self.state == "paused"),
            "nextAt": self.next_at(reading.clock.now_millis(), definition, paused),
            "latest": latest,
            "revision": self.revision,
        });
        for key in ["reviewRequested", "newPushes"] {
            if work["kind"] == "review" && work[key] == true {
                card[key] = json!(true);
            }
        }
        card
    }
}

const COLUMNS: &str = "a.id, a.project_id, a.device_id, a.state, a.paused_by, a.pause_reason, a.definition, a.posts_reviews, a.since,
              d.name, d.prompt, d.parts";

/// A project's automations on this device, as its Automations tab shows them: one whose definition doesn't read is left out.
pub fn list(
    connection: &Connection,
    reading: &Reading,
    project_id: &str,
) -> Result<AutomationsSnapshot, ReadError> {
    let cursor = feed::cursor(connection)?;
    let found = rows(
        connection,
        &format!(
            "SELECT {COLUMNS}
            FROM automations a JOIN automation_definitions d ON d.automation_id = a.id AND d.number = a.definition
            WHERE a.project_id = ?1 AND a.state <> 'deleted' AND a.device_id = ?2
            ORDER BY a.created_at, a.rowid"
        ),
        (project_id, &reading.instance.device_id),
        Automation::read,
    )?;
    let paused = all_paused(connection)?;
    let mut automations = Vec::new();
    for one in found {
        if let Some(definition) = one.definition() {
            let latest = runs_of(connection, &one.id, 7)?;
            automations.push(one.summary(reading, &definition, paused, &latest));
        }
    }
    made(
        || format!("the automations of {project_id}"),
        json!({ "cursor": cursor, "automations": automations, "allPaused": paused }),
    )
}

/// One automation, for its own page: its card, its definition, its limits and its latest runs.
pub fn read(
    connection: &Connection,
    reading: &Reading,
    automation_id: &str,
) -> Result<AutomationSnapshot, ReadError> {
    let cursor = feed::cursor(connection)?;
    let one = Automation::load(connection, automation_id)?;
    let definition = one.defined()?;
    let paused = all_paused(connection)?;
    let runs = runs_of(connection, &one.id, 50)?;
    let latest = &runs[..runs.len().min(7)];
    let mut view = one.summary(reading, &definition, paused, latest);
    view["definition"] = definition;
    view["postsReviews"] = json!(one.posts_reviews);
    view["runs"] = json!(runs);
    view["allPaused"] = json!(paused);
    made(
        || format!("the automation {automation_id}"),
        json!({ "cursor": cursor, "automation": view }),
    )
}

/// Whether the person paused every automation.
pub fn all_paused(connection: &Connection) -> Result<bool, ReadError> {
    let sql = "SELECT value FROM settings WHERE key = 'automations_paused'";
    let value: Option<String> = first(connection, sql, [], |row| row.get(0))?;
    Ok(value.as_deref() == Some("on"))
}

/// An automation's runs, newest first: a slot that started reviews shows its reviews, and itself only where it has more
/// to say.
fn runs_of(
    connection: &Connection,
    automation_id: &str,
    count: i64,
) -> Result<Vec<AutomationRun>, ReadError> {
    let runs = rows(
        connection,
        include_str!("sql/automationRuns.sql"),
        (automation_id, count),
        |row| {
            let (task_id, thread_id): (Option<String>, Option<String>) =
                (row.get(9)?, row.get(10)?);
            let title: Option<String> = row.get(11)?;
            let waiting: bool = row.get(12)?;
            let task = task_id.zip(thread_id).map(|(id, thread_id)| {
                json!({ "id": id, "threadId": thread_id, "title": title.unwrap_or_default(), "needsYou": waiting })
            });
            Ok(json!({
                "id": row.get::<_, String>(0)?,
                "cause": row.get::<_, String>(1)?,
                "subject": row.get::<_, Option<String>>(4)?,
                "state": row.get::<_, String>(5)?,
                "reason": row.get::<_, Option<String>>(6)?,
                "dueAt": row.get::<_, String>(7)?,
                "at": row.get::<_, String>(8)?,
                "task": task,
            }))
        },
    )?;
    let what = || format!("the runs of {automation_id}");
    made(what, Value::Array(runs))
}

/// An automation's definition, or none where it breaks a rule of its schema.
pub fn definition(value: Value) -> Option<AutomationDefinition> {
    let kept = value.get("schedule").is_some_and(schedule_holds);
    let definition = althar_wire::server::decode(value).ok()?;
    kept.then_some(definition)
}

/// Whether a schedule is one its schema takes.
pub fn is_schedule(value: &Value) -> bool {
    schedule_holds(value) && althar_wire::server::decode::<Schedule>(value.clone()).is_ok()
}

/// What a schedule's schema asks beside its shape: a time of day, words in what a filter compares with, a pattern
/// JavaScript reads as one where it matches one, and filters on what its event can be narrowed by.
fn schedule_holds(schedule: &Value) -> bool {
    let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
    let every = text(schedule, "every").unwrap_or_default();
    let filters = schedule.get("only").and_then(Value::as_array);
    text(schedule, "at").is_none_or(|at| every != "week" || is_time_of_day(&at))
        && text(schedule, "label").is_none_or(|label| {
            every != "issueLabeled" || says(&label) && matches(schedule, &label)
        })
        && filters.into_iter().flatten().all(|filter| {
            text(filter, "value").is_some_and(|value| says(&value) && matches(filter, &value))
                && text(filter, "field").is_some_and(|field| fields_of(&every).contains(&&*field))
        })
}

/// Whether what it compares with reads as a pattern, where it matches one (`readsAsPattern`).
fn matches(compared: &Value, with: &str) -> bool {
    compared["match"] != "matches" || reads_as_pattern(with)
}

/// `/\S/`.
fn says(text: &str) -> bool {
    text.chars().any(|one| !is_space(one))
}

/// `TimeOfDay`, `^([01]\d|2[0-3]):[0-5]\d$`: `09:30`.
fn is_time_of_day(text: &str) -> bool {
    let two = |part: &str| part.len() == 2 && part.bytes().all(|byte| byte.is_ascii_digit());
    text.split_once(':')
        .is_some_and(|(hour, minute)| two(hour) && two(minute) && hour < "24" && minute < "60")
}

/// `EVENT_FIELDS`: what each event can be narrowed by.
fn fields_of(event: &str) -> &'static [&'static str] {
    match event {
        "pullRequestOpened"
        | "reviewRequested"
        | "pullRequestPushed"
        | "pullRequestConflicted"
        | "pullRequestApproved"
        | "changesRequested"
        | "pullRequestMerged"
        | "pullRequestClosed" => &["title", "author", "source", "target"],
        "checksFailed" => &["title", "author", "source", "target", "check"],
        "pullRequestCommented" | "mentioned" => &[
            "comment",
            "commenter",
            "title",
            "author",
            "source",
            "target",
        ],
        "branchChecksFailed" => &["check"],
        "issueOpened" | "issueAssigned" => &["title", "label"],
        "issueLabeled" => &["title"],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_schedule_is_held_to_its_rules() {
        let week = |at: &str| schedule_holds(&json!({ "every": "week", "days": [1], "at": at }));
        assert!(week("09:30") && week("23:59") && week("00:00"));
        assert!(!week("24:00") && !week("9:30") && !week("09:60") && !week("09:30 "));
        let only = |every: &str, field: &str, value: &str| {
            schedule_holds(
                &json!({ "every": every, "only": [{ "field": field, "match": "is", "value": value }] }),
            )
        };
        assert!(only("checksFailed", "check", "lint"));
        assert!(!only("pullRequestOpened", "check", "lint"));
        assert!(!only("branchPushed", "title", "x"));
        assert!(!only("issueOpened", "title", " \u{a0}"));
        assert!(!schedule_holds(
            &json!({ "every": "issueLabeled", "label": " " })
        ));
        // A pattern is one JavaScript takes, and only where it is matched as one.
        let labelled = |how: &str| {
            schedule_holds(&json!({ "every": "issueLabeled", "label": "(bug", "match": how }))
        };
        assert!(labelled("contains") && !labelled("matches"));
        let titled = |how: &str| {
            schedule_holds(&json!({
                "every": "issueOpened",
                "only": [{ "field": "title", "match": how, "value": "[" }]
            }))
        };
        assert!(titled("is") && !titled("matches"));
    }
}
