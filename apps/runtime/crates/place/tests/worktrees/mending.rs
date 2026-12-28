//! Links repaired while more than one asks: the commands that fail at once in a worktree whose link broke, and a task's
//! folder asked for by two.

use std::fs;

use althar_rt_place::worktrees::room::{KEPT_FREE, Room};
use serde_json::{Value, json};

use crate::calls::Functions;
use crate::stage::{Stage, althar, git};

pub const TASK: &str = "task_00000000000000000000000000000001";

fn row(table: &str, columns: &str, values: &str) -> Value {
    format!("INSERT INTO {table} ({columns}) VALUES ({values})").into()
}

/// A task's worktree on its branch in a repository, and the record of it.
pub fn placed(stage: &Stage, state: &str) -> Vec<Value> {
    let repo = stage.root.join("repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "maintenance.auto", "false"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "Start"]);
    let tree = stage.root.join("trees/meridian/pay/repo");
    let tree = tree.to_str().unwrap();
    git(&repo, &["worktree", "add", "-q", "-b", "althar/pay", tree]);
    let id = |kind: &str, number: u8| format!("'{kind}_{number:032}'");
    let at = "'2026-12-01T09:00:00.000Z'";
    let (act, project, task) = (id("act", 1), id("proj", 1), id("task", 1));
    let (device, binding) = (id("dev", 1), id("repo", 1));
    let actor = |number, kind, name| {
        let values = format!("{}, '{kind}', '{name}', {at}", id("act", number));
        row("actors", "id, kind, display_name, created_at", &values)
    };
    vec![
        actor(1, "person", "You"),
        actor(2, "system", "Althar"),
        row(
            "devices",
            "id, name, created_at",
            &format!("{device}, 'Host', {at}"),
        ),
        row(
            "projects",
            "id, slug, name, created_by_actor_id, created_at",
            &format!("{project}, 'meridian', 'Meridian', {act}, {at}"),
        ),
        row(
            "repository_bindings",
            "id, project_id, slug, role, display_name, created_at",
            &format!("{binding}, {project}, 'repo', 'primary', 'The repo', {at}"),
        ),
        row(
            "repository_locations",
            "id, project_id, binding_id, device_id, kind, path, state, created_at",
            &format!(
                "{}, {project}, {binding}, {device}, 'existing', '{}', 'ready', {at}",
                id("loc", 1),
                repo.display()
            ),
        ),
        row(
            "tasks",
            "id, project_id, title, slug, state, created_by_actor_id, created_at",
            &format!("{task}, {project}, 'Pay', 'pay', 'open', {act}, {at}"),
        ),
        row(
            "threads",
            "id, project_id, kind, task_id, created_at",
            &format!("{}, {project}, 'task', {task}, {at}", id("thr", 1)),
        ),
        row(
            "folders",
            "id, project_id, task_id, binding_id, device_id, access, path, base_ref, branch, state, created_at, branched_at",
            &format!(
                "{}, {project}, {task}, {binding}, {device}, 'write', '{tree}', 'main', 'althar/pay', '{state}', {at}, {at}",
                id("ws", 1)
            ),
        ),
    ]
}

/// A launch over the record, and how many of a kind it holds.
pub async fn launched(stage: &Stage, rows: Vec<Value>) -> Functions {
    let functions = Functions::new(althar().0);
    let (store, trees) = (stage.root.join("record.sqlite"), stage.root.join("trees"));
    let args = [json!(store), json!(trees), json!(rows)];
    functions.call("launch", &args).await.unwrap();
    functions
}

async fn count(functions: &Functions, of: &str) -> Value {
    let query = format!("SELECT json_array(count(*)) AS row FROM {of}");
    functions.call("rows", &[query.into()]).await.unwrap()[0][0].clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn commands_that_fail_at_once_all_run_again_after_one_repair() {
    let stage = Stage::new();
    let rows = placed(&stage, "ready");
    let on = launched(&stage, rows).await;
    let tree = stage.root.join("trees/meridian/pay/repo");
    fs::write(tree.join(".git"), "gitdir: /nowhere/.git/worktrees/repo\n").unwrap();
    let ask = |args: Value| on.on_git(tree.clone(), args);
    let said = tokio::join!(
        ask(json!(["rev-parse", "--abbrev-ref", "HEAD"])),
        ask(json!(["status", "--porcelain"])),
        ask(json!(["branch", "--show-current"])),
        ask(json!(["rev-parse", "--show-prefix"])),
    );
    let said = [said.0, said.1, said.2, said.3];
    let said = said.map(|one| one.expect("git works there again"));
    assert_eq!(
        said,
        [
            json!("althar/pay"),
            json!(""),
            json!("althar/pay"),
            json!("")
        ]
    );
    assert_eq!(count(&on, "record_events").await, 1);
    assert_eq!(count(&on, "thread_items").await, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_folder_two_ask_for_comes_back_once() {
    let stage = Stage::new();
    let rows = placed(&stage, "cleaned");
    fs::remove_dir_all(stage.root.join("trees/meridian")).unwrap();
    let on = launched(&stage, rows).await;
    let (one, other) = tokio::join!(on.back(TASK), on.back(TASK));
    let mut said = [one.unwrap(), other.unwrap()];
    said.sort();
    assert_eq!(said, [false, true]);
    assert_eq!(count(&on, "record_events").await, 1);
    assert_eq!(count(&on, "thread_items").await, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_folder_the_disk_has_no_room_for_stays_away_until_there_is() {
    let stage = Stage::new();
    let rows = placed(&stage, "cleaned");
    fs::remove_dir_all(stage.root.join("trees/meridian")).unwrap();
    let on = launched(&stage, rows).await;
    on.with_room(Room::read_by(|_| Some(KEPT_FREE - 1))).await;
    let refused = on.back(TASK).await.unwrap_err();
    assert_eq!(refused["_tag"], "NoRoom");
    assert!(!stage.root.join("trees/meridian").exists());
    assert_eq!(count(&on, "record_events").await, 0);
    on.with_room(Room::read_by(|_| Some(KEPT_FREE))).await;
    assert_eq!(on.back(TASK).await, Ok(true));
}
