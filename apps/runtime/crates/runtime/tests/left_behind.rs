//! What settled work left running that Althar keeps no track of, as what left its agent's group or ran before Althar last
//! quit: it goes by its mark, and nothing else does, not another task's, another Althar's, nor what no Althar started.

#![cfg(unix)]

mod support;

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::json;
use support::{Window, profile, start, store, until};
use tempfile::TempDir;

const AT: &str = "2026-11-01T10:00:00.000Z";

/// Programs started as what outlived an Althar is: by a shell that exits at once, so no tree holds them. Stopped as it goes.
struct Loners {
    /// In each id, so what another runtime of these tests holds is never of one work with what this one does.
    own: String,
    pids: Vec<u32>,
}

impl Loners {
    fn new() -> Self {
        let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let own = format!("{:x}{:x}", std::process::id(), since.as_nanos());
        let pids = Vec::new();
        Self { own, pids }
    }

    fn id(&self, kind: &str, number: u32) -> String {
        format!("{kind}_{:0>30}{number:02}", self.own)
    }

    /// One that runs until it is stopped, `marked` in its environment.
    fn start(&mut self, marked: &[(&str, &str)]) -> u32 {
        self.run("sleep 300 >/dev/null 2>&1 & echo $!", marked)[0]
    }

    /// The same, with another it started that carries no mark.
    fn with_another(&mut self, mark: &str) -> [u32; 2] {
        let script =
            "sh -c 'env -u ALTHAR_WORK sleep 300 >/dev/null 2>&1 & echo $!; echo $$; exec >/dev/null 2>&1; wait' &";
        let pids = self.run(script, &[("ALTHAR_WORK", mark)]);
        [pids[1], pids[0]]
    }

    fn run(&mut self, script: &str, marked: &[(&str, &str)]) -> Vec<u32> {
        let mut shell = Command::new("sh");
        for name in ["ALTHAR_WORK", "ALTHAR_WORKER", "ALTHAR_RUN"] {
            shell.env_remove(name);
        }
        let said = shell
            .args(["-c", script])
            .envs(marked.iter().copied())
            .stdin(Stdio::null())
            .output();
        let said = String::from_utf8(said.unwrap().stdout).unwrap();
        let pids: Vec<u32> = said.lines().map(|pid| pid.parse().unwrap()).collect();
        self.pids.extend(&pids);
        pids
    }
}

impl Drop for Loners {
    fn drop(&mut self) {
        for pid in self.pids.iter().filter(|pid| runs(**pid)) {
            let _ = Command::new("kill").args(["-9", &pid.to_string()]).status();
        }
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

fn gone(pids: &[u32]) {
    until("gone", || {
        (!pids.iter().any(|pid| runs(*pid))).then_some(())
    });
}

/// A store with two projects, the second one removed, and two tasks in the first.
fn kept(loners: &Loners) -> (TempDir, PathBuf) {
    let profile = profile();
    let root = std::fs::canonicalize(profile.path()).unwrap();
    let id = |kind, number| loners.id(kind, number);
    let person = format!("act_{}", "1".repeat(32));
    let rows = format!(
        "INSERT INTO projects (id, slug, name, created_by_actor_id, created_at, archived_at) VALUES
           ('{books}', 'books', 'Books', '{person}', '{AT}', NULL), ('{removed}', 'old', 'Old', '{person}', '{AT}', '{AT}');
         INSERT INTO tasks (id, project_id, title, slug, state, created_by_actor_id, created_at) VALUES
           ('{one}', '{books}', 'One', 'one', 'open', '{person}', '{AT}'), ('{two}', '{books}', 'Two', 'two', 'open', '{person}', '{AT}');
         INSERT INTO threads (id, project_id, kind, task_id, created_at) VALUES
           ('{first}', '{books}', 'task', '{one}', '{AT}'), ('{second}', '{books}', 'task', '{two}', '{AT}');",
        books = id("proj", 1),
        removed = id("proj", 2),
        one = id("task", 1),
        two = id("task", 2),
        first = id("thr", 1),
        second = id("thr", 2),
    );
    store(&root).execute_batch(&rows).unwrap();
    (profile, root)
}

#[test]
fn a_tasks_goes_as_it_settles_with_all_it_started_and_another_tasks_runs_on() {
    let mut loners = Loners::new();
    let (profile, _) = kept(&loners);
    let (one, two) = (loners.id("task", 1), loners.id("task", 2));
    let its = loners.with_another(&format!("task:{one}"));
    let others = loners.start(&[("ALTHAR_WORK", &format!("task:{two}"))]);
    let mut app = start(profile.path());
    app.ready();
    let mut window = Window::open(app);
    window
        .call("AbandonTask", json!({ "taskId": one }))
        .unwrap();
    gone(&its);
    assert!(runs(others));
    window.stop();
    assert!(runs(others));
}

#[test]
fn what_ran_before_althar_quit_goes_once_it_looks_and_nothing_else_does() {
    let mut loners = Loners::new();
    let (profile, root) = kept(&loners);
    let (one, two) = (loners.id("task", 1), loners.id("task", 2));
    let (books, removed) = (loners.id("proj", 1), loners.id("proj", 2));
    let (session, run) = (loners.id("sess", 1), loners.id("proc", 1));
    // Settled by an Althar that stopped nothing, as one that quit at that moment; an agent's session and a run that ended.
    let rows = format!(
        "UPDATE tasks SET state = 'done', settled_at = '{AT}' WHERE id = '{one}';
         INSERT INTO provider_sessions (id, project_id, thread_id, agent_id, state, started_at, ended_at)
           VALUES ('{session}', '{books}', '{thread}', 'codex', 'completed', '{AT}', '{AT}');
         INSERT INTO runtime_instances (id, device_id, pid, app_version, started_at)
           VALUES ('rt_{ones}', 'dev_{ones}', 1, 'test', '{AT}');
         INSERT INTO processes (id, project_id, device_id, runtime_instance_id, purpose, executable, state, launched_at, ended_at)
           VALUES ('{run}', '{books}', 'dev_{ones}', 'rt_{ones}', 'run', 'sh', 'unknown', '{AT}', '{AT}');",
        thread = loners.id("thr", 2),
        ones = "1".repeat(32),
    );
    store(&root).execute_batch(&rows).unwrap();
    let (open, running) = (format!("task:{two}"), format!("run:{books}"));
    let over = [
        loners.start(&[("ALTHAR_WORK", &format!("task:{one}"))]),
        loners.start(&[("ALTHAR_WORK", &format!("run:{removed}"))]),
        // Of work still open: a command that escaped its agent's group, and one that escaped its run's.
        loners.start(&[("ALTHAR_WORK", &open), ("ALTHAR_WORKER", &session)]),
        loners.start(&[("ALTHAR_WORK", &running), ("ALTHAR_RUN", &run)]),
    ];
    let unknown = [
        loners.id("task", 9),
        loners.id("sess", 9),
        loners.id("proc", 9),
    ];
    let stays = [
        loners.start(&[("ALTHAR_WORK", &open)]),
        loners.start(&[("ALTHAR_WORK", &running)]),
        // Another Althar's, and what none started.
        loners.start(&[("ALTHAR_WORK", &format!("task:{}", unknown[0]))]),
        loners.start(&[("ALTHAR_WORKER", &unknown[1]), ("ALTHAR_RUN", &unknown[2])]),
        loners.start(&[]),
    ];
    let mut app = start(profile.path());
    app.ready();
    // Its first look comes twenty seconds in.
    let window = Window::open(app);
    gone(&over);
    assert!(stays.iter().all(|pid| runs(*pid)));
    window.stop();
    assert!(stays.iter().all(|pid| runs(*pid)));
}
