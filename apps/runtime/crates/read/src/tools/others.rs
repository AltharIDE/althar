//! What an agent reads of the project's other tasks and its coordinator's conversation (`readThread` and `readTaskDiff`,
//! packages/runtime/src/coordinator/coordinator.ts): a thread as text, and a task's change as it stands.

use althar_rt_place::worktrees::other_tasks::{change_of, places_of};
use althar_rt_place::worktrees::other_tasks_words::{DiffAsked, diff_words};
use althar_rt_store::items::transcript::{Part, Saying, Transcript, transcript};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::failure::{Failure, Says};
use althar_tools::registry::{Answer, Call};

use super::reading;
use crate::{Connection, Queries, Reading};

/// How many characters of a thread are read at once.
const BUDGET: usize = 30_000;

/// A task of the caller's project, as a tool names it.
pub(super) struct Task {
    pub id: String,
    pub slug: String,
    pub title: String,
    pub thread_id: String,
}

/// A task of this project, by its id or its slug; none where it has none such (`taskOf`).
pub(super) fn task_of(
    connection: &Connection,
    project_id: &str,
    reference: &str,
) -> Result<Option<Task>, ReadError> {
    first(
        connection,
        "SELECT k.id, k.slug, k.title, t.id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
            WHERE k.project_id = ?1 AND (k.id = ?2 OR k.slug = ?2)",
        [project_id, reference],
        |row| {
            Ok(Task {
                id: row.get(0)?,
                slug: row.get(1)?,
                title: row.get(2)?,
                thread_id: row.get(3)?,
            })
        },
    )
}

/// What is said of a task the project doesn't have.
pub(super) fn no_task(reference: &str) -> Failure {
    Failure::Refused(format!(
        "This project has no task {reference}. list_tasks shows them."
    ))
}

/// A field of what the agent gave.
pub(super) fn field<'a>(input: &'a Option<Json>, key: &str) -> Option<&'a Json> {
    input.as_ref().and_then(|input| input.field(key))
}

/// One of its fields that is text.
pub(super) fn text<'a>(input: &'a Option<Json>, key: &str) -> Option<&'a str> {
    field(input, key).and_then(Json::text)
}

/// One of its fields that is a number.
fn number(input: &Option<Json>, key: &str) -> Option<f64> {
    match field(input, key) {
        Some(Json::Number(number)) => Some(*number),
        _ => None,
    }
}

/// Whose thread is read.
enum Whose {
    Coordinator,
    Task(String),
    Own,
}

fn thread_read(
    connection: &Connection,
    reading: &Reading,
    access: &Access,
    whose: &Whose,
    before: Option<usize>,
) -> Result<Option<Transcript>, ReadError> {
    let project_id = access.project_id.as_str();
    let thread_id = match whose {
        Whose::Own => access.thread_id.clone(),
        Whose::Task(reference) => match task_of(connection, project_id, reference)? {
            Some(task) => task.thread_id,
            None => return Ok(None),
        },
        Whose::Coordinator => {
            let sql = "SELECT id FROM threads WHERE project_id = ?1 AND kind = 'coordinator' AND owner_actor_id = ?2";
            let person_id = reading.instance.person_id.as_str();
            let own = first(connection, sql, [project_id, person_id], |row| row.get(0))?;
            own.ok_or_else(|| ReadError::not_found("project", project_id))?
        }
    };
    let part = Part {
        before,
        // In its own conversation, what it said is its own.
        saying: Saying {
            agent: (thread_id == access.thread_id).then_some("you"),
            ..Saying::default()
        },
        ..Part::default()
    };
    transcript(connection, &thread_id, BUDGET, part).map(Some)
}

/// `read_thread`: a task's thread, or the coordinator's own conversation: its latest part, or the part before an earlier
/// read.
pub(super) async fn read_thread(
    queries: Queries,
    says: Says,
    call: Call,
) -> Result<Answer, Failure> {
    let Call { input, access } = call;
    let task = text(&input, "task").map(str::to_owned);
    let whose = match (field(&input, "coordinator"), &task) {
        (Some(Json::Bool(true)), Some(_)) => {
            let why = "Choose either a task or coordinator: true.";
            return Ok(Answer::Text(why.to_owned()));
        }
        (Some(Json::Bool(true)), None) => Whose::Coordinator,
        (_, Some(task)) => Whose::Task(task.clone()),
        (_, None) => Whose::Own,
    };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "one below none is none, and one past any thread's end is its end"
    )]
    let before = number(&input, "before").map(|before| before as usize);
    let read = reading(&queries, move |connection, reading| {
        thread_read(connection, reading, &access, &whose, before)
    });
    let read = read.await.map_err(|error| says.failed(error))?;
    let Some(Transcript { text, omitted }) = read else {
        return Err(no_task(&task.unwrap_or_default()));
    };
    Ok(Answer::Text(match (text.is_empty(), omitted) {
        (true, _) if before.is_none() => "The thread is empty.".to_owned(),
        (true, _) => "Nothing comes before that.".to_owned(),
        (false, 0) => text,
        (false, _) => format!(
            "(The {omitted} earliest items are left out: read_thread with before {omitted} reads back from there.)\n{text}"
        ),
    }))
}

/// `read_task_diff`: another task's change, uncommitted work included, read without touching its folder.
pub(super) async fn read_task_diff(
    queries: Queries,
    says: Says,
    call: Call,
) -> Result<Answer, Failure> {
    let Call { input, access } = call;
    let reference = text(&input, "task").unwrap_or_default().to_owned();
    let named = reference.clone();
    let found = reading(&queries, move |connection, reading| {
        let Some(task) = task_of(connection, &access.project_id, &named)? else {
            return Ok(None);
        };
        let places = places_of(connection, &reading.instance.device_id, &task.id)?;
        Ok(Some((task, places)))
    });
    let found = found.await.map_err(|error| says.failed(error))?;
    let (task, places) = found.ok_or_else(|| no_task(&reference))?;
    let paths = match field(&input, "paths") {
        Some(Json::Array(paths)) => (paths.iter())
            .filter_map(|path| path.text().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    };
    let asked = DiffAsked {
        paths,
        page: number(&input, "page"),
    };
    let git = &queries.git;
    let change = change_of(git, &places).await;
    let change = change.map_err(|error| says.failed(error))?;
    let words = diff_words(git, (&task.slug, &task.title), &change, &asked).await;
    let words = words.map_err(|failed| says.failed(ActError::from(failed)))?;
    Ok(Answer::Text(words))
}
