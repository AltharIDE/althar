//! A task as its card is worked out from it: its row, with its plan, its latest run and what of it waits.

use althar_rt_store::ReadError;
use althar_rt_store::reads::first;
use rusqlite::{Connection, Row};
use serde_json::Value;

use crate::json::{parse, text, text_or_none};

pub struct Task {
    pub id: String,
    pub project_id: String,
    pub thread_id: String,
    pub title: String,
    pub slug: String,
    pub state: String,
    pub kept_at: Option<String>,
    pub created_at: String,
    pub branch: Option<String>,
    pub plan_id: Option<String>,
    pub plan_state: Option<String>,
    /// Its plan's parameters, null before it has one.
    pub parameters: Value,
    pub starts_at: Option<String>,
    pub proposed_at: Option<String>,
    pub run_state: Option<String>,
    pub run_at: Option<String>,
    /// The plan its latest run is of; none for a round after its plan's.
    pub run_plan: Option<String>,
    pub attempt_at: Option<String>,
    pub step: Option<String>,
    pub ship_at: Option<String>,
    /// How many calls of its wait on the person.
    pub waiting: i64,
    pub issue_drafts: i64,
    pub issue_changes: i64,
    /// The agent its lead last was, with its model and effort.
    pub lead: Option<String>,
    pub lead_model: Option<String>,
    pub lead_effort: Option<String>,
    pub first_session: Option<String>,
    pub last_ended: Option<String>,
    /// The thread its plan's reviewer is on.
    pub review: Option<String>,
    pub turns: i64,
    /// Its folder is being set up: by the setup kept for its repository (1), or the install its lockfile names (0).
    pub setting_up: Option<i64>,
    /// How many of its agents are on their way.
    pub starting: i64,
    /// What its held step kept, and why it is held.
    pub held: Option<String>,
    pub held_for: Option<String>,
    pub round_waits: i64,
    pub answers_wait: i64,
    pub turn_waits: i64,
    pub local: i64,
    pub scratch: bool,
    pub artifact_chat: bool,
    pub artifact_canvas_id: Option<String>,
    pub toward: Option<String>,
    /// The task a lead started it from: its id, slug, title and thread.
    pub parent_id: Option<String>,
    pub parent: Option<[String; 3]>,
}

impl Task {
    fn read(row: &Row<'_>, id: &str) -> rusqlite::Result<Self> {
        let parameters: Option<String> = row.get("parameters")?;
        let parent: [Option<String>; 3] = [
            row.get("parent_slug")?,
            row.get("parent_title")?,
            row.get("parent_thread")?,
        ];
        Ok(Self {
            id: id.to_owned(),
            project_id: row.get("project_id")?,
            thread_id: row.get("thread_id")?,
            title: row.get("title")?,
            slug: row.get("slug")?,
            state: row.get("state")?,
            kept_at: row.get("kept_at")?,
            created_at: row.get("created_at")?,
            branch: row.get("branch")?,
            plan_id: row.get("plan_id")?,
            plan_state: row.get("plan_state")?,
            parameters: parameters.map_or(Value::Null, |kept| parse(&kept)),
            starts_at: row.get("starts_at")?,
            proposed_at: row.get("proposed_at")?,
            run_state: row.get("run_state")?,
            run_at: row.get("run_at")?,
            run_plan: row.get("run_plan")?,
            attempt_at: row.get("attempt_at")?,
            step: row.get("step")?,
            ship_at: row.get("ship_at")?,
            waiting: row.get("waiting")?,
            issue_drafts: row.get("issue_drafts")?,
            issue_changes: row.get("issue_changes")?,
            lead: row.get("lead")?,
            lead_model: row.get("lead_model")?,
            lead_effort: row.get("lead_effort")?,
            first_session: row.get("first_session")?,
            last_ended: row.get("last_ended")?,
            review: row.get("review")?,
            turns: row.get("turns")?,
            setting_up: row.get("setting_up")?,
            starting: row.get("starting")?,
            held: row.get("held")?,
            held_for: row.get("held_for")?,
            round_waits: row.get("round_waits")?,
            answers_wait: row.get("answers_wait")?,
            turn_waits: row.get("turn_waits")?,
            local: row.get("local")?,
            scratch: row.get::<_, Option<String>>("shelf")?.as_deref() == Some("scratch"),
            artifact_chat: row.get::<_, i64>("artifact_chat")? == 1,
            artifact_canvas_id: row.get("artifact_canvas_id")?,
            toward: row.get("toward")?,
            parent_id: row.get("parent_id")?,
            parent: match parent {
                [Some(slug), Some(title), Some(thread)] => Some([slug, title, thread]),
                _ => None,
            },
        })
    }

    pub fn is(&self, state: &str) -> bool {
        self.state == state
    }

    pub fn proposed(&self) -> bool {
        self.plan_state.as_deref() == Some("proposed")
    }

    pub fn accepted(&self) -> bool {
        self.plan_state.as_deref() == Some("accepted")
    }

    pub fn run_is(&self, state: &str) -> bool {
        self.run_state.as_deref() == Some(state)
    }

    pub fn held_for(&self, reason: &str) -> bool {
        self.held_for.as_deref() == Some(reason)
    }

    /// Whether its plan says this of itself.
    pub fn says(&self, key: &str) -> bool {
        crate::json::is_true(&self.parameters, key)
    }

    pub fn said(&self, key: &str) -> &str {
        text(&self.parameters, key)
    }

    /// The worker its plan placed it on.
    pub fn worker(&self) -> Option<&str> {
        text_or_none(&self.parameters, "workerId").filter(|worker| !worker.is_empty())
    }
}

/// None where there is no such task, or it has no thread.
pub fn task(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<Option<Task>, ReadError> {
    first(
        connection,
        include_str!("../sql/standing.sql"),
        (task_id, device_id),
        |row| Task::read(row, task_id),
    )
}
