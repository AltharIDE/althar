//! A project with one repository, a task whose worktree of it isn't set up yet, and the setups of a launch over it.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use althar_agents::processes::Processes;
use althar_agents::system::Variables;
use althar_kit::background::Scope;
use althar_record::json::Json;
use althar_rt_place::setups::{Parts, Setups};
use althar_rt_workers::enrolled::NoWorkers;
use serde_json::{Value, json};

use crate::common::instance;
use crate::common::support::home::{Home, PERSON, PROJECT, THREAD};

const AT: &str = "2026-11-02T08:00:00.000Z";
const LAUNCH: &str = "rt_00000000000000000000000000000001";
pub const TASK: &str = "task_00000000000000000000000000000001";
pub const FOLDER: &str = "ws_00000000000000000000000000000001";

pub struct Yard {
    pub home: Home,
    /// The person's checkout.
    pub repo: PathBuf,
    /// The task's worktree of it, in the task's folder.
    pub tree: PathBuf,
}

/// The setups of one launch, over when `scope` closes.
pub struct Launch {
    pub setups: Setups,
    pub scope: Scope,
}

impl Yard {
    pub fn new() -> Self {
        let home = Home::of(&Json::Null);
        let root = fs::canonicalize(home.root()).unwrap();
        let (repo, tree) = (root.join("repo"), root.join("trees/shop/pay/repo"));
        fs::create_dir(&repo).unwrap();
        fs::create_dir_all(&tree).unwrap();
        let instance = instance();
        let (device, system) = (&instance.device_id, &instance.system_id);
        let binding = "repo_00000000000000000000000000000001";
        let seed = format!(
            "INSERT INTO devices (id, name, created_at) VALUES ('{device}', 'Mac', '{AT}');
             INSERT INTO runtime_instances (id, device_id, pid, app_version, started_at) VALUES ('{LAUNCH}', '{device}', 1, 'test', '{AT}');
             INSERT INTO actors (id, kind, display_name, created_at) VALUES ('{PERSON}', 'person', 'You', '{AT}'),
               ('{system}', 'system', 'Althar', '{AT}');
             INSERT INTO projects (id, slug, name, created_by_actor_id, created_at)
               VALUES ('{PROJECT}', 'shop', 'Shop', '{PERSON}', '{AT}');
             INSERT INTO repository_bindings (id, project_id, slug, role, display_name, default_base_ref, created_at)
               VALUES ('{binding}', '{PROJECT}', 'repo', 'primary', 'The repo', 'main', '{AT}');
             INSERT INTO repository_locations (id, project_id, binding_id, device_id, kind, path, state, created_at)
               VALUES ('loc_00000000000000000000000000000001', '{PROJECT}', '{binding}', '{device}', 'existing', '{repo}', 'ready', '{AT}');
             INSERT INTO tasks (id, project_id, slug, title, state, created_by_actor_id, created_at)
               VALUES ('{TASK}', '{PROJECT}', 'pay', 'Pay', 'open', '{PERSON}', '{AT}');
             INSERT INTO threads (id, project_id, task_id, kind, created_at)
               VALUES ('{THREAD}', '{PROJECT}', '{TASK}', 'task', '{AT}');
             INSERT INTO folders (id, project_id, task_id, binding_id, device_id, path, branch, base_ref, access, trust, state, created_at)
               VALUES ('{FOLDER}', '{PROJECT}', '{TASK}', '{binding}', '{device}', '{tree}', 'althar/pay', 'main', 'write', 'full', 'ready', '{AT}');",
            repo = repo.display(),
            tree = tree.display(),
        );
        home.beside.execute_batch(&seed).unwrap();
        Self { home, repo, tree }
    }

    /// Records what sets the repository up, and what tears it down.
    pub fn recorded(&self, copy: &[&str], commands: &[&str], teardown: &[&str]) {
        let recorded = json!({ "copy": copy, "commands": commands, "teardown": teardown, "at": AT, "taskId": null });
        let set = "UPDATE repository_bindings SET recorded_setup = ?1";
        self.home
            .beside
            .execute(set, [recorded.to_string()])
            .unwrap();
    }

    pub fn write(&self, sql: &str) {
        self.home.beside.execute_batch(sql).unwrap();
    }

    pub async fn launch(&self) -> Launch {
        self.launch_within(None).await
    }

    /// Setups and teardowns that may each take this long.
    pub async fn launch_within(&self, within: Option<Duration>) -> Launch {
        self.launch_in("/bin/sh", within).await
    }

    /// Setups whose lines the person's shell at this path runs.
    pub async fn launch_in(&self, shell: &str, within: Option<Duration>) -> Launch {
        let scope = Scope::new();
        let setups = Setups::open(Parts {
            ledger: self.home.ledger.clone(),
            instance: instance(),
            workers: Arc::new(NoWorkers),
            launch: LAUNCH.into(),
            processes: Processes::new(&self.home.background, Variables::of_this_process()),
            shell: Some(shell.to_owned()),
            within,
            teardown_within: within,
            background: self.home.background.clone(),
            scope: scope.child(),
        });
        Launch {
            setups: setups.await,
            scope,
        }
    }

    fn json(&self, sql: &str) -> Vec<Value> {
        let read = self.home.read(sql).text();
        let rows: Vec<Vec<Option<String>>> = serde_json::from_str(&read).unwrap();
        let rows = rows.into_iter().flatten();
        rows.map(|one| one.map_or(Value::Null, |one| serde_json::from_str(&one).unwrap()))
            .collect()
    }

    /// How the worktree's setup went, as its folder keeps it.
    pub fn kept(&self) -> Value {
        self.json("SELECT setup FROM folders").remove(0)
    }

    /// What the task's thread shows of its setups, each as it stands.
    pub fn shown(&self) -> Vec<Value> {
        self.json("SELECT content FROM thread_items WHERE kind = 'setup' ORDER BY sequence")
    }

    pub fn notices(&self) -> Vec<Value> {
        self.json("SELECT content FROM thread_items WHERE kind = 'notice' ORDER BY sequence")
    }

    /// How each process it ran stands.
    pub fn processes(&self) -> String {
        self.home
            .read("SELECT state FROM processes ORDER BY rowid")
            .text()
    }

    /// The process a line said it is, once it has.
    pub async fn pid(&self, name: &str) -> u32 {
        let path = self.tree.join(name);
        until(|| fs::read_to_string(&path).ok()?.trim().parse().ok()).await
    }
}

pub fn put(at: &Path, text: &str) {
    fs::create_dir_all(at.parent().unwrap()).unwrap();
    fs::write(at, text).unwrap();
}

pub fn text(at: &Path) -> String {
    fs::read_to_string(at).unwrap()
}

pub async fn until<T>(mut read: impl FnMut() -> Option<T>) -> T {
    let looked = async {
        loop {
            if let Some(found) = read() {
                return found;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let looked = tokio::time::timeout(Duration::from_secs(60), looked);
    looked.await.expect("it never came")
}

/// Whether a process still runs: one that ended and nobody has reaped doesn't.
pub fn runs(pid: u32) -> bool {
    let said = Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    let state = String::from_utf8(said.stdout).unwrap();
    !matches!(state.trim().chars().next(), None | Some('Z'))
}
