//! The projects (packages/runtime/src/read/queries/home.ts, `projectsOf`): every one not archived, newest first, with its
//! work, its rules for accounts, and how much waits on the person in it.

use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;
use althar_wire::generated::{HomeTask, ProjectSummary};
use rusqlite::Connection;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::Reading;
use crate::attention::waiting_in;
use crate::calls::CallRow;
use crate::nulls::said_null;

/// The projects a person made, `tasks` and `calls` being what waits on them. What the store's rows
/// don't say is read from Althar's own state of the agents: the sessions in a turn, which the store then keeps only while its
/// turn can go on, and the tasks whose next turn waits for its account's usage to reset.
pub fn projects(
    connection: &Connection,
    reading: &Reading,
    tasks: &[HomeTask],
    calls: &[CallRow],
) -> Result<Vec<ProjectSummary>, ReadError> {
    let yours = waiting_in(tasks, calls);
    let sessions = reading.minding.now().sessions();
    let turning = sessions.iter().filter(|on| on.in_turn);
    let turning: Vec<&str> = turning.map(|on| &*on.session_id).collect();
    let resetting = sessions.iter().filter(|on| !on.in_turn && on.out.is_some());
    let resetting: Vec<&str> = resetting.map(|on| &*on.agent.task_id).collect();
    let found = rows(
        connection,
        include_str!("sql/projects.sql"),
        (
            &reading.instance.device_id,
            &reading.instance.person_id,
            json!(turning).to_string(),
            json!(resetting).to_string(),
        ),
        |row| {
            Ok(Found {
                id: row.get(0)?,
                name: row.get(1)?,
                slug: row.get(2)?,
                ink: row.get(3)?,
                last_work_at: row.get(4)?,
                repository: row.get(5)?,
                repositories: row.get(6)?,
                tasks: row.get(7)?,
                running: row.get(8)?,
                working: row.get(9)?,
                usage_limit: row.get(10)?,
                rotate_accounts: row.get(11)?,
                only_accounts: row.get(12)?,
                coordinator_thread_id: row.get(13)?,
            })
        },
    )?;
    let count = |count: i64| (count as f64).into();
    let summary = |found: Found| {
        let part = |what: &'static str| {
            let id = found.id.clone();
            move |error| ReadError::unreadable(format!("{what} of {id}"), error)
        };
        // Where its tasks' worktrees are, once it has had a task (ADR-006).
        let worktrees = (found.tasks > 0).then(|| {
            let place = reading.config.worktree_root.join(&found.slug);
            place.to_string_lossy().into_owned()
        });
        let only = found.only_accounts.as_deref().map(serde_json::from_str);
        Ok(ProjectSummary {
            ink: read(found.ink.clone()).map_err(part("the ink"))?,
            usage_limit: read(found.usage_limit.clone()).map_err(part("the usage limit rule"))?,
            repositories: serde_json::from_str(&found.repositories)
                .map_err(part("the repositories"))?,
            only_accounts: only.transpose().map_err(part("the accounts allowed"))?,
            yours: (yours.get(found.id.as_str()).copied().unwrap_or(0) as f64).into(),
            rotate_accounts: found.rotate_accounts == Some(1),
            tasks: count(found.tasks),
            running: count(found.running),
            working: count(found.working),
            worktrees,
            id: found.id,
            name: found.name,
            slug: found.slug,
            last_work_at: found.last_work_at,
            repository: found.repository,
            extra: said_null("coordinatorThreadId", found.coordinator_thread_id.is_none()),
            coordinator_thread_id: found.coordinator_thread_id,
        })
    };
    found.into_iter().map(summary).collect()
}

/// A project's row, as `sql/projects.sql` reads it.
struct Found {
    id: String,
    name: String,
    slug: String,
    ink: String,
    last_work_at: Option<String>,
    repository: Option<String>,
    repositories: String,
    tasks: i64,
    running: i64,
    working: i64,
    usage_limit: String,
    rotate_accounts: Option<i64>,
    only_accounts: Option<String>,
    coordinator_thread_id: Option<String>,
}

fn read<T: DeserializeOwned>(word: String) -> Result<T, serde_json::Error> {
    serde_json::from_value(Value::String(word))
}
