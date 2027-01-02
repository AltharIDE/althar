//! The program as the app runs it: its end of a socket pair on fd 3, the profile in its environment, and the messages of
//! apps/desktop/src/runtime/runtime.ts on the pipe's control channel, in the same words and order.

#![cfg(unix)]

mod support;

use std::io::Read;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use support::{PROGRAM, profile, start};

#[test]
fn serves_until_it_is_told_to_stop() {
    let profile = profile();
    let mut app = start(profile.path());
    app.ready();
    // Asked before a quit and for a report, it says that nothing is at work, and that nothing of its own is kept.
    app.post(0, json!({ "type": "work", "requestId": "w" }));
    assert_eq!(
        app.said(),
        json!({ "type": "work", "requestId": "w", "value": { "leads": 0, "reviews": 0, "runs": 0, "left": 0, "terminals": 0 } })
    );
    app.post(0, json!({ "type": "own-skills", "requestId": "s" }));
    assert_eq!(
        app.said(),
        json!({ "type": "own-skills", "requestId": "s", "value": [] })
    );
    // A window open as it stops holds nothing up.
    app.post(0, json!({ "type": "open-window", "c": 5 }));
    app.post(0, json!({ "type": "shutdown" }));
    let (code, log, errors) = app.ended();
    assert_eq!((code, errors.as_str()), (Some(0), ""));
    let lines: Vec<&str> = log.lines().collect();
    let size = "level=INFO message=\"Startup profile\" projects=";
    assert!(lines.iter().any(|line| line.starts_with(size)), "{log}");
    // Between the first and the last, the store's own stages.
    let own = [lines[0], lines[lines.len() - 2], lines[lines.len() - 1]];
    for (line, begins) in own.iter().zip([
        "level=INFO message=Startup stage=runtime-entry elapsed_ms=",
        "level=INFO message=\"Runtime ready\" version=0.0.0 pid=",
        "level=INFO message=\"Runtime stopping\"",
    ]) {
        assert!(line.starts_with(begins), "{log}");
    }
    let holds = "level=INFO message=\"Startup profile\" projects=";
    let held = lines
        .iter()
        .find(|line| line.starts_with(holds))
        .expect(&log);
    let (_, bytes) = held.split_once(" database_bytes=").expect(&log);
    assert!(bytes.parse::<u64>().unwrap() > 0, "{log}");
}

/// What the app's folder picker hands on: a grant for each folder, one chosen while the store opens too.
#[test]
fn allows_a_folder_the_person_chose() {
    let profile = profile();
    let mut app = start(profile.path());
    let chosen = |request: &str| json!({ "type": "allow-folder", "requestId": request, "path": "/code/kestrel" });
    app.post(0, chosen("early"));
    app.ready();
    let mut allowed = |request: &str| {
        let said = app.said();
        assert_eq!(said["type"], "folder-allowed", "{said}");
        assert_eq!(said["requestId"], request);
        said["grant"].as_str().unwrap().to_owned()
    };
    let early = allowed("early");
    app.post(0, chosen("later"));
    let said = app.said();
    let later = said["grant"].as_str().unwrap();
    assert!(early.starts_with("grant_") && later.starts_with("grant_"));
    assert_ne!(early, later);
}

#[test]
fn stops_as_its_app_goes() {
    let profile = profile();
    let mut app = start(profile.path());
    app.ready();
    app.pipe.shutdown(std::net::Shutdown::Both).unwrap();
    assert_eq!(app.ended().0, Some(0));
    // The profile is let go of: the next runtime has it.
    let mut next = start(profile.path());
    next.ready();
}

#[test]
fn says_the_profile_is_in_use_and_waits_to_be_told_to_stop() {
    let profile = profile();
    let mut first = start(profile.path());
    first.ready();
    let mut second = start(profile.path());
    second.begins();
    assert_eq!(
        second.said(),
        json!({ "type": "profile-in-use", "reason": "Another copy of Althar is using this profile." })
    );
    second.post(0, json!({ "type": "names", "requestId": "n" }));
    assert_eq!(
        second.said(),
        json!({ "type": "names", "requestId": "n", "error": "The store isn’t open." })
    );
    second.post(0, json!({ "type": "shutdown" }));
    assert_eq!(second.ended().0, Some(0));
    first.post(0, json!({ "type": "shutdown" }));
    assert_eq!(first.ended().0, Some(0));
}

#[test]
fn says_a_store_is_newer_than_it_knows() {
    let profile = profile();
    let opened_by = profile.path().join("opened-by.json");
    std::fs::write(opened_by, "{\"version\":\"9.1.0\"}\n").unwrap();
    let database = profile.path().join("althar.sqlite");
    rusqlite::Connection::open(database)
        .unwrap()
        .execute(
            "INSERT INTO schema_migrations (migration_id, name) VALUES (9999, 'later')",
            [],
        )
        .unwrap();
    let mut app = start(profile.path());
    app.begins();
    let said = app.said();
    assert_eq!(said["type"], "store-failed");
    assert_eq!(said["stopped"], "newer");
    assert_eq!(said["backup"], Value::Null);
    assert_eq!(said["version"], "9.1.0");
    let reason = said["reason"].as_str().unwrap();
    let begins = "The store is at migration 9999, and this Althar knows ";
    assert!(reason.starts_with(begins), "{reason}");
}

/// A new person's first start: their profile's folder isn't there yet. What it makes is there at the next.
#[test]
fn makes_a_profile_where_nothing_opened_one() {
    let folder = tempfile::tempdir().unwrap();
    let profile = folder.path().join("Althar");
    let kept = || {
        let store = support::store(&profile);
        let id = |of: &str| -> String { store.query_row(of, [], |row| row.get(0)).unwrap() };
        [
            id("SELECT id FROM runtime_workspaces"),
            id("SELECT device_id FROM runtime_workspaces"),
            id("SELECT person_id FROM runtime_workspaces"),
            id("SELECT id FROM projects WHERE kind = 'computer'"),
        ]
    };
    let mut starts = Vec::new();
    for _ in 0..2 {
        let mut app = start(&profile);
        app.ready();
        app.post(0, json!({ "type": "shutdown" }));
        assert_eq!(app.ended().0, Some(0));
        starts.push(kept());
    }
    assert_eq!(starts[0], starts[1]);
}

#[test]
fn refuses_a_start_that_isnt_the_apps() {
    let output = Command::new(PROGRAM)
        .env_remove("ALTHAR_PARENT")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "Not started by Electron or the native app: no parent to serve\n"
    );
}

fn git(folder: &Path, args: &[&str]) -> String {
    let named = ["-c", "user.name=Test", "-c", "user.email=test@althar.test"];
    let said = Command::new("git")
        .args(named.iter().chain(args))
        .current_dir(folder)
        .output()
        .unwrap();
    String::from_utf8(said.stdout).unwrap()
}

/// A task's worktree whose `.git` names a place that isn't there, as a profile moved leaves it, is put right by itself once
/// the first screen shows, and never before.
#[test]
fn looks_at_the_worktrees_it_keeps_once_the_first_screen_shows() {
    let profile = profile();
    let root = std::fs::canonicalize(profile.path()).unwrap();
    let (repo, tree) = (root.join("repo"), root.join("worktrees/checkout/pay/repo"));
    std::fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "Start"]);
    let named = tree.to_str().unwrap();
    git(&repo, &["worktree", "add", "-q", "-b", "althar/pay", named]);
    let nowhere = "gitdir: /nowhere/.git/worktrees/repo\n";
    std::fs::write(tree.join(".git"), nowhere).unwrap();
    let ones = |kind: &str| format!("{kind}_{}", "1".repeat(32));
    let at = "2026-11-01T10:00:00.000Z";
    let rows = format!(
        "INSERT INTO projects (id, slug, name, created_by_actor_id, created_at) VALUES ('{project}', 'checkout', 'Checkout', '{act}', '{at}');
         INSERT INTO repository_bindings (id, project_id, slug, role, display_name, created_at) VALUES ('{binding}', '{project}', 'repo', 'primary', 'The repo', '{at}');
         INSERT INTO repository_locations (id, project_id, binding_id, device_id, kind, path, state, created_at)
           VALUES ('{location}', '{project}', '{binding}', '{device}', 'existing', '{root}', 'ready', '{at}');
         INSERT INTO tasks (id, project_id, title, slug, state, created_by_actor_id, created_at) VALUES ('{task}', '{project}', 'Pay', 'pay', 'open', '{act}', '{at}');
         INSERT INTO folders (id, project_id, task_id, binding_id, device_id, access, path, base_ref, branch, state, created_at, branched_at)
           VALUES ('{folder}', '{project}', '{task}', '{binding}', '{device}', 'write', '{named}', 'main', 'althar/pay', 'ready', '{at}', '{at}');",
        project = ones("proj"),
        act = ones("act"),
        binding = ones("repo"),
        location = ones("loc"),
        device = ones("dev"),
        root = repo.display(),
        task = ones("task"),
        folder = ones("ws"),
    );
    let store = support::store(profile.path());
    store.execute_batch(&rows).unwrap();
    drop(store);
    let mut app = start(profile.path());
    app.ready();
    let store = support::store(profile.path());
    assert_eq!(std::fs::read_to_string(tree.join(".git")).unwrap(), nowhere);
    app.post(0, json!({ "type": "first-screen" }));
    let recorded = || -> i64 {
        let of = "SELECT count(*) FROM record_events WHERE type = 'folder.repaired'";
        store.query_row(of, [], |row| row.get(0)).unwrap()
    };
    let began = Instant::now();
    while recorded() == 0 {
        assert!(began.elapsed() < Duration::from_secs(20), "not repaired");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(git(&tree, &["branch", "--show-current"]), "althar/pay\n");
    app.post(0, json!({ "type": "shutdown" }));
    assert_eq!(app.ended().0, Some(0));
}

/// What the harness holds a runtime by is in no build but its own (`testing`): this one takes the computer's time and
/// ids whatever the environment says, and never answers what only a harness asks.
#[cfg(not(feature = "testing"))]
#[test]
fn an_ordinary_build_has_no_test_control() {
    let profile = profile();
    let control = r#"{"clock":"2001-01-01T00:00:00.000Z","ids":"a seed"}"#;
    let mut app = support::start_with(profile.path(), &[("ALTHAR_TEST_CONTROL", control)]);
    app.ready();
    app.post(
        0,
        json!({ "type": "test", "requestId": "1", "do": "settle" }),
    );
    app.post(0, json!({ "type": "own-skills", "requestId": "s" }));
    // The next thing it says answers what came after.
    assert_eq!(app.said()["requestId"], "s");
    app.post(0, json!({ "type": "shutdown" }));
    assert_eq!(app.ended().0, Some(0));
    let launched: String = support::store(profile.path())
        .query_row("SELECT started_at FROM runtime_instances", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert!(launched.as_str() > "2026", "{launched}");
}

#[test]
fn records_its_launch_and_settles_what_an_earlier_one_left() {
    let profile = profile();
    support::store(profile.path())
        .execute_batch(
            "INSERT INTO runtime_instances (id, device_id, pid, app_version, started_at) VALUES
               ('rt_11111111111111111111111111111111', 'dev_11111111111111111111111111111111', 4194305, '1.0.0', '2026-11-01T10:00:00.000Z');
             INSERT INTO processes (id, device_id, runtime_instance_id, purpose, executable, state, pid, os_started_at, launched_at) VALUES
               ('proc_11111111111111111111111111111111', 'dev_11111111111111111111111111111111', 'rt_11111111111111111111111111111111', (SELECT word FROM vocab_process_purpose LIMIT 1), 'x', 'running', 4194305, '2026-11-01T10:00:00.000Z', '2026-11-01T10:00:00.000Z');",
        )
        .unwrap();
    let mut app = start(profile.path());
    app.ready();
    app.post(0, json!({ "type": "shutdown" }));
    assert_eq!(app.ended().0, Some(0));
    let store = support::store(profile.path());
    let (launches, ended): (i64, i64) = store
        .query_row(
            "SELECT count(*), count(ended_at) FROM runtime_instances",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!((launches, ended), (2, 2));
    let process: (String, Option<String>) = store
        .query_row("SELECT state, signal FROM processes", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .unwrap();
    // Nothing runs by its pid, nor its group: gone, and how is unknown.
    assert_eq!(process, ("unknown".into(), None));
}

/// Quit before it is ready is a quit all the same: the next launch follows no crash.
#[test]
fn told_to_stop_while_it_starts_it_records_that_it_ended() {
    // Told a little later each time, until it was past settling what an earlier launch left, before which its own isn't ended;
    // one never recorded as ended comes to be ready first.
    for wait in (0..).step_by(5) {
        let profile = profile();
        let mut app = start(profile.path());
        app.begins();
        std::thread::sleep(Duration::from_millis(wait));
        app.post(0, json!({ "type": "shutdown" }));
        // Nothing more is said on its pipe where it was still starting.
        let was_starting = app.pipe.read_exact(&mut [0; 4]).is_err();
        assert!(was_starting, "it was never told while it started");
        assert_eq!(app.ended().0, Some(0));
        let launches = "SELECT count(*), count(ended_at) FROM runtime_instances";
        let launches: (i64, i64) = support::store(profile.path())
            .query_row(launches, [], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap();
        if launches == (1, 1) {
            return;
        }
    }
}
