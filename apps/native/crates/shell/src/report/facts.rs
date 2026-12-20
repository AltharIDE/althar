//! What a report says of the runtime (apps/desktop/src/main/report/facts.ts): its agents and whether each is signed in,
//! the store's migrations, the projects' and repositories' names (to hide, never to send), the thread it was asked from,
//! and the latest turns that failed. All read as the runtime answered, each field checked, nothing else kept.

use serde::Serialize;
use serde_json::Value;

use crate::diagnostics::crash_reports::HiddenNames;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentFacts {
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    pub adapter: Option<String>,
    /// signed_in, signed_out, unknown, not_installed.
    pub sign_in: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnFacts {
    pub id: String,
    pub thread_id: String,
    pub task_id: Option<String>,
    pub agent: String,
    pub state: String,
    pub error_class: Option<String>,
    pub ended_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Migration {
    pub id: i64,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadFacts {
    pub task_id: Option<String>,
    pub project_id: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RuntimeFacts {
    pub agents: Vec<AgentFacts>,
    pub migrations: Vec<Migration>,
    pub projects: Vec<String>,
    pub repositories: Vec<String>,
    pub thread: Option<ThreadFacts>,
    pub turns: Vec<TurnFacts>,
}

impl RuntimeFacts {
    /// The names a report hides.
    pub fn names(&self) -> HiddenNames {
        HiddenNames {
            projects: self.projects.clone(),
            repositories: self.repositories.clone(),
        }
    }
}

const SIGN_INS: [&str; 4] = ["signed_in", "signed_out", "unknown", "not_installed"];

fn text(value: Option<&Value>, most: usize) -> Option<String> {
    value?
        .as_str()
        .filter(|text| text.chars().count() <= most)
        .map(str::to_owned)
}

/// A text or null: Some(None) for null, None for anything else.
fn text_or_null(value: Option<&Value>, most: usize) -> Option<Option<String>> {
    match value {
        Some(Value::Null) => Some(None),
        other => text(other, most).map(Some),
    }
}

fn agent_in(value: &Value) -> Option<AgentFacts> {
    let sign_in = text(value.get("signIn"), 32).filter(|said| SIGN_INS.contains(&said.as_str()))?;
    Some(AgentFacts {
        id: text(value.get("id"), 64)?,
        name: text(value.get("name"), 64)?,
        version: text_or_null(value.get("version"), 64)?,
        adapter: text_or_null(value.get("adapter"), 64)?,
        sign_in,
    })
}

fn turn_in(value: &Value) -> Option<TurnFacts> {
    Some(TurnFacts {
        id: text(value.get("id"), 64)?,
        thread_id: text(value.get("threadId"), 64)?,
        task_id: text_or_null(value.get("taskId"), 64)?,
        agent: text(value.get("agent"), 64)?,
        state: text(value.get("state"), 32)?,
        error_class: text_or_null(value.get("errorClass"), 64)?,
        ended_at: text_or_null(value.get("endedAt"), 32)?,
    })
}

fn list_of<T>(value: Option<&Value>, item: impl Fn(&Value) -> Option<T>, most: usize) -> Vec<T> {
    value
        .and_then(Value::as_array)
        .map(|list| list.iter().take(most).filter_map(item).collect())
        .unwrap_or_default()
}

/// The runtime's answer as facts; none where it is no answer at all.
pub fn facts_in(value: &Value) -> Option<RuntimeFacts> {
    let value = value.as_object()?;
    let thread = value.get("thread").and_then(|thread| {
        Some(ThreadFacts {
            task_id: text_or_null(thread.get("taskId"), 64)?,
            project_id: text(thread.get("projectId"), 64)?,
        })
    });
    Some(RuntimeFacts {
        agents: list_of(value.get("agents"), agent_in, 64),
        migrations: list_of(
            value.get("migrations"),
            |each| {
                Some(Migration {
                    id: each.get("id")?.as_i64()?,
                    name: text(each.get("name"), 200)?,
                })
            },
            500,
        ),
        projects: list_of(value.get("projects"), |each| text(Some(each), 200), 2_000),
        repositories: list_of(
            value.get("repositories"),
            |each| text(Some(each), 200),
            5_000,
        ),
        thread,
        turns: list_of(value.get("turns"), turn_in, 40),
    })
}

/// How many agents a report names.
pub const REPORTED_AGENTS: usize = 10;

/// The agents a report names: those on this computer first, then the rest, ten at most.
pub fn reported_agents(agents: &[AgentFacts]) -> Vec<AgentFacts> {
    let here = |agent: &&AgentFacts| {
        agent.sign_in != "not_installed" && (agent.sign_in != "unknown" || agent.version.is_some())
    };
    agents
        .iter()
        .filter(here)
        .chain(agents.iter().filter(|agent| !here(agent)))
        .take(REPORTED_AGENTS)
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_only_what_the_runtime_may_say_each_field_checked() {
        let facts = facts_in(&json!({
            "agents": [
                { "id": "codex", "name": "Codex", "version": null, "adapter": null, "signIn": "not_installed" },
                { "id": "claude-code", "name": "Claude Code", "version": "2.1.0", "adapter": "0.9.0", "signIn": "signed_in" },
                { "id": "bad", "name": "Bad", "version": null, "adapter": null, "signIn": "maybe" },
            ],
            "migrations": [{ "id": 18, "name": "questions" }, { "id": 1.5, "name": "x" }],
            "projects": ["Kestrel", 3],
            "repositories": ["kestrel-api"],
            "thread": { "taskId": null, "projectId": "prj_1" },
            "turns": [{ "id": "t1", "threadId": "th1", "taskId": null, "agent": "codex", "state": "failed", "errorClass": "transient", "endedAt": "2026-01-01T00:00:00Z" }],
        }))
        .unwrap();
        assert_eq!(facts.agents.len(), 2);
        assert_eq!(reported_agents(&facts.agents)[0].id, "claude-code");
        assert_eq!(
            facts.migrations,
            vec![Migration {
                id: 18,
                name: "questions".into()
            }]
        );
        assert_eq!(facts.projects, vec!["Kestrel".to_owned()]);
        assert_eq!(
            facts.thread,
            Some(ThreadFacts {
                task_id: None,
                project_id: "prj_1".into()
            })
        );
        assert_eq!(facts.turns.len(), 1);
        assert_eq!(facts_in(&Value::Null), None);
    }
}
