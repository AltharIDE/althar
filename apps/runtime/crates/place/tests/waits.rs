//! What a task waits for (`waitFor`, packages/runtime/src/workspace/tasks/waits.ts): never itself, nor round a loop, nor a
//! task of another project's, and nothing where it merged already. That a plan starts once they have is workflow's.
#![cfg(unix)]

mod common;

use althar_record::json::Json;
use althar_rt_place::projects::waits::{Came, wait_for};

use common::support::home::{Home, PERSON, PROJECT};

const AT: &str = "2026-11-02T08:00:00.000Z";
const OTHER: &str = "proj_00000000000000000000000000000009";

fn id(number: u32) -> String {
    format!("task_{number:032}")
}

/// The tasks one to three, a fourth that merged, and a fifth in another project.
fn home() -> Home {
    let home = Home::of(&Json::Null);
    let task = |number: u32, project: &str, state: &str, settled: &str| {
        format!(
            "INSERT INTO tasks (id, project_id, title, slug, state, created_by_actor_id, created_at, settled_at)
               VALUES ('{id}', '{project}', 'Task {number}', 'task-{number}', '{state}', '{PERSON}', '{AT}', {settled});",
            id = id(number),
        )
    };
    let merged = format!("'{AT}'");
    let seed = [
        format!("INSERT INTO actors (id, kind, display_name, created_at) VALUES ('{PERSON}', 'person', 'You', '{AT}');"),
        format!(
            "INSERT INTO projects (id, slug, name, created_by_actor_id, created_at)
               VALUES ('{PROJECT}', 'meridian', 'Meridian', '{PERSON}', '{AT}'), ('{OTHER}', 'books', 'Books', '{PERSON}', '{AT}');"
        ),
        task(1, PROJECT, "draft", "NULL"),
        task(2, PROJECT, "draft", "NULL"),
        task(3, PROJECT, "open", "NULL"),
        task(4, PROJECT, "done", &merged),
        task(5, OTHER, "draft", "NULL"),
    ];
    home.beside.execute_batch(&seed.concat()).unwrap();
    home
}

async fn waits(home: &Home, task: u32, on: &[u32]) -> Vec<(String, Came)> {
    let (task, on): (String, Vec<String>) = (id(task), on.iter().copied().map(id).collect());
    let waited = home
        .ledger
        .write(None, move |writing| wait_for(writing, &task, &on, PERSON));
    let waited = waited.await.unwrap();
    waited.into_iter().map(|one| (one.on, one.came)).collect()
}

fn refused(why: &str) -> Came {
    Came::Refused(why.to_owned())
}

#[tokio::test]
async fn a_task_waits_for_others_once_each_and_never_round_a_loop() {
    let home = home();
    let came = waits(&home, 1, &[2, 2, 4, 1]).await;
    let itself = refused("A task can’t wait for itself.");
    assert_eq!(
        came,
        [
            ("task-2".to_owned(), Came::Added),
            ("task-2".to_owned(), Came::Waits),
            ("task-4".to_owned(), Came::Merged),
            ("task-1".to_owned(), itself),
        ]
    );
    let came = waits(&home, 2, &[3]).await;
    assert_eq!(came, [("task-3".to_owned(), Came::Added)]);
    // However far along.
    let looped = refused("task-1 waits for task-3 already, so neither would ever start.");
    assert_eq!(waits(&home, 3, &[1]).await, [("task-1".to_owned(), looped)]);
    let kept = "SELECT t.slug, o.slug FROM task_waits w JOIN tasks t ON t.id = w.task_id JOIN tasks o ON o.id = w.on_task_id
      ORDER BY w.rowid";
    let kept = home.read(kept).text();
    assert_eq!(kept, r#"[["task-1","task-2"],["task-2","task-3"]]"#);
}

/// One that merged and opened again is waited for once a task is told to again, last of those it waits for.
#[tokio::test]
async fn a_task_waits_anew_for_one_that_merged_and_opened_again() {
    let home = home();
    waits(&home, 1, &[2, 3]).await;
    let reopened = format!(
        "UPDATE tasks SET state = 'done', settled_at = '{AT}' WHERE id = '{0}';
         UPDATE tasks SET state = 'open', settled_at = NULL WHERE id = '{0}';",
        id(2)
    );
    home.beside.execute_batch(&reopened).unwrap();
    let waiting = "SELECT o.slug, w.cleared_at IS NULL FROM task_waits w JOIN tasks o ON o.id = w.on_task_id ORDER BY w.created_at, w.rowid";
    assert_eq!(home.read(waiting).text(), r#"[["task-2",0],["task-3",1]]"#);
    let again = waits(&home, 1, &[2]).await;
    assert_eq!(again, [("task-2".to_owned(), Came::Added)]);
    assert_eq!(
        waits(&home, 1, &[2]).await,
        [("task-2".to_owned(), Came::Waits)]
    );
    assert_eq!(home.read(waiting).text(), r#"[["task-3",1],["task-2",1]]"#);
}

#[tokio::test]
async fn a_task_waits_for_none_of_another_projects() {
    let home = home();
    let other = refused("It isn’t a task of this project.");
    assert_eq!(waits(&home, 1, &[5]).await, [(id(5), other)]);
    let none = refused("There is no such task.");
    assert_eq!(waits(&home, 9, &[1]).await, [(id(1), none)]);
}
