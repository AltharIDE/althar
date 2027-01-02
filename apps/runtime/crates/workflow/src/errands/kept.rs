//! An errand and its steps as the store keeps them.

use althar_kit::js::by_language;
use althar_record::fields;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ValueRef};
use althar_rt_place::errands::step_words::SaidStep;
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use serde_json::Value;

/// The reason kept when the person calls an errand off, which the agents read: their line says only that it is.
pub const CALLED_OFF: &str = "The person called it off.";

/// What a press's errand's message id starts with: kept from a press in the window, not a message.
pub const PRESSED: &str = "press:";

/// How an errand stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Open,
    Paused,
    Done,
    Cancelled,
}

impl State {
    pub const fn word(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Paused => "paused",
            Self::Done => "done",
            Self::Cancelled => "cancelled",
        }
    }
}

impl FromSql for State {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let word = value.as_str()?;
        [Self::Open, Self::Paused, Self::Done, Self::Cancelled]
            .into_iter()
            .find(|state| state.word() == word)
            .ok_or(FromSqlError::InvalidType)
    }
}

/// An errand.
#[derive(Clone, Debug)]
pub struct Row {
    pub id: String,
    pub project_id: String,
    pub thread_id: String,
    pub message_id: String,
    pub words: String,
    pub state: State,
    pub reason: Option<String>,
}

impl Row {
    /// Kept from a press: the person's word as it stands, so Althar takes its steps itself, in no turn.
    pub fn is_pressed(&self) -> bool {
        self.message_id.starts_with(PRESSED)
    }
}

/// A step of one.
#[derive(Clone, Debug)]
pub struct Step {
    pub key: String,
    pub task_id: Option<String>,
    pub head: Option<String>,
    pub branch: Option<String>,
    /// What was asked, as it is kept: exactly what a call for it says.
    pub request: String,
    pub waits: Vec<Value>,
    pub done: bool,
    /// As the person reads it, with its tool and its target.
    pub said: SaidStep,
}

pub(super) fn errand_of(connection: &Connection, id: &str) -> Result<Option<Row>, ReadError> {
    first(
        connection,
        "SELECT id, project_id, thread_id, message_id, words, state, reason FROM errands WHERE id = ?1",
        [id],
        |row| {
            Ok(Row {
                id: row.get(0)?,
                project_id: row.get(1)?,
                thread_id: row.get(2)?,
                message_id: row.get(3)?,
                words: row.get(4)?,
                state: row.get(5)?,
                reason: row.get(6)?,
            })
        },
    )
}

/// Its steps, in order.
pub(crate) fn steps_of(connection: &Connection, id: &str) -> Result<Vec<Step>, ReadError> {
    let kept = rows(
        connection,
        "SELECT step_key, task_id, head, target_branch, request, waits, state, tool, target, says
            FROM errand_steps WHERE errand_id = ?1 ORDER BY position",
        [id],
        |row| {
            let step = Step {
                key: row.get(0)?,
                task_id: row.get(1)?,
                head: row.get(2)?,
                branch: row.get(3)?,
                request: row.get(4)?,
                waits: Vec::new(),
                done: row.get::<_, String>(6)? == "done",
                said: SaidStep {
                    tool: row.get(7)?,
                    target: row.get(8)?,
                    says: row.get(9)?,
                    ..SaidStep::default()
                },
            };
            Ok((step, row.get::<_, String>(5)?))
        },
    )?;
    let whole = |(step, waits): (Step, String)| {
        let unread = |error| ReadError::unreadable(format!("a step of {id}"), error);
        Ok(Step {
            waits: serde_json::from_str(&waits).map_err(unread)?,
            said: SaidStep {
                request: serde_json::from_str(&step.request).map_err(unread)?,
                waits: serde_json::from_str(&waits).map_err(unread)?,
                ..step.said
            },
            ..step
        })
    };
    kept.into_iter().map(whole).collect()
}

/// What a step to keep waits for; `says` is what the person reads after "once" ("it’s open").
#[derive(Clone, Debug)]
pub struct Wait {
    pub kind: &'static str,
    pub target: String,
    pub says: &'static str,
}

/// A step to keep.
#[derive(Clone, Debug)]
pub struct ToKeep {
    pub key: &'static str,
    pub tool: &'static str,
    pub task_id: String,
    pub target: String,
    pub head: String,
    pub branch: String,
    /// The step in a few plain words for the person: "Merge PR #12".
    pub says: String,
    pub request: Json,
    pub waits: Vec<Wait>,
}

impl ToKeep {
    pub(super) fn json(&self) -> Json {
        let waits = self.waits.iter().map(|wait| {
            fields! { "kind" => wait.kind, "target" => wait.target.as_str(), "says" => wait.says }
        });
        fields! {
            "key" => self.key,
            "tool" => self.tool,
            "taskId" => self.task_id.as_str(),
            "target" => self.target.as_str(),
            "head" => self.head.as_str(),
            "branch" => self.branch.as_str(),
            "says" => self.says.as_str(),
            "request" => self.request.clone(),
            "waits" => Json::List(waits.collect()),
        }
    }
}

/// A value as JSON, its objects' fields in their names' order: the same for the same value, however it was made.
pub fn stable(value: &Json) -> String {
    fn sorted(value: &Json) -> Json {
        match value {
            Json::Fields(fields) => {
                let mut fields: Vec<(String, Json)> = (fields.iter())
                    .map(|(name, value)| (name.clone(), sorted(value)))
                    .collect();
                fields.sort_by(|(a, _), (b, _)| by_language(a, b));
                Json::Fields(fields)
            }
            Json::List(items) => Json::List(items.iter().map(sorted).collect()),
            plain => plain.clone(),
        }
    }
    sorted(value).text()
}
