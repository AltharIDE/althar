//! Plans started by the person and as their time comes, where the store lets nothing through: what couldn't start is kept to
//! itself, and what an earlier launch left without its run is the person's to start again.

#![cfg(unix)]

mod support;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};
use support::{Window, profile, start, start_with, store, until};
use tempfile::TempDir;

const AT: &str = "2026-11-01T10:00:00.000Z";

fn id(kind: &str, number: u32) -> String {
    format!("{kind}_{number:032}")
}

/// A project with a repository, whose tasks have plans.
struct Project {
    profile: TempDir,
    root: PathBuf,
}

/// How a plan stands: its state, when it starts by itself, when it was accepted, and how many runs it has.
type Stands = (String, Option<String>, Option<String>, i64);

impl Project {
    fn new() -> Self {
        let profile = profile();
        let root = std::fs::canonicalize(profile.path()).unwrap();
        let project = Self { profile, root };
        project.project(1, None);
        project
    }

    fn sql(&self, sql: &str) {
        let store = store(&self.root);
        store
            .busy_timeout(std::time::Duration::from_secs(10))
            .unwrap();
        store.execute_batch(sql).unwrap();
    }

    fn project(&self, number: u32, archived_at: Option<&str>) {
        let archived = archived_at.map_or("NULL".to_owned(), |at| format!("'{at}'"));
        self.sql(&format!(
            "INSERT INTO projects (id, slug, name, created_by_actor_id, created_at, archived_at)
               VALUES ('{project}', 'books-{number}', 'Books', '{act}', '{AT}', {archived});",
            project = id("proj", number),
            act = person(),
        ));
    }

    /// The task `number` of `project`, as `state`, with a plan that is `planned` and starts at `starts_at`.
    fn task(&self, number: u32, project: u32, state: &str, planned: &str, starts_at: Option<&str>) {
        let settled = match state {
            "done" | "abandoned" => format!("'{AT}'"),
            _ => "NULL".to_owned(),
        };
        let decided = match planned {
            "accepted" => format!("'{AT}'"),
            _ => "NULL".to_owned(),
        };
        let starts = starts_at.map_or("NULL".to_owned(), |at| format!("'{at}'"));
        let steps =
            json!([{ "key": "implement", "agentId": "codex", "model": null, "skipped": false }]);
        self.sql(&format!(
            "INSERT INTO tasks (id, project_id, title, slug, state, created_by_actor_id, created_at, settled_at)
               VALUES ('{task}', '{project}', 'Task {number}', 'task-{number}', '{state}', '{act}', '{AT}', {settled});
             INSERT INTO threads (id, project_id, kind, task_id, created_at)
               VALUES ('{thread}', '{project}', 'task', '{task}', '{AT}');
             INSERT INTO workflow_definitions (id, name, created_at) VALUES ('{definition}', 'plan {number}', '{AT}');
             INSERT INTO workflow_versions (id, definition_id, version, content_hash, definition, created_at)
               VALUES ('{version}', '{definition}', 1, '{number:064}', '{{}}', '{AT}');
             INSERT INTO task_plans (id, project_id, task_id, workflow_version_id, parameters, proposed_by_actor_id, state,
                 proposed_at, starts_at, decided_at)
               VALUES ('{plan}', '{project}', '{task}', '{version}', '{{\"steps\":{steps},\"reason\":null,\"end\":null}}', '{act}',
                 '{planned}', '{AT}', {starts}, {decided});",
            task = id("task", number),
            project = id("proj", project),
            thread = id("thr", number),
            definition = id("wdef", number),
            version = id("wver", number),
            plan = id("plan", number),
            act = person(),
        ));
    }

    /// The runtime on it, with the computer offline: what starts waits for its place, and no agent is run.
    fn open(&self) -> Window {
        let mut app = start(self.profile.path());
        app.post(0, json!({ "type": "online", "online": false }));
        app.ready();
        Window::open(app)
    }

    /// The runtime on it, offline yet, with an OpenCode that never answers: a lead starts for ever. The first won't end as it
    /// is asked to.
    fn open_on_an_agent_that_hangs(&self) -> Window {
        let bin = self.root.join("bin");
        std::fs::create_dir(&bin).unwrap();
        let script = format!(
            "#!/bin/sh\n[ \"$1\" = acp ] || exit 1\ncd '{}'\nif mkdir first; then trap '' TERM HUP INT; else mkdir second; fi
while true; do sleep 1; done\n",
            self.root.display()
        );
        std::fs::write(bin.join("opencode"), script).unwrap();
        let runs = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(bin.join("opencode"), runs).unwrap();
        let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
        let mut app = start_with(self.profile.path(), &[("PATH", &path)]);
        app.post(0, json!({ "type": "online", "online": false }));
        app.ready();
        Window::open(app)
    }

    /// How a task's first step stands, and what it is held for.
    fn step(&self, task: &str) -> (String, Option<String>) {
        let read = "SELECT a.state, a.hold_reason FROM node_attempts a JOIN nodes n ON n.id = a.node_id
          JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id WHERE r.task_id = ?1";
        let row = |row: &rusqlite::Row<'_>| Ok((row.get(0)?, row.get(1)?));
        store(&self.root).query_row(read, [task], row).unwrap()
    }

    fn stands(&self, number: u32) -> Stands {
        let read = "SELECT p.state, p.starts_at, p.decided_at, (SELECT count(*) FROM runs r WHERE r.plan_id = p.id)
          FROM task_plans p WHERE p.id = ?1";
        let row =
            |row: &rusqlite::Row<'_>| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?));
        store(&self.root)
            .query_row(read, [id("plan", number)], row)
            .unwrap()
    }

    /// How many steps of a task wait for a place.
    fn waits(&self, number: u32) -> i64 {
        let read = "SELECT count(*) FROM node_attempts a JOIN nodes n ON n.id = a.node_id
          JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
          WHERE r.task_id = ?1 AND a.state = 'held' AND a.hold_reason = 'machine_busy'";
        store(&self.root)
            .query_row(read, [id("task", number)], |row| row.get(0))
            .unwrap()
    }
}

fn person() -> String {
    format!("act_{}", "1".repeat(32))
}

fn held() -> Stands {
    ("proposed".to_owned(), None, None, 0)
}

fn starts(window: &mut Window, number: u32) -> Result<Value, Value> {
    window.call("StartPlan", json!({ "planId": id("plan", number) }))
}

#[test]
fn a_plan_whose_run_couldnt_be_made_is_held_and_starts_again_without_a_restart() {
    let project = Project::new();
    project.task(1, 1, "draft", "proposed", None);
    project.sql(
        "CREATE TRIGGER no_run BEFORE INSERT ON runs BEGIN SELECT RAISE(ABORT, 'No run'); END;",
    );
    let mut window = project.open();
    starts(&mut window, 1).unwrap_err();
    assert_eq!(project.stands(1), held());
    assert_eq!(project.waits(1), 0);
    project.sql("DROP TRIGGER no_run;");
    assert_eq!(starts(&mut window, 1), Ok(Value::Null));
    assert_eq!((project.stands(1).3, project.waits(1)), (1, 1));
    // Started twice, it has one run.
    assert_eq!(starts(&mut window, 1), Ok(Value::Null));
    assert_eq!(project.stands(1).3, 1);
    window.stop();
}

#[test]
fn a_plan_with_its_run_made_stays_accepted_though_what_came_after_failed() {
    let project = Project::new();
    project.task(1, 1, "draft", "proposed", None);
    // Its card, which says it waits once its run is written.
    project.sql(&format!(
        "INSERT INTO threads (id, project_id, kind, owner_actor_id, created_at)
           VALUES ('{thread}', '{project}', 'coordinator', '{act}', '{AT}');
         INSERT INTO thread_items (id, project_id, thread_id, sequence, kind, content, created_at, subject_id)
           VALUES ('{item}', '{project}', '{thread}', 1, 'task', '{{\"taskId\":\"{task}\"}}', '{AT}', '{task}');
         CREATE TRIGGER no_card BEFORE UPDATE ON thread_items WHEN EXISTS (SELECT 1 FROM runs)
           BEGIN SELECT RAISE(ABORT, 'No card'); END;",
        thread = id("thr", 9),
        project = id("proj", 1),
        act = person(),
        item = id("item", 1),
        task = id("task", 1),
    ));
    let mut window = project.open();
    starts(&mut window, 1).unwrap_err();
    let (state, _, _, runs) = project.stands(1);
    assert_eq!((state.as_str(), runs), ("accepted", 1));
    window.stop();
}

#[test]
fn only_an_open_tasks_plan_without_a_run_is_held_as_the_next_launch_starts() {
    let project = Project::new();
    project.project(2, Some(AT));
    project.task(1, 1, "draft", "accepted", None);
    project.task(2, 1, "done", "accepted", None);
    project.task(3, 1, "abandoned", "accepted", None);
    project.task(4, 2, "draft", "accepted", None);
    // A review is led in its thread, and never has a run.
    project.task(5, 1, "draft", "accepted", None);
    project.sql(&format!(
        "UPDATE task_plans SET parameters = json_set(parameters, '$.reads', json('true')) WHERE id = '{}';",
        id("plan", 5)
    ));
    let mut window = project.open();
    assert_eq!(project.stands(1), held());
    for number in 2..=5 {
        let accepted = ("accepted".to_owned(), None, Some(AT.to_owned()), 0);
        assert_eq!(project.stands(number), accepted, "{number}");
    }
    assert_eq!(starts(&mut window, 1), Ok(Value::Null));
    assert_eq!(project.stands(1).3, 1);
    window.stop();
}

#[test]
fn the_countdown_starts_the_plans_after_one_that_cant_start_which_waits_before_it_is_tried_again() {
    let project = Project::new();
    project.task(1, 1, "draft", "proposed", None);
    project.task(2, 1, "draft", "proposed", None);
    let mut window = project.open();
    // Both are due while Althar runs, and the store won't change the first.
    project.sql(&format!(
        "UPDATE task_plans SET starts_at = '{AT}';
         CREATE TRIGGER stuck_plan BEFORE UPDATE ON task_plans WHEN OLD.id = '{}'
           BEGIN SELECT RAISE(ABORT, 'The plan is stuck'); END;",
        id("plan", 1)
    ));
    // Any plan that changes wakes it.
    project.task(3, 1, "draft", "proposed", None);
    let hold = json!({ "planId": id("plan", 3) });
    window.call("HoldPlan", hold.clone()).unwrap();
    until("started the next", || {
        (project.stands(2).3 == 1).then_some(())
    });
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert_eq!(
        project.stands(1),
        ("proposed".to_owned(), Some(AT.to_owned()), None, 0)
    );
    // Tried once, and not again at once: it waits, though it is woken.
    window.call("HoldPlan", hold).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    window.call("GetHome", json!({})).unwrap();
    let crashes: Vec<&Value> = (window.told.iter())
        .filter(|said| said["type"] == "crash")
        .map(|said| &said["crash"]["where"])
        .collect();
    assert_eq!(crashes, [&json!("Plans.start")]);
    window.stop();
}

#[test]
fn quitting_leaves_what_starts_and_what_waits_as_they_stand() {
    let project = Project::new();
    let repo = project.root.join("repo");
    std::fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "Start"]);
    let mut window = project.open_on_an_agent_that_hangs();
    let grant = window.call("GrantWorkspaceFolder", json!({ "path": repo }));
    let grant = grant.unwrap()["grant"].clone();
    let opened = window.call("OpenProject", json!({ "grant": grant }));
    let opened = opened.unwrap()["id"].clone();
    window
        .call("SetAgentsAtOnce", json!({ "count": 2 }))
        .unwrap();
    let steps =
        json!([{ "key": "implement", "agentId": "opencode", "model": null, "skipped": false }]);
    let task = |title: &str| json!({ "projectId": opened, "title": title, "steps": steps.clone() });
    // All wait for a place, and two have the ones there are as Althar is online. One ends well before the other as it quits.
    let tasks = ["Round the amounts", "Sort the entries", "Name the columns"].map(|title| {
        let started = window.call("StartTask", task(title)).unwrap();
        started["id"].as_str().unwrap().to_owned()
    });
    window.post(json!({ "type": "online", "online": true }));
    let second = project.root.join("second");
    until("started two leads", || second.exists().then_some(()));
    window.stop();
    let waits = ("held".to_owned(), Some("machine_busy".to_owned()));
    let stands = tasks.map(|task| project.step(&task));
    let starting = ("admitted".to_owned(), None);
    assert_eq!(stands, [starting.clone(), starting, waits]);
    let asked: i64 = store(&project.root)
        .query_row("SELECT count(*) FROM attention_requests", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(asked, 0);
}

fn git(folder: &Path, args: &[&str]) {
    let named = ["-c", "user.name=Test", "-c", "user.email=test@althar.test"];
    let done = Command::new("git")
        .args(named.iter().chain(args))
        .current_dir(folder)
        .output()
        .unwrap();
    assert!(done.status.success(), "{args:?}: {done:?}");
}

#[test]
fn a_plan_that_starts_while_git_is_asked_for_its_branch_is_changed_whole_its_run_with_it() {
    let project = Project::new();
    project.task(1, 1, "draft", "proposed", None);
    let (repo, remote) = (project.root.join("repo"), project.root.join("remote"));
    std::fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "Start"]);
    git(&repo, &["branch", "release"]);
    let to = remote.to_str().unwrap();
    git(&project.root, &["clone", "-q", "--bare", "repo", "remote"]);
    git(&repo, &["remote", "add", "origin", to]);
    git(&repo, &["fetch", "-q", "origin"]);
    // The remote answers only once it is let.
    let (asked, answers) = (project.root.join("asked"), project.root.join("answers"));
    let slow = format!(
        "#!/bin/sh\ntouch '{}'\nwhile [ ! -e '{}' ]; do sleep 0.05; done\nexec git-upload-pack \"$@\"\n",
        asked.display(),
        answers.display()
    );
    std::fs::write(project.root.join("slow.sh"), slow).unwrap();
    let slow = format!("sh '{}'", project.root.join("slow.sh").display());
    git(&repo, &["config", "remote.origin.uploadpack", &slow]);
    project.sql(&format!(
        "INSERT INTO repository_bindings (id, project_id, slug, role, display_name, default_base_ref, created_at)
           VALUES ('{binding}', '{project}', 'repo', 'primary', 'The repo', 'main', '{AT}');
         INSERT INTO repository_locations (id, project_id, binding_id, device_id, kind, path, state, created_at)
           SELECT '{location}', '{project}', '{binding}', id, 'existing', '{path}', 'ready', '{AT}' FROM devices;
         INSERT INTO folders (id, project_id, task_id, binding_id, device_id, path, branch, base_ref, access, trust, state,
             branched_at, created_at)
           SELECT '{folder}', '{project}', '{task}', '{binding}', id, '{path}', 'althar/task-1', 'main', 'write', 'full', 'ready',
             '{AT}', '{AT}' FROM devices;",
        binding = id("repo", 1),
        project = id("proj", 1),
        location = id("loc", 1),
        folder = id("ws", 1),
        task = id("task", 1),
        path = repo.display(),
    ));
    let mut window = project.open();
    let steps =
        json!([{ "key": "implement", "agentId": "claude-code", "model": null, "skipped": false }]);
    let change =
        json!({ "planId": id("plan", 1), "steps": steps, "end": "ready", "toward": "release" });
    let changing = window.ask("ChangePlan", change);
    until("asked the remote", || asked.exists().then_some(()));
    assert_eq!(starts(&mut window, 1), Ok(Value::Null));
    assert_eq!(project.waits(1), 1);
    std::fs::write(&answers, "").unwrap();
    assert_eq!(window.answer(&changing), Ok(Value::Null));
    let kept = "SELECT p.parameters, r.parameters, f.toward FROM task_plans p JOIN runs r ON r.plan_id = p.id
      JOIN folders f ON f.task_id = p.task_id";
    let (plan, run, toward): (String, String, String) = store(&project.root)
        .query_row(kept, [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap();
    assert_eq!((toward.as_str(), &plan), ("release", &run));
    let plan: Value = serde_json::from_str(&plan).unwrap();
    assert_eq!(
        (&plan["steps"][0]["agentId"], &plan["end"]),
        (&json!("claude-code"), &json!("ready"))
    );
    window.stop();
}
