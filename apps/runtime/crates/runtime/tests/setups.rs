//! What a task's folder leaves to the runtime: a setup cut short with it, and what the task's lead kept to run once the
//! folder went.

#![cfg(unix)]

mod support;

use std::path::PathBuf;
use std::process::Command;

use serde_json::{Value, json};
use support::{Window, profile, start, store, until};
use tempfile::TempDir;

const AT: &str = "2026-11-01T10:00:00.000Z";

fn ones(kind: &str) -> String {
    format!("{kind}_{}", "1".repeat(32))
}

fn twos(kind: &str) -> String {
    format!("{kind}_{}", "2".repeat(32))
}

/// A project of one repository, and a task with a worktree of it.
struct Shop {
    profile: TempDir,
    root: PathBuf,
}

impl Shop {
    fn new() -> Self {
        let profile = profile();
        let root = std::fs::canonicalize(profile.path()).unwrap();
        let (repo, tree) = (root.join("repo"), root.join("worktrees/shop/pay/repo"));
        std::fs::create_dir(&repo).unwrap();
        std::fs::write(repo.join("serve.sh"), "exec sleep 600\n").unwrap();
        let git = |args: &[&str]| {
            let named = ["-c", "user.name=Test", "-c", "user.email=test@althar.test"];
            let mut git = Command::new("git");
            let ended = git.args(named.iter().chain(args)).current_dir(&repo);
            assert!(ended.status().unwrap().success(), "git {args:?}");
        };
        git(&["init", "-q", "-b", "main"]);
        git(&["add", "."]);
        git(&["commit", "-q", "-m", "Start"]);
        let at = tree.to_str().unwrap();
        git(&["worktree", "add", "-q", "-b", "althar/pay", at]);
        let rows = format!(
            "INSERT INTO projects (id, slug, name, created_by_actor_id, created_at) VALUES ('{project}', 'shop', 'Shop', '{act}', '{AT}');
             INSERT INTO repository_bindings (id, project_id, slug, role, display_name, default_base_ref, created_at)
               VALUES ('{binding}', '{project}', 'repo', 'primary', 'The repo', 'main', '{AT}');
             INSERT INTO repository_locations (id, project_id, binding_id, device_id, kind, path, state, created_at)
               VALUES ('{location}', '{project}', '{binding}', '{device}', 'existing', '{repo}', 'ready', '{AT}');
             INSERT INTO tasks (id, project_id, slug, title, state, created_by_actor_id, created_at)
               VALUES ('{task}', '{project}', 'pay', 'Pay', 'open', '{act}', '{AT}');
             INSERT INTO threads (id, project_id, kind, owner_actor_id, created_at) VALUES ('{coordinator}', '{project}', 'coordinator', '{act}', '{AT}');
             INSERT INTO threads (id, project_id, task_id, kind, created_at)
               VALUES ('{thread}', '{project}', '{task}', 'task', '{AT}');
             INSERT INTO folders (id, project_id, task_id, binding_id, device_id, path, branch, base_ref, access, trust, state, branched_at, created_at)
               VALUES ('{folder}', '{project}', '{task}', '{binding}', '{device}', '{at}', 'althar/pay', 'main', 'write', 'full', 'ready', '{AT}', '{AT}');",
            project = ones("proj"),
            act = ones("act"),
            binding = ones("repo"),
            location = ones("loc"),
            device = ones("dev"),
            task = ones("task"),
            coordinator = ones("thr"),
            thread = twos("thr"),
            folder = ones("ws"),
            repo = repo.display(),
        );
        store(&root).execute_batch(&rows).unwrap();
        Self { profile, root }
    }

    fn open(&self) -> Window {
        let mut app = start(self.profile.path());
        app.ready();
        Window::open(app)
    }

    fn all(&self, sql: &str) -> Vec<Value> {
        let store = store(&self.root);
        let mut asked = store.prepare(sql).unwrap();
        let texts = asked.query_map([], |row| row.get::<_, Option<String>>(0));
        let texts = texts.unwrap().map(|text| text.unwrap());
        texts
            .map(|text| text.map_or(Value::Null, Value::from))
            .collect()
    }

    /// How each of its setups' items says it ended.
    fn ended(&self) -> Vec<Value> {
        let kept =
            self.all("SELECT content FROM thread_items WHERE kind = 'setup' ORDER BY sequence");
        let read = |one: Value| serde_json::from_str::<Value>(one.as_str().unwrap()).unwrap();
        kept.into_iter()
            .map(|one| read(one)["ended"].clone())
            .collect()
    }

    fn recorded(&self, commands: &[&str]) {
        let recorded = json!({ "copy": [], "commands": commands, "at": AT, "taskId": null });
        let set = "UPDATE repository_bindings SET recorded_setup = ?1";
        store(&self.root)
            .execute(set, [recorded.to_string()])
            .unwrap();
    }

    fn pid(&self, name: &str) -> u32 {
        let path = self.root.join("worktrees/shop/pay/repo").join(name);
        until("said which process it is", || {
            std::fs::read_to_string(&path).ok()?.trim().parse().ok()
        })
    }
}

/// Whether a process still runs: one that ended and nobody has reaped doesn't.
fn runs(pid: u32) -> bool {
    let said = Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    let state = String::from_utf8(said.stdout).unwrap();
    !matches!(state.trim().chars().next(), None | Some('Z'))
}

/// The group a process is of.
fn group_of(pid: u32) -> String {
    let said = Command::new("ps")
        .args(["-o", "pgid=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    String::from_utf8(said.stdout).unwrap().trim().to_owned()
}

/// Whether anything of a group still runs, as `runs` has it: the `sleep` of a loop outlives, for a moment, the shells the
/// setup names.
fn group_runs(group: &str) -> bool {
    let said = Command::new("ps")
        .args(["-A", "-o", "pgid=,stat="])
        .output()
        .unwrap();
    let all = String::from_utf8(said.stdout).unwrap();
    all.lines().any(|line| {
        let mut said = line.split_whitespace();
        said.next() == Some(group) && !said.next().is_none_or(|state| state.starts_with('Z'))
    })
}

#[test]
fn a_setup_goes_with_a_runtime_that_is_killed_and_runs_again_for_the_next() {
    let shop = Shop::new();
    shop.recorded(&["trap '' TERM HUP INT
(trap '' TERM HUP INT; while true; do sleep 1; done) &
echo $! > child
echo $$ > own
while true; do sleep 1; done"]);
    let run = json!({ "projectId": ones("proj"), "taskId": ones("task"), "threadId": null });
    let mut window = shop.open();
    window.ask("RunProject", run.clone());
    let pids = [shop.pid("own"), shop.pid("child")];
    assert!(pids.into_iter().all(runs));
    let group = group_of(pids[0]);
    assert!(group_runs(&group));
    window.crash();
    // All of it, not only the two it names: what the next launch finds left, it stops, and says so.
    until("gone", || (!group_runs(&group)).then_some(()));
    assert!(!pids.into_iter().any(runs));
    assert_eq!(shop.ended(), [Value::Null]);

    shop.recorded(&["echo done"]);
    let mut window = shop.open();
    assert_eq!(shop.ended()[0]["stopped"], true);
    // A window names its commands by their number: the first is the one the crash cut short.
    window.call("GetHome", json!({})).unwrap();
    // Nothing says how it runs, so it is refused, once its folder is set up.
    window.call("RunProject", run).unwrap_err();
    assert_eq!(shop.ended()[1]["last"], "done");
    let states = shop.all("SELECT state FROM processes WHERE purpose = 'setup' ORDER BY rowid");
    assert_eq!(states, ["unknown", "exited"]);
    window.stop();
}

/// Its branch had them alone: they go with it, but those the default branch has everything of are the project's.
#[test]
fn what_a_task_kept_to_run_goes_with_its_folder_unless_the_default_branch_runs_it() {
    let shop = Shop::new();
    let (project, binding, task) = (ones("proj"), ones("repo"), ones("task"));
    let kept = |at: usize, name: &str, command: &str, binding: &str, by: &str| {
        let id = format!("rnbl_{at:032}");
        format!(
            "INSERT INTO runnables (id, project_id, binding_id, name, command, position, kept_by_actor_id, task_id, created_at)
             VALUES ('{id}', '{project}', '{binding}', '{name}', '{command}', {at}, (SELECT id FROM actors WHERE kind = '{by}' LIMIT 1), '{task}', '{AT}');"
        )
    };
    let away = twos("repo");
    let rows = [
        format!("INSERT INTO repository_bindings (id, project_id, slug, role, display_name, default_base_ref, created_at)
            VALUES ('{away}', '{project}', 'away', 'supporting', 'Away', 'main', '{AT}');
            INSERT INTO repository_locations (id, project_id, binding_id, device_id, kind, path, state, created_at)
            VALUES ('{location}', '{project}', '{away}', '{device}', 'existing', '/nowhere/at/all', 'ready', '{AT}');",
            location = twos("loc"), device = ones("dev")),
        kept(1, "Lab", "sh lab.sh", &binding, "system"),
        kept(2, "Serve", "sh serve.sh", &binding, "system"),
        kept(3, "Port", "python3 -m http.server", &binding, "system"),
        kept(4, "Any", "sh $FILE", &binding, "system"),
        kept(5, "Theirs", "sh lab.sh", &binding, "person"),
        kept(6, "Away", "sh lab.sh", &away, "system"),
    ];
    store(&shop.root).execute_batch(&rows.concat()).unwrap();
    let left = || {
        // The chats' own project has a folder too, which this isn't about.
        let left = format!("SELECT name || CASE WHEN task_id IS NULL THEN '' ELSE ' of its task' END FROM runnables
            WHERE dropped_at IS NULL AND project_id = '{project}' ORDER BY position");
        shop.all(&left)
    };
    // Its folder still there, all of it stays its task's.
    let window = shop.open();
    std::thread::sleep(std::time::Duration::from_millis(500));
    window.stop();
    assert_eq!(left().len(), 6);
    assert!(
        left()
            .iter()
            .all(|one| one.as_str().unwrap().ends_with("its task"))
    );

    store(&shop.root)
        .execute_batch("UPDATE folders SET state = 'cleaned'")
        .unwrap();
    let mut window = shop.open();
    // They wait for the first screen.
    window
        .call("ListLaunches", json!({ "projectId": project }))
        .unwrap();
    let stay = ["Serve", "Any", "Theirs of its task", "Away of its task"];
    until("dropped", || (left() == stay).then_some(()));
    window.stop();
    let said = shop.all("SELECT payload FROM record_events WHERE type = 'project.runnable_dropped' ORDER BY sequence");
    let said = said.iter().map(|one| {
        let one: Value = serde_json::from_str(one.as_str().unwrap()).unwrap();
        (one["name"].as_str().unwrap().to_owned(), one["why"].clone())
    });
    let why = json!("worktree_cleaned");
    let said: Vec<_> = said.collect();
    assert_eq!(
        said,
        [("Lab".to_owned(), why.clone()), ("Port".to_owned(), why)]
    );
}

#[test]
fn a_yes_to_a_setup_a_lead_asked_for_records_it_and_brings_its_files_to_that_leads_folder() {
    let shop = Shop::new();
    std::fs::write(shop.root.join("repo/.env"), "NAME=made-up-for-a-test\n").unwrap();
    let setup = json!({ "The repo": { "copy": [".env"], "commands": ["make"], "teardown": [] } });
    let (before, after) = (
        json!({ "setup": { "The repo": null } }),
        json!({ "setup": setup }),
    );
    let card = json!({
        "changeId": null, "section": "project/running", "title": "Running", "project": "Shop",
        "moves": [{ "key": "setup", "label": "Setup before each task", "before": "", "after": "", "changes": [""], "widens": true }],
        "by": { "kind": "lead", "taskId": ones("task"), "title": "Pay" }, "loosens": true, "words": null, "why": null,
        "state": "asked", "said": null,
    });
    let item =
        "INSERT INTO thread_items (id, project_id, thread_id, sequence, kind, content, created_at)
        VALUES (?1, ?2, ?3, 1, 'setting', ?4, ?5)";
    let change = "INSERT INTO setting_changes (id, project_id, section, change, before, after, by_kind, by_task_id, thread_id,
          item_id, loosens, state, created_at, updated_at)
        VALUES (?1, ?2, 'project/running', ?3, ?4, ?3, 'lead', ?5, ?6, ?7, 1, 'asked', ?8, ?8)";
    let store = store(&shop.root);
    let (project, thread) = (ones("proj"), twos("thr"));
    let values = [&ones("item"), &project, &thread, &card.to_string(), AT];
    store.execute(item, values).unwrap();
    let values = [
        &twos("item"),
        &project,
        &after.to_string(),
        &before.to_string(),
        &ones("task"),
        &thread,
        &ones("item"),
        AT,
    ];
    store.execute(change, values).unwrap();
    drop(store);
    let mut app = shop.open();
    let env = shop.root.join("worktrees/shop/pay/repo/.env");
    assert!(!env.exists());
    let answer = json!({ "itemId": ones("item"), "yes": true });
    app.call("AnswerSettingChange", answer).unwrap();
    assert_eq!(shop.all("SELECT state FROM setting_changes"), ["done"]);
    // A copy is there a moment before what it holds is.
    until("the files came", || {
        std::fs::read_to_string(&env)
            .ok()
            .filter(|brought| brought == "NAME=made-up-for-a-test\n")
    });
    let kept = shop.all("SELECT recorded_setup FROM repository_bindings");
    let kept: Value = serde_json::from_str(kept[0].as_str().unwrap()).unwrap();
    assert_eq!(kept["commands"], json!(["make"]));
    app.stop();
}
