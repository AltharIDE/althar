//! What the person runs, in a run or a terminal, and what is left of it: nothing it started outlives it, however it ends, or
//! the runtime does.

#![cfg(unix)]

mod support;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};
use support::{Window, profile, start, store, until};
use tempfile::TempDir;

const AT: &str = "2026-11-01T10:00:00.000Z";

fn ones(kind: &str) -> String {
    format!("{kind}_{}", "1".repeat(32))
}

/// A project whose repository runs `serve.sh`, on a profile of its own.
struct Project {
    profile: TempDir,
    root: PathBuf,
}

impl Project {
    fn running(script: &str) -> Self {
        let profile = profile();
        let root = std::fs::canonicalize(profile.path()).unwrap();
        let repo = root.join("repo");
        std::fs::create_dir(&repo).unwrap();
        std::fs::write(repo.join("Procfile"), "web: sh serve.sh\n").unwrap();
        // Where it says which processes it is, outside the copy it runs in.
        let script = format!("said={}\n{script}", root.display());
        std::fs::write(repo.join("serve.sh"), script).unwrap();
        let git = |args: &[&str]| {
            let named = ["-c", "user.name=Test", "-c", "user.email=test@althar.test"];
            let mut git = Command::new("git");
            let ended = git.args(named.iter().chain(args)).current_dir(&repo);
            assert!(ended.status().unwrap().success(), "git {args:?}");
        };
        git(&["init", "-q", "-b", "main"]);
        git(&["add", "."]);
        git(&["commit", "-q", "-m", "Start"]);
        let rows = format!(
            "INSERT INTO projects (id, slug, name, created_by_actor_id, created_at) VALUES ('{project}', 'checkout', 'Checkout', '{act}', '{AT}');
             INSERT INTO repository_bindings (id, project_id, slug, role, display_name, created_at) VALUES ('{binding}', '{project}', 'repo', 'primary', 'The repo', '{AT}');
             INSERT INTO repository_locations (id, project_id, binding_id, device_id, kind, path, state, created_at)
               VALUES ('{location}', '{project}', '{binding}', '{device}', 'existing', '{repo}', 'ready', '{AT}');
             INSERT INTO runnables (id, project_id, binding_id, name, command, position, kept_by_actor_id, created_at)
               VALUES ('{runnable}', '{project}', '{binding}', NULL, NULL, 0, '{act}', '{AT}');
             INSERT INTO threads (id, project_id, kind, owner_actor_id, created_at) VALUES ('{thread}', '{project}', 'coordinator', '{act}', '{AT}');",
            thread = ones("thr"),
            project = ones("proj"),
            act = ones("act"),
            binding = ones("repo"),
            location = ones("loc"),
            device = ones("dev"),
            runnable = ones("rnbl"),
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

    /// The process it said it is, once it has.
    fn pid(&self, name: &str) -> u32 {
        let path = self.root.join(name);
        until("said which process it is", || {
            std::fs::read_to_string(&path).ok()?.trim().parse().ok()
        })
    }

    /// How the card of the run it was asked for in its thread says it ended.
    fn card(&self) -> Value {
        let store = store(&self.root);
        let kept: String = store
            .query_row(
                "SELECT content FROM thread_items WHERE kind = 'run'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        serde_json::from_str::<Value>(&kept).unwrap()["ended"].clone()
    }

    fn copy(&self) -> PathBuf {
        self.root.join("worktrees/checkout/.run/repo")
    }

    /// How each process it ran stands.
    fn states(&self) -> Vec<String> {
        let store = store(&self.root);
        let mut asked = store
            .prepare("SELECT state FROM processes WHERE purpose = 'run' ORDER BY launched_at, id")
            .unwrap();
        let states = asked.query_map([], |row| row.get(0)).unwrap();
        states.collect::<Result<_, _>>().unwrap()
    }
}

fn asked() -> Value {
    json!({ "projectId": ones("proj"), "taskId": null, "threadId": null })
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

fn gone(pid: u32) {
    until("gone", || (!runs(pid)).then_some(()));
}

/// A server that starts another of its own, neither of which ends when it is only asked to.
const STUBBORN: &str = "trap '' TERM HUP INT
(trap '' TERM HUP INT; while true; do sleep 1; done) &
echo $! > $said/child
echo $$ > $said/own
echo 'on http://localhost:4123/'
while true; do sleep 1; done
";

#[test]
fn a_run_goes_with_a_runtime_that_is_killed_and_nothing_of_the_persons_does() {
    let project = Project::running(STUBBORN);
    let mut window = project.open();
    let mut in_thread = asked();
    in_thread["threadId"] = ones("thr").into();
    window.call("RunProject", in_thread).unwrap();
    let (own, child) = (project.pid("own"), project.pid("child"));
    // The same command, the person's own, in the same folder.
    let mut theirs = Command::new("sh")
        .args(["-c", "while true; do sleep 1; done"])
        .current_dir(project.copy())
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    assert!(runs(own) && runs(child));
    assert_eq!(project.card(), Value::Null);
    window.crash();
    gone(own);
    gone(child);
    assert!(runs(theirs.id()));
    // The next runtime settles what that one left, and stops nothing.
    let mut window = project.open();
    let listed = window.call("ListLaunches", json!({ "projectId": ones("proj") }));
    assert_eq!(listed, Ok(json!([])));
    assert_eq!(project.states(), ["unknown"]);
    let ended = project.card();
    assert_eq!(
        (&ended["stopped"], &ended["code"]),
        (&true.into(), &Value::Null)
    );
    assert!(runs(theirs.id()));
    // It runs again, in the copy that one left.
    window.call("RunProject", asked()).unwrap();
    until("run again", || (project.states().len() == 2).then_some(()));
    window.stop();
    assert!(runs(theirs.id()));
    theirs.kill().unwrap();
    theirs.wait().unwrap();
}

#[test]
fn a_run_goes_whole_as_it_is_stopped_and_as_the_runtime_stops() {
    let project = Project::running(STUBBORN);
    let mut window = project.open();
    let run = window.call("RunProject", asked()).unwrap();
    let (own, child) = (project.pid("own"), project.pid("child"));
    // Answered once nothing of it runs, and not before.
    window
        .call("StopLaunch", json!({ "id": run["id"] }))
        .unwrap();
    assert!(!runs(own) && !runs(child));
    assert_eq!(project.states(), ["killed"]);

    std::fs::remove_file(project.root.join("own")).unwrap();
    std::fs::remove_file(project.root.join("child")).unwrap();
    window.call("RunProject", asked()).unwrap();
    let (own, child) = (project.pid("own"), project.pid("child"));
    window.stop();
    assert!(!runs(own) && !runs(child));
}

#[test]
fn what_a_run_leaves_behind_as_it_ends_goes_with_it() {
    let project = Project::running(
        "(trap '' TERM; while true; do sleep 1; done) > /dev/null 2>&1 &
echo $! > $said/child
echo 'Error: no amounts'
exit 3
",
    );
    let mut window = project.open();
    let run = window.call("RunProject", asked()).unwrap();
    let child = project.pid("child");
    let ended = until("ended", || {
        let listed = window.call("ListLaunches", json!({ "projectId": ones("proj") }));
        let ended = listed.unwrap()[0]["ended"].clone();
        (!ended.is_null()).then_some(ended)
    });
    assert_eq!(ended["code"], 3);
    assert!(!runs(child));
    assert_eq!(project.states(), ["exited"]);
    let said = window.call("ReadLaunchOutput", json!({ "id": run["id"] }));
    assert_eq!(said.unwrap()["text"], "Error: no amounts\n");
    window.stop();
}

#[test]
fn each_screen_hears_that_a_run_that_ended_goes_as_another_is_asked_for() {
    let project = Project::running("echo 'Error: no amounts'\nexit 3\n");
    let mut window = project.open();
    window.ask("WatchLive", json!({}));
    window.call("RunProject", asked()).unwrap();
    // The last it heard of what runs.
    let last = |window: &mut Window| {
        window.call("ListLaunches", asked()).unwrap();
        let said = window.heard.iter().rfind(|one| one["_tag"] == "Launches");
        said.map(|one| one["launches"].clone())
    };
    until("heard that it ended", || {
        let ended = last(&mut window)?[0]["ended"]["code"] == 3;
        ended.then_some(())
    });
    // The next can't start: the default branch, which it runs, says nothing of how, though the person's checkout does.
    let git = |args: &[&str]| {
        let named = ["-c", "user.name=Test", "-c", "user.email=test@althar.test"];
        let mut git = Command::new("git");
        let ended = git.args(named.iter().chain(args));
        let ended = ended.current_dir(project.root.join("repo")).status();
        assert!(ended.unwrap().success(), "git {args:?}");
    };
    git(&["rm", "-q", "--cached", "Procfile"]);
    git(&["commit", "-q", "-m", "Nothing to run"]);
    window.call("RunProject", asked()).unwrap_err();
    until("heard that it is gone", || {
        (last(&mut window) == Some(json!([]))).then_some(())
    });
    window.stop();
}

#[test]
fn a_run_asked_for_twice_at_once_starts_once() {
    let project = Project::running("echo $$ >> $said/own\nexec sleep 600\n");
    let mut window = project.open();
    let all: Vec<String> = (0..4).map(|_| window.ask("RunProject", asked())).collect();
    let ids: Vec<Value> = (all.iter())
        .map(|id| window.answer(id).unwrap()["id"].clone())
        .collect();
    assert!(ids.iter().all(|id| *id == ids[0]), "{ids:?}");
    project.pid("own");
    assert_eq!(project.states(), ["running"]);
    window.stop();
}

#[test]
fn a_run_asked_for_while_the_last_is_stopping_starts_once_that_is_over() {
    // It takes a while to go, as a server that finishes what it is at.
    let project = Project::running(
        "trap 'sleep 1; exit 0' TERM
echo $$ > $said/own
while true; do sleep 0.1; done
",
    );
    let mut window = project.open();
    let first = window.call("RunProject", asked()).unwrap();
    let own = project.pid("own");
    let stopping = window.ask("StopLaunch", json!({ "id": first["id"] }));
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(runs(own));
    let second = window.call("RunProject", asked()).unwrap();
    assert_ne!(second["id"], first["id"]);
    assert!(!runs(own));
    window.answer(&stopping).unwrap();
    let listed = window.call("ListLaunches", json!({ "projectId": ones("proj") }));
    let listed = listed.unwrap();
    assert_eq!(listed.as_array().unwrap().len(), 1, "{listed}");
    assert_eq!(
        (&listed[0]["id"], &listed[0]["ended"]),
        (&second["id"], &Value::Null)
    );
    window.stop();
}

#[test]
fn a_pull_request_asked_for_at_once_by_its_number_and_with_a_hash_runs_once() {
    let project = Project::running("exec sleep 600\n");
    let repo = project.root.join("repo");
    let git = |at: &Path, args: &[&str]| {
        let mut git = Command::new("git");
        let ended = git.args(args).current_dir(at).status();
        assert!(ended.unwrap().success(), "git {args:?}");
    };
    git(&project.root, &["clone", "-q", "--bare", "repo", "origin"]);
    git(
        &project.root.join("origin"),
        &["update-ref", "refs/pull/7/head", "main"],
    );
    let origin = project.root.join("origin");
    git(
        &repo,
        &["remote", "add", "origin", origin.to_str().unwrap()],
    );
    let mut window = project.open();
    let of = |which: &str| {
        let mut asked = asked();
        asked["pullRequest"] = which.into();
        asked
    };
    let all = ["7", "#7", "7"].map(|which| window.ask("RunProject", of(which)));
    let ids = all.map(|id| window.answer(&id).unwrap()["id"].clone());
    assert!(ids.iter().all(|id| *id == ids[0]), "{ids:?}");
    assert_eq!(project.states(), ["running"]);
    let copies = project.root.join("worktrees/checkout/.runs");
    assert_eq!(std::fs::read_dir(copies).unwrap().count(), 1);
    window.stop();
}

#[test]
fn a_run_whose_folder_is_deleted_is_stopped() {
    let project = Project::running("echo $$ > $said/own\nexec sleep 600\n");
    let mut window = project.open();
    window.call("RunProject", asked()).unwrap();
    let own = project.pid("own");
    std::fs::remove_dir_all(project.copy()).unwrap();
    gone(own);
    until("off the list", || {
        let listed = window.call("ListLaunches", json!({ "projectId": ones("proj") }));
        (listed == Ok(json!([]))).then_some(())
    });
    assert_eq!(project.states(), ["killed"]);
    window.stop();
}

/// How much memory a process holds, in kilobytes.
fn held(pid: u32) -> u64 {
    let said = Command::new("ps")
        .args(["-o", "rss=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    let said = String::from_utf8(said.stdout).unwrap();
    said.trim().parse().unwrap()
}

/// However much a run prints, on either of its outputs, its end alone is kept, and it never waits to be read.
#[test]
fn a_run_that_prints_without_end_is_held_in_little() {
    const MEGABYTES: usize = 100;
    let project = Project::running(&format!(
        "until [ -e $said/go ]; do sleep 0.1; done
head -c {bytes} /dev/zero | tr '\\0' 'x'
head -c {bytes} /dev/zero | tr '\\0' 'y' >&2
echo >&2
echo 'all said' >&2
exec sleep 600
",
        bytes = MEGABYTES * 1_000_000,
    ));
    let mut window = project.open();
    let run = window.call("RunProject", asked()).unwrap();
    let before = held(window.pid());
    std::fs::write(project.root.join("go"), "").unwrap();
    let mut most = 0;
    let said = until("said all", || {
        most = most.max(held(window.pid()));
        let said = window.call("ReadLaunchOutput", json!({ "id": run["id"] }));
        let said = said.unwrap()["text"].as_str().unwrap().to_owned();
        said.ends_with("all said\n").then_some(said)
    });
    assert!(said.len() <= 16_384);
    let grown = most.saturating_sub(before);
    assert!(grown < 40_000, "it held {grown} KB more");
    window.stop();
}

#[test]
fn a_link_at_the_copies_name_is_never_followed() {
    let project = Project::running("exec sleep 600\n");
    // A crash's copies of branches go as the next runtime starts; what a link at their name leads to is the person's.
    let theirs = project.root.join("theirs");
    std::fs::create_dir(&theirs).unwrap();
    std::fs::write(theirs.join("work.txt"), "work\n").unwrap();
    let (real, linked) = (
        project.root.join("worktrees/checkout"),
        project.root.join("worktrees/linked"),
    );
    std::fs::create_dir_all(real.join(".runs/proc_1")).unwrap();
    std::fs::create_dir_all(&linked).unwrap();
    std::os::unix::fs::symlink(&theirs, linked.join(".runs")).unwrap();
    let window = project.open();
    until("removed", || {
        let left = |folder: &Path| std::fs::read_dir(folder).unwrap().count();
        (left(&real) == 0).then_some(())
    });
    window.stop();
    assert!(theirs.join("work.txt").exists());
    assert!(linked.join(".runs").exists());
}

/// Opens a terminal, and in it starts what goes on: its shell's process, and that of what runs in front of it.
fn busy_terminal(project: &Project, window: &mut Window) -> (u32, u32) {
    for name in ["own", "child"] {
        let _ = std::fs::remove_file(project.root.join(name));
    }
    let id = "term_first0001";
    let mut asked = json!({ "id": id, "projectId": ones("proj"), "cols": 80, "rows": 24 });
    asked["taskId"] = Value::Null;
    let opened = window.call("OpenTerminal", asked).unwrap();
    assert_eq!(opened["exited"], Value::Null);
    let said = project.root.display();
    let line = format!("echo $$ > {said}/own; sh -c 'echo $$ > {said}/child; exec sleep 600'\r");
    window
        .call("WriteTerminal", json!({ "id": id, "data": line }))
        .unwrap();
    (project.pid("own"), project.pid("child"))
}

#[test]
fn a_terminal_goes_whole_with_the_runtime_killed_or_stopped() {
    let project = Project::running("exec sleep 600\n");
    let mut window = project.open();
    let (own, child) = busy_terminal(&project, &mut window);
    assert!(own != child && runs(own) && runs(child));
    window.crash();
    gone(own);
    gone(child);
    let mut window = project.open();
    let listed = window.call("ListTerminals", json!({ "projectId": ones("proj") }));
    assert_eq!(listed, Ok(json!([])));
    let (own, child) = busy_terminal(&project, &mut window);
    window.stop();
    gone(own);
    gone(child);
}

#[test]
fn each_screen_hears_of_the_terminals_as_they_open_and_close() {
    let project = Project::running("exec sleep 600\n");
    let mut window = project.open();
    window.ask("WatchLive", json!({}));
    busy_terminal(&project, &mut window);
    let last = |window: &mut Window| {
        window.call("ListLaunches", asked()).unwrap();
        let said = window.heard.iter().rfind(|one| one["_tag"] == "Terminals");
        said.map(|one| one["terminals"].clone())
    };
    until("heard what runs in it", || {
        let all = last(&mut window)?;
        (all[0]["title"] == "sleep" && all[0]["busy"] == true).then_some(())
    });
    window
        .call("CloseTerminal", json!({ "id": "term_first0001" }))
        .unwrap();
    until("heard that it is gone", || {
        (last(&mut window) == Some(json!([]))).then_some(())
    });
    window.stop();
}

/// Someone else's pull request, reviewed by a task whose copy of it the person trusted, with a server of the task's running.
fn trusts(project: &Project) {
    let snapshot = json!({
        "repository": ["kestrel", "api"], "number": 9, "url": "https://github.test/kestrel/api/pull/9", "title": "Round up",
        "author": "sam", "member": false, "fork": ["sam", "api"], "outside": true, "head": "9".repeat(40), "base": "main",
        "baseCommit": "8".repeat(40), "additions": 1, "deletions": 0, "changedFiles": 1,
        "words": { "noun": "pull request", "short": "PR", "prefix": "#" },
    });
    let folder = "INSERT INTO folders (id, project_id, task_id, binding_id, device_id, access, path, base_ref, branch, reviewing, trust, state, created_at)";
    let rows = format!(
        "INSERT INTO tasks (id, project_id, title, slug, state, created_by_actor_id, created_at)
           VALUES ('{task}', '{proj}', 'Review it', 'review-it', 'open', '{act}', '{AT}');
         INSERT INTO threads (id, project_id, kind, task_id, created_at) VALUES ('thr_{twos}', '{proj}', 'task', '{task}', '{AT}');
         INSERT INTO connections (id, device_id, product, web_url, api_url, account_id, account_login, auth, credential_ref, state, created_at, updated_at)
           VALUES ('{conn}', '{dev}', 'github', 'https://github.test', 'https://github.test/api', '5', 'you', 'token', 'gone', 'reauth_required', '{AT}', '{AT}');
         INSERT INTO external_links (id, project_id, task_id, connection_id, product, kind, external_id, ref, key, url, snapshot, created_at, updated_at)
           VALUES ('{link}', '{proj}', '{task}', '{conn}', 'github', 'review', '9', 'kestrel/api#9', '#9', 'https://github.test/kestrel/api/pull/9',
             '{snapshot}', '{AT}', '{AT}');
         {folder} VALUES ('{copy}', '{proj}', '{task}', '{repo}', '{dev}', 'read', '{at}', 'main', 'round-up', 'the pull request', 'full', 'ready', '{AT}');
         {folder} VALUES ('ws_{twos}', '{proj}', '{task}', '{repo}', '{dev}', 'write', '{at}', 'main', 'main', NULL, NULL, 'ready', '{AT}');",
        task = ones("task"),
        proj = ones("proj"),
        act = ones("act"),
        dev = ones("dev"),
        repo = ones("repo"),
        conn = ones("conn"),
        link = ones("xlink"),
        copy = ones("ws"),
        twos = "2".repeat(32),
        at = project.root.join("repo").display(),
    );
    store(&project.root).execute_batch(&rows).unwrap();
}

#[test]
fn a_reviewed_pull_request_the_person_stops_running_leaves_nothing_of_it_and_is_read_only_again() {
    let project = Project::running(STUBBORN);
    trusts(&project);
    let mut window = project.open();
    let run = json!({ "projectId": ones("proj"), "taskId": ones("task"), "threadId": null });
    window.call("RunProject", run).unwrap();
    let (own, child) = (project.pid("own"), project.pid("child"));
    let said = window.call("StopRunning", json!({ "taskId": ones("task") }));
    let words = "Stopped running PR #9: its copy is read only again, and its lead reads it only.";
    assert_eq!(said, Ok(words.into()));
    assert!(!runs(own) && !runs(child));
    let kept = store(&project.root);
    let one = |sql: &str| kept.query_row(sql, [], |row| row.get::<_, Option<String>>(0));
    let trust = one("SELECT trust FROM folders WHERE access = 'read'");
    assert_eq!(trust, Ok(None));
    let copy = one(&format!(
        "SELECT aggregate_type FROM change_log WHERE aggregate_id = '{}'",
        ones("ws")
    ));
    assert_eq!(copy, Ok(Some("folder".to_owned())));
    let told =
        one("SELECT json_extract(content, '$.title') FROM thread_items WHERE kind = 'notice'");
    assert_eq!(told, Ok(Some(words.to_owned())));
    // Pressed again, there is nothing of it to stop.
    let again = window.call("StopRunning", json!({ "taskId": ones("task") }));
    assert_eq!(
        again,
        Ok("PR #9 doesn’t run: its lead reads it only.".into())
    );
    window.stop();
}
