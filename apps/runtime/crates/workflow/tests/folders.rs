//! Finished tasks' folders removed on real repositories: what holds each, what is kept as it goes, and that nothing else
//! ever goes with it. What cleaning up answers and writes is held to the TypeScript's by the harness's scenario
//! (packages/runtime-conformance/scenarios/made.ts); here is what must hold whatever the TypeScript does.
#![cfg(unix)]

#[path = "../../store/tests/support/mod.rs"]
mod support;

use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_agents::processes::Processes;
use althar_agents::system::Variables;
use althar_git::environment::Environment;
use althar_git::{Git, Parts};
use althar_kit::background::AfterOpen;
use althar_kit::errors::{ErrorCode, NotInWorkspaceWhy};
use althar_kit::files::Disk;
use althar_kit::machine::size::Size;
use althar_kit::machine::spawner::Lanes;
use althar_record::json::Json;
use althar_rt_place::going::{Going, NothingGoes, Quiet};
use althar_rt_place::setups::{self, Setups};
use althar_rt_place::workers::back::{self, SendsWork, WorkBack};
use althar_rt_place::worktrees::bring_back::{self, Folders, KEPT};
use althar_rt_place::worktrees::review_copy::review_copy_of;
use althar_rt_place::worktrees::room::Room;
use althar_rt_read::{Queries, Reading};
use althar_rt_store::{ActError, Artifacts, Config, Instance, Reads};
use althar_rt_workers::execution::{Away, Behind};
use althar_rt_workflow::folders::{self, Cleanup, Disks};
use althar_wire::generated::{FolderHeld, FolderHold, FolderWait};

use futures_util::future::BoxFuture;
use support::home::{Home, PERSON, PROJECT};

const DEVICE: &str = "dev_00000000000000000000000000000001";
const SYSTEM: &str = "act_00000000000000000000000000000002";
const LONG_AGO: &str = "2026-09-01T08:00:00.000Z";
const URL: &str = "https://github.com/meridian/api/pull/1";

fn id(kind: &str, number: u32) -> String {
    format!("{kind}_{number:032}")
}

const QUIET: [(&str, &str); 7] = [
    ("GIT_CONFIG_NOSYSTEM", "1"),
    ("GIT_CONFIG_GLOBAL", "/dev/null"),
    ("GIT_AUTHOR_NAME", "Test"),
    ("GIT_AUTHOR_EMAIL", "test@althar.test"),
    ("GIT_COMMITTER_NAME", "Test"),
    ("GIT_COMMITTER_EMAIL", "test@althar.test"),
    ("GIT_ALLOW_PROTOCOL", "file"),
];

/// Git as the person runs it: what it said, where it went well.
fn tried(cwd: &Path, args: &[&str]) -> Option<String> {
    let ended = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .envs(QUIET)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&ended.stdout).trim().to_owned();
    ended.status.success().then_some(said)
}

#[track_caller]
fn git(cwd: &Path, args: &[&str]) -> String {
    tried(cwd, args).unwrap_or_else(|| panic!("git {args:?} failed in {}", cwd.display()))
}

fn write(at: &Path, words: &str) {
    fs::create_dir_all(at.parent().unwrap()).unwrap();
    fs::write(at, words).unwrap();
}

fn named(path: &Path) -> &str {
    path.to_str().unwrap()
}

fn held(why: FolderHold, count: Option<i64>) -> Option<FolderHeld> {
    Some(FolderHeld {
        why,
        count,
        extra: Default::default(),
    })
}

/// A workspace with one project, whose repository is `repo`, and Althar's worktrees in `trees`.
struct Yard {
    home: Home,
    repo: PathBuf,
    trees: PathBuf,
    cleanup: Cleanup,
    setups: Setups,
    /// The worker that still has work of a task, by why, and where its folder is here.
    kept: Kept,
}

type Kept = Arc<Mutex<Option<(PathBuf, Option<Behind>)>>>;

/// The workers, of which one keeps what `Kept` says.
struct Keeps(Kept);

impl SendsWork for Keeps {
    fn called(&self, _: &str, _: &str) -> String {
        "hermes-box".to_owned()
    }

    fn away(&self, worktree: &str) -> Option<Away> {
        let kept = self.0.lock().unwrap().clone();
        let (_, why) = kept.filter(|(at, _)| at == Path::new(worktree))?;
        let worker_id = id("wrk", 1);
        Some(Away { worker_id, why })
    }
}

fn repository(at: &Path) {
    fs::create_dir_all(at).unwrap();
    git(at, &["init", "-q", "-b", "main"]);
    git(at, &["config", "maintenance.auto", "false"]);
    write(&at.join("README.md"), "# Ledger\n");
    git(at, &["add", "-A"]);
    git(at, &["commit", "-q", "-m", "Start"]);
}

impl Yard {
    fn new() -> Self {
        Self::on(Disks::default())
    }

    fn on(disks: Disks) -> Self {
        Self::with(disks, |_| Arc::new(NothingGoes))
    }

    /// As it is, with what goes on as `going` says, given where the worktrees are.
    fn with(disks: Disks, going: impl FnOnce(&Path) -> Arc<dyn Going>) -> Self {
        let home = Home::of(&Json::Null);
        let root = fs::canonicalize(home.root()).unwrap();
        let (repo, trees) = (root.join("repo"), root.join("trees"));
        repository(&repo);
        let run = |sql: &str| home.beside.execute_batch(sql).unwrap();
        run(&format!(
            "INSERT INTO devices (id, name, created_at) VALUES ('{DEVICE}', 'Mac', '{LONG_AGO}');
             INSERT INTO actors (id, kind, display_name, created_at) VALUES ('{PERSON}', 'person', 'You', '{LONG_AGO}');
             INSERT INTO actors (id, kind, display_name, created_at) VALUES ('{SYSTEM}', 'system', 'Althar', '{LONG_AGO}');
             INSERT INTO projects (id, slug, name, created_by_actor_id, created_at)
               VALUES ('{PROJECT}', 'meridian', 'Meridian', '{PERSON}', '{LONG_AGO}');
             INSERT INTO repository_bindings (id, project_id, slug, role, display_name, default_base_ref, created_at)
               VALUES ('{binding}', '{PROJECT}', 'repo', 'primary', 'Repo', 'main', '{LONG_AGO}');
             INSERT INTO repository_locations (id, project_id, binding_id, device_id, kind, path, state, created_at)
               VALUES ('{location}', '{PROJECT}', '{binding}', '{DEVICE}', 'existing', '{path}', 'ready', '{LONG_AGO}');",
            binding = id("repo", 1),
            location = id("loc", 1),
            path = named(&repo),
        ));
        let instance = Instance {
            workspace_id: id("ws", 1),
            device_id: DEVICE.to_owned(),
            person_id: PERSON.to_owned(),
            system_id: SYSTEM.to_owned(),
            coordinator_id: PERSON.to_owned(),
        };
        let git = Git::new(Parts {
            spawner: Arc::new(Lanes::new()),
            clock: home.clock.shared(),
            opened: AfterOpen::immediate(),
            environment: Environment::of(
                (std::env::vars().filter(|(name, _)| !name.starts_with("GIT_")))
                    .chain(QUIET.map(|(name, value)| (name.to_owned(), value.to_owned()))),
            ),
        });
        let config = Config {
            worktree_root: trees.clone().into(),
            artifacts: Artifacts::new(root.join("artifacts")),
            app_version: String::new(),
            machine: Size::here(),
        };
        let reading = Reading::new(instance.clone(), config, home.clock.shared());
        let queries = Queries::new(
            reading,
            Reads::new(home.ledger.store().clone()),
            git.clone(),
        );
        let task_folders = Folders::new(bring_back::Parts {
            git: git.clone(),
            ledger: home.ledger.clone(),
            instance: instance.clone(),
            worktree_root: trees.clone().into(),
            room: Room::default(),
        });
        let setups = Setups::new(setups::Parts {
            ledger: home.ledger.clone(),
            instance: instance.clone(),
            workers: std::sync::Arc::new(althar_rt_workers::enrolled::NoWorkers),
            launch: id("rt", 1).as_str().into(),
            processes: Processes::new(&home.background, Variables::of_this_process()),
            shell: None,
            within: None,
            teardown_within: None,
            background: home.background.clone(),
            scope: home.scope.child(),
        });
        let kept = Kept::default();
        let work_back = WorkBack::new(back::Parts {
            sends: Arc::new(Keeps(kept.clone())),
            ledger: home.ledger.clone(),
            reads: Reads::new(home.ledger.store().clone()),
            instance: instance.clone(),
            git: git.clone(),
            clock: home.clock.shared(),
            not_back: Default::default(),
            says: |code| serde_json::to_string(code).unwrap(),
        });
        let cleanup = Cleanup::new(folders::Parts {
            git,
            ledger: home.ledger.clone(),
            queries,
            instance,
            worktree_root: trees.clone().into(),
            folders: Arc::new(task_folders),
            going: going(&trees),
            setups: setups.clone(),
            work_back,
            disks,
            background: home.background.clone(),
            scope: home.scope.child(),
        });
        Self {
            home,
            repo,
            trees,
            cleanup,
            setups,
            kept,
        }
    }

    fn sql(&self, sql: &str) {
        self.home.beside.execute_batch(sql).unwrap();
    }

    /// The task `number`, abandoned long ago, with its worktree on its branch: where that is.
    fn task(&self, number: u32, slug: &str) -> PathBuf {
        let at = self.trees.join("meridian").join(slug).join("repo");
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        let branch = format!("althar/{slug}");
        git(
            &self.repo,
            &["worktree", "add", "-q", "-b", &branch, named(&at)],
        );
        self.record(number, slug, &at, "write");
        at
    }

    fn record(&self, number: u32, slug: &str, at: &Path, access: &str) {
        self.sql(&format!(
            "INSERT INTO tasks (id, project_id, title, slug, state, created_by_actor_id, created_at, settled_at)
               VALUES ('{task}', '{PROJECT}', 'The {slug}', '{slug}', 'abandoned', '{PERSON}', '{LONG_AGO}', '{LONG_AGO}');
             INSERT INTO threads (id, project_id, kind, task_id, created_at)
               VALUES ('{thread}', '{PROJECT}', 'task', '{task}', '{LONG_AGO}');
             INSERT INTO folders (id, project_id, task_id, binding_id, device_id, access, path, base_ref, branch, state, created_at)
               VALUES ('{folder}', '{PROJECT}', '{task}', '{binding}', '{DEVICE}', '{access}', '{path}', 'main', 'althar/{slug}',
                 'ready', '{LONG_AGO}');",
            task = id("task", number),
            thread = id("thr", number),
            folder = id("ws", number),
            binding = id("repo", 1),
            path = named(at),
        ));
    }

    /// The task `number` done, its pull request merged on its host with `head`.
    fn merged(&self, number: u32, slug: &str, head: &str) {
        self.sql(&format!(
            r#"UPDATE tasks SET state = 'done' WHERE id = '{task}';
             INSERT INTO change_sets (id, project_id, task_id, state, created_at)
               VALUES ('{set}', '{PROJECT}', '{task}', 'published', '{LONG_AGO}');
             INSERT INTO repository_changes (id, project_id, change_set_id, binding_id, folder_id, branch, head_commit, pull_request_url,
                 pull_request_state, created_at, updated_at)
               VALUES ('{change}', '{PROJECT}', '{set}', '{binding}', '{folder}', 'althar/{slug}', '{head}', '{URL}', 'ready',
                 '{LONG_AGO}', '{LONG_AGO}');
             INSERT INTO external_links (id, project_id, task_id, product, kind, external_id, ref, key, url, snapshot, state, listening,
                 created_at, updated_at)
               VALUES ('{link}', '{PROJECT}', '{task}', 'github', 'change', '1', '1', '1', '{URL}',
                 '{{"number":1,"url":"{URL}","state":"merged","headSha":"{head}"}}', 'merged', 0, '{LONG_AGO}', '{LONG_AGO}');"#,
            task = id("task", number),
            set = id("chg", number),
            change = id("rchg", number),
            link = id("xlink", number),
            folder = id("ws", number),
            binding = id("repo", 1),
        ));
    }

    /// Whether the record says the folder of task `number` is removed.
    fn cleaned(&self, number: u32) -> bool {
        let folder = id("ws", number);
        let kept = format!("SELECT state FROM folders WHERE id = '{folder}'");
        self.home.read(&kept).text() == r#"[["cleaned"]]"#
    }

    fn kept(&self, number: u32) -> Option<String> {
        let name = format!("{KEPT}{}", id("ws", number));
        tried(&self.repo, &["rev-parse", "--verify", "-q", &name])
    }

    /// Cleaned up: how many couldn't go.
    async fn cleans(&self) -> i64 {
        self.cleanup.clean_up(PERSON).await.unwrap().failed
    }

    /// What holds the folder of task `number`, as Settings lists it once it is measured.
    async fn holds(&self, number: u32) -> Option<FolderHeld> {
        self.cleanup.list().await.unwrap();
        self.home.background.settled().await;
        let listed = self.cleanup.list().await.unwrap().folders;
        let task = id("task", number);
        let one = listed.into_iter().find(|one| one.task_id == task);
        one.unwrap().held
    }

    async fn removes(&self, number: u32, seen: Option<FolderHeld>) -> Result<(), ActError> {
        let removed = self
            .cleanup
            .remove(&id("task", number), seen, PERSON)
            .await?;
        assert_eq!(removed.failed, 0);
        Ok(())
    }
}

/// What is told of folders gone, by task, with whether anything was at `at` still.
struct Told {
    at: PathBuf,
    gone: Mutex<Vec<(String, bool)>>,
}

impl Told {
    fn gone(&self) -> Vec<(String, bool)> {
        self.gone.lock().unwrap().clone()
    }
}

impl Going for Told {
    fn project_removed(&self, project: String, threads: Vec<String>) -> BoxFuture<'static, ()> {
        NothingGoes.project_removed(project, threads)
    }

    fn task_settled(&self, project: String, task: String, now: bool) -> BoxFuture<'static, ()> {
        NothingGoes.task_settled(project, task, now)
    }

    fn task_stopped(&self, task: String) -> BoxFuture<'static, ()> {
        NothingGoes.task_stopped(task)
    }

    fn at_work(&self) -> HashSet<String> {
        NothingGoes.at_work()
    }

    fn at_turn(&self, thread: &str) -> bool {
        NothingGoes.at_turn(thread)
    }

    fn moved(&self, thread: String) -> BoxFuture<'static, ()> {
        NothingGoes.moved(thread)
    }

    fn runs_from(&self, task: &str, settled: &str) -> bool {
        NothingGoes.runs_from(task, settled)
    }

    fn keep_quiet(&self, task: String) -> BoxFuture<'static, Option<Quiet>> {
        NothingGoes.keep_quiet(task)
    }

    fn folders_go(&self, project: String, task: String) -> BoxFuture<'static, ()> {
        NothingGoes.folders_go(project, task)
    }

    fn folders_gone(&self, task: String) -> BoxFuture<'static, ()> {
        let there = self.at.exists();
        self.gone.lock().unwrap().push((task, there));
        NothingGoes.folders_gone(String::new())
    }
}

/// Held by `why`, a folder stays as Althar cleans up, isn't removed for one not told of it, and is for one who was.
async fn stays_until_told(yard: &Yard, number: u32, at: &Path, why: Option<FolderHeld>) {
    assert_eq!(yard.holds(number).await, why);
    assert_eq!(yard.cleans().await, 0);
    yard.cleanup.sweep().await.unwrap();
    let refused = yard.removes(number, None).await.unwrap_err();
    assert!(
        matches!(&refused, ActError::Refused(code) if matches!(**code, ErrorCode::ChangedSinceSeen { .. })),
        "{refused:?}"
    );
    assert!(at.exists());
    assert!(!yard.cleaned(number));
    yard.removes(number, why).await.unwrap();
    assert!(!at.exists());
    assert!(yard.cleaned(number));
}

#[tokio::test]
async fn a_finished_tasks_folder_goes_with_its_last_commit_kept_and_its_branch_there() {
    let yard = Yard::new();
    let at = yard.task(1, "pay");
    write(&at.join("pay.md"), "pay\n");
    git(&at, &["add", "-A"]);
    git(&at, &["commit", "-q", "-m", "Pay"]);
    let head = git(&at, &["rev-parse", "HEAD"]);
    assert_eq!(yard.holds(1).await, None);
    assert_eq!(yard.cleans().await, 0);
    assert!(yard.cleaned(1));
    // Its own folder too, which held nothing else.
    assert!(!at.parent().unwrap().exists());
    assert_eq!(yard.kept(1), Some(head.clone()));
    assert_eq!(git(&yard.repo, &["rev-parse", "althar/pay"]), head);
    assert!(!git(&yard.repo, &["worktree", "list"]).contains("pay"));
}

/// What its lead kept to run goes with a task's folder: told once it is gone, by hand too, and never of one that stays.
#[tokio::test]
async fn what_a_folder_was_kept_to_run_from_is_told_once_it_is_gone_and_only_then() {
    let mut told = None;
    let yard = Yard::with(Disks::default(), |trees| {
        let at = trees.join("meridian/pay");
        let made = Arc::new(Told {
            at,
            gone: Mutex::default(),
        });
        told = Some(made.clone());
        made
    });
    let told = told.unwrap();
    let at = yard.task(1, "pay");
    write(&at.join("new.md"), "new\n");
    assert_eq!(yard.cleans().await, 0);
    yard.removes(1, None).await.unwrap_err();
    fs::remove_file(at.join("new.md")).unwrap();
    // Its last commit can't be kept, so it stays.
    let taken = format!("{KEPT}{}/taken", id("ws", 1));
    git(&yard.repo, &["update-ref", &taken, "HEAD"]);
    assert_eq!(yard.cleans().await, 1);
    assert!(at.exists() && told.gone().is_empty());
    git(&yard.repo, &["update-ref", "-d", &taken]);
    assert_eq!(yard.cleans().await, 0);
    assert_eq!(told.gone(), [(id("task", 1), false)]);
    // One gone by hand before is told as well.
    let at = yard.task(2, "plain");
    fs::remove_dir_all(&at).unwrap();
    assert_eq!(yard.cleans().await, 0);
    assert!(yard.cleaned(2));
    assert_eq!(told.gone().len(), 2);
}

#[tokio::test]
async fn what_is_not_committed_holds_a_folder() {
    let yard = Yard::new();
    let at = yard.task(1, "pay");
    write(&at.join("README.md"), "changed\n");
    write(&at.join("new one.md"), "new\n");
    stays_until_told(&yard, 1, &at, held(FolderHold::Uncommitted, Some(2))).await;
}

/// What its setup started outside it is undone in it first, and one that fails doesn't keep it. What comes into it
/// meanwhile, which nobody was told of, does.
#[cfg(unix)]
#[tokio::test]
async fn a_folder_is_torn_down_before_it_goes_and_stays_with_what_came_into_it_meanwhile() {
    let yard = Yard::new();
    let (pay, late) = (yard.task(1, "pay"), yard.task(2, "late"));
    let teardown = "test -e .git && echo $COMPOSE_PROJECT_NAME >> ../../went; case $PWD in */late/*) echo > late.md;; esac; exit 3";
    let launch = id("rt", 1);
    yard.sql(&format!(
        r#"INSERT INTO runtime_instances (id, device_id, pid, app_version, started_at) VALUES ('{launch}', '{DEVICE}', 1, 'test', '{LONG_AGO}');
        UPDATE folders SET setup = '{{"command":"make","code":0}}';
        UPDATE repository_bindings SET recorded_setup = '{{"copy":[],"commands":[],"teardown":["{teardown}"],"at":"{LONG_AGO}","taskId":null}}';"#
    ));
    assert_eq!(yard.cleans().await, 1);
    assert!(yard.cleaned(1) && !pay.exists());
    assert!(!yard.cleaned(2) && late.join("late.md").exists());
    let mut went = fs::read_to_string(yard.trees.join("meridian/went")).unwrap();
    let mut each: Vec<&str> = went.lines().collect();
    each.sort_unstable();
    assert_eq!(each, ["meridian-late", "meridian-pay"]);
    let said = "SELECT count(*) FROM thread_items WHERE kind = 'notice' AND content LIKE '%teardown failed with exit code 3%'";
    assert_eq!(yard.home.read(said).text(), "[[2]]");
    // It is what holds it from here, and nothing more is torn down until the person says it goes.
    yard.home.background.settled().await;
    let seen = held(FolderHold::Uncommitted, Some(1));
    stays_until_told(&yard, 2, &late, seen).await;
    went = fs::read_to_string(yard.trees.join("meridian/went")).unwrap();
    assert_eq!(went.lines().count(), 3);
}

/// A sweep's teardowns have minutes each.
#[tokio::test]
async fn a_folder_goes_by_hand_while_a_sweep_tears_another_down() {
    let yard = Yard::new();
    let (slow, other) = (yard.task(1, "pay"), yard.task(2, "tidy"));
    let notes = yard.home.root().to_owned();
    let (begun, go) = (notes.join("begun"), notes.join("go"));
    let waits = format!(
        "touch '{}'; while [ ! -e '{}' ]; do sleep 0.05; done",
        named(&begun),
        named(&go)
    );
    yard.sql(&format!(
        r#"UPDATE folders SET setup = '{{"command":"make"}}' WHERE id = '{}';
        INSERT INTO runtime_instances (id, device_id, pid, app_version, started_at) VALUES ('{}', '{DEVICE}', 1, 'test', '{LONG_AGO}');
        UPDATE repository_bindings SET recorded_setup = '{{"copy":[],"commands":[],"teardown":["{}"],"at":"{LONG_AGO}","taskId":null}}';"#,
        id("ws", 1),
        id("rt", 1),
        waits.replace('\'', "''")
    ));
    let (_, ()) = tokio::join!(yard.cleans(), async {
        while !begun.exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let gone = tokio::time::timeout(Duration::from_secs(20), yard.removes(2, None));
        gone.await.unwrap().unwrap();
        assert!(!other.exists() && slow.exists());
        fs::write(&go, "").unwrap();
    });
    assert!(yard.cleaned(1) && !slow.exists());
}

/// What a setup started before it was stopped is undone, and what it would have started never comes up.
#[tokio::test]
async fn a_folder_being_set_up_goes_once_its_setup_is_stopped_and_torn_down() {
    let yard = Yard::new();
    let pay = yard.task(1, "pay");
    let notes = yard.home.root().to_owned();
    let (begun, went) = (notes.join("begun"), notes.join("went"));
    let commands = format!(
        "echo $$ > {0}.part; mv {0}.part {0}; while true; do sleep 1; done",
        named(&begun)
    );
    let teardown = format!(
        "ps -o stat= -p $(cat {}) > {} || true",
        named(&begun),
        named(&went)
    );
    yard.sql(&format!(
        r#"INSERT INTO runtime_instances (id, device_id, pid, app_version, started_at) VALUES ('{}', '{DEVICE}', 1, 'test', '{LONG_AGO}');
        UPDATE repository_bindings SET recorded_setup = '{{"copy":[],"commands":["{commands}"],"teardown":["{teardown}"],"at":"{LONG_AGO}","taskId":null}}';
        UPDATE tasks SET state = 'open';"#,
        id("rt", 1),
    ));
    yard.setups.begin(&id("task", 1));
    while !begun.exists() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    yard.sql("UPDATE tasks SET state = 'abandoned'");
    assert_eq!(yard.cleans().await, 0);
    assert!(yard.cleaned(1) && !pay.exists());
    let left = fs::read_to_string(&went).unwrap();
    assert!(left.is_empty() || left.starts_with('Z'), "{left}");
}

#[tokio::test]
async fn a_merged_tasks_folder_stays_while_git_cannot_say_what_no_pull_request_has() {
    let yard = Yard::new();
    let at = yard.task(1, "pay");
    let commit = |name: &str| {
        write(&at.join(name), name);
        git(&at, &["add", "-A"]);
        git(&at, &["commit", "-q", "-m", name]);
        git(&at, &["rev-parse", "HEAD"])
    };
    yard.merged(1, "pay", &commit("pay.md"));
    // Two commits after it, the first of which git has lost.
    let lost = commit("retry.md");
    commit("jitter.md");
    let object = yard.repo.join(".git/objects");
    let object = object.join(&lost[..2]).join(&lost[2..]);
    let bytes = fs::read(&object).unwrap();
    fs::remove_file(&object).unwrap();
    let unread = held(FolderHold::Unreadable, None);
    assert_eq!(yard.holds(1).await, unread);
    assert_eq!(yard.cleans().await, 0);
    yard.cleanup.sweep().await.unwrap();
    assert!(at.exists() && !yard.cleaned(1));
    // Read again, it isn't finished after all; and by hand it goes.
    fs::write(&object, bytes).unwrap();
    assert_eq!(yard.cleans().await, 0);
    assert!(at.exists());
    fs::remove_file(&object).unwrap();
    yard.removes(1, unread).await.unwrap();
    assert!(!at.exists() && yard.cleaned(1));
}

#[tokio::test]
async fn what_its_agents_wrote_beside_its_worktree_holds_a_folder_and_a_sandboxs_placeholders_do_not()
 {
    let yard = Yard::new();
    let (pay, plain) = (yard.task(1, "pay"), yard.task(2, "plain"));
    write(&pay.parent().unwrap().join("notes.md"), "notes\n");
    let beside = plain.parent().unwrap();
    write(&beside.join(".bashrc"), "");
    fs::create_dir_all(beside.join(".aws")).unwrap();
    write(&beside.join(".codex/state.json"), "{}");
    stays_until_told(&yard, 1, &pay, held(FolderHold::Uncommitted, Some(1))).await;
    // Removed by hand, whole; the other went as Althar cleaned up.
    assert!(!pay.parent().unwrap().exists());
    assert!(!beside.exists());
    assert!(yard.cleaned(2));
}

/// Git answers for the folder above, whose files are all committed: the TypeScript takes the worktree for clean.
#[tokio::test]
async fn a_folder_git_answers_for_from_above_is_held_as_one_it_cannot_read() {
    let yard = Yard::new();
    let at = yard.task(1, "pay");
    write(&at.join("work.md"), "work\n");
    fs::remove_file(at.join(".git")).unwrap();
    repository(&yard.trees);
    write(&yard.trees.join(".gitignore"), "work.md\n");
    git(&yard.trees, &["add", "-A"]);
    git(&yard.trees, &["commit", "-q", "-m", "All"]);
    stays_until_told(&yard, 1, &at, held(FolderHold::Unreadable, None)).await;
    // What is above it isn't the task's.
    assert!(yard.trees.join("README.md").exists());
}

/// A clone made where the worktree was, clean, with a commit that is nowhere else.
#[tokio::test]
async fn another_checkout_in_a_worktrees_place_goes_only_by_hand() {
    let yard = Yard::new();
    let at = yard.task(1, "pay");
    let start = git(&at, &["rev-parse", "HEAD"]);
    fs::remove_dir_all(&at).unwrap();
    repository(&at);
    git(&at, &["commit", "-q", "--allow-empty", "-m", "Only here"]);
    stays_until_told(&yard, 1, &at, held(FolderHold::Unreadable, None)).await;
    // Its branch is as it was.
    assert_eq!(git(&yard.repo, &["rev-parse", "althar/pay"]), start);
}

#[tokio::test]
async fn what_a_submodule_holds_that_is_nowhere_else_holds_a_folder() {
    let yard = Yard::new();
    let library = yard.home.root().join("library");
    repository(&library);
    let library = fs::canonicalize(library).unwrap();
    git(
        &yard.repo,
        &["submodule", "add", "-q", named(&library), "lib"],
    );
    // Git is told to say nothing of what is in it.
    let ignored = ["config", "-f", ".gitmodules", "submodule.lib.ignore", "all"];
    git(&yard.repo, &ignored);
    git(&yard.repo, &["commit", "-q", "-a", "-m", "A library"]);
    let at = yard.task(1, "pay");
    git(&at, &["submodule", "update", "-q", "--init"]);
    assert_eq!(yard.holds(1).await, None);
    write(&at.join("lib/draft.md"), "draft\n");
    yard.home.clock.advance(Duration::from_secs(3600)).await;
    assert_eq!(yard.cleans().await, 0);
    assert!(!yard.cleaned(1));
    assert_eq!(yard.holds(1).await, held(FolderHold::Uncommitted, Some(1)));
    fs::remove_file(at.join("lib/draft.md")).unwrap();
    git(
        &at.join("lib"),
        &["commit", "-q", "--allow-empty", "-m", "Not pushed"],
    );
    git(&at, &["add", "--force", "lib"]);
    git(&at, &["commit", "-q", "-m", "The library’s"]);
    // What was measured is measured again once it is old.
    yard.home.clock.advance(Duration::from_secs(3600)).await;
    stays_until_told(&yard, 1, &at, held(FolderHold::Unpushed, Some(1))).await;
    assert!(yard.kept(1).is_some());
}

/// Its folder holds another task's, as one made by hand inside it: neither goes with the other.
#[tokio::test]
async fn a_folder_with_another_tasks_in_it_stays() {
    let yard = Yard::new();
    let at = yard.task(1, "pay");
    let inner = at.join("inner");
    git(
        &yard.repo,
        &["worktree", "add", "-q", "-b", "althar/inner", named(&inner)],
    );
    yard.record(2, "inner", &inner, "write");
    yard.sql("UPDATE tasks SET state = 'open', settled_at = NULL WHERE slug = 'inner'");
    write(&inner.join("work.md"), "work\n");
    assert_eq!(yard.cleans().await, 0);
    yard.removes(1, None).await.unwrap();
    assert!(!yard.cleaned(1));
    assert!(inner.join("work.md").exists());
}

/// Deleted by hand with its head on no branch: the commit is only in git's record of the worktree.
#[tokio::test]
async fn a_folder_deleted_by_hand_keeps_the_commit_only_its_record_has() {
    let yard = Yard::new();
    let at = yard.task(1, "pay");
    git(&at, &["checkout", "-q", "--detach"]);
    git(
        &at,
        &["commit", "-q", "--allow-empty", "-m", "On no branch"],
    );
    let head = git(&at, &["rev-parse", "HEAD"]);
    // The person's own, on a disk that isn't here now: never forgotten with it.
    let away = yard.home.root().join("disk/theirs");
    git(
        &yard.repo,
        &["worktree", "add", "-q", "--detach", named(&away)],
    );
    fs::rename(away.parent().unwrap(), yard.home.root().join("unplugged")).unwrap();
    fs::remove_dir_all(&at).unwrap();
    assert_eq!(yard.cleans().await, 0);
    assert!(yard.cleaned(1));
    assert_eq!(yard.kept(1), Some(head));
    let left = git(&yard.repo, &["worktree", "list"]);
    assert!(left.contains("theirs") && !left.contains("pay"), "{left}");
}

/// The disk its worktrees are on isn't here: its folder isn't one deleted by hand.
#[tokio::test]
async fn a_folder_off_with_its_disk_is_not_listed_or_marked() {
    let yard = Yard::new();
    yard.task(1, "pay");
    let away = yard.home.root().join("away");
    fs::rename(&yard.trees, &away).unwrap();
    assert_eq!(yard.cleanup.list().await.unwrap().folders.len(), 0);
    assert_eq!(yard.cleans().await, 0);
    assert!(!yard.cleaned(1));
}

#[tokio::test]
async fn a_folder_whose_last_commit_cannot_be_kept_stays_and_is_counted() {
    let yard = Yard::new();
    let at = yard.task(1, "pay");
    // What the ref would be kept as is taken by one in a folder of its name.
    let taken = format!("{KEPT}{}/taken", id("ws", 1));
    git(&yard.repo, &["update-ref", &taken, "HEAD"]);
    assert_eq!(yard.cleans().await, 1);
    assert!(at.join("README.md").exists());
    assert!(!yard.cleaned(1));
}

/// A task's folder a removal stopped half way through, as one that can't delete a folder in it does: whoever may do anything
/// deletes it all the same, so for them it is left as that would leave it. Its last commit, and how to let the rest go.
async fn stopped_half_way(yard: &Yard, at: &Path) -> (String, PathBuf) {
    write(&at.join("kept/one.md"), "one\n");
    git(at, &["add", "-A"]);
    git(at, &["commit", "-q", "-m", "One"]);
    let head = git(at, &["rev-parse", "HEAD"]);
    fs::set_permissions(at.join("kept"), fs::Permissions::from_mode(0o555)).unwrap();
    let aside = at.with_file_name(".repo.althar-removed");
    assert_eq!(at.file_name().unwrap(), "repo");
    if fs::write(at.join("kept/probe"), "").is_ok() {
        // The commit is kept, the folder aside and git's record of it gone; then some of it deleted, `.git` first.
        git(
            at,
            &["update-ref", &format!("{KEPT}{}", id("ws", 1)), &head],
        );
        fs::rename(at, &aside).unwrap();
        git(&yard.repo, &["worktree", "remove", named(at)]);
        fs::remove_file(aside.join(".git")).unwrap();
    } else {
        assert_eq!(yard.cleans().await, 1);
    }
    assert!(!at.exists() && aside.join("kept/one.md").exists());
    assert!(!yard.cleaned(1));
    assert_eq!(yard.kept(1), Some(head.clone()));
    let listed = git(&yard.repo, &["worktree", "list", "--porcelain"]);
    assert!(!listed.contains(named(at)), "{listed}");
    (head, aside)
}

fn let_go(aside: &Path) {
    fs::set_permissions(aside.join("kept"), fs::Permissions::from_mode(0o755)).unwrap();
}

#[tokio::test]
async fn a_removal_that_stopped_half_way_is_finished_the_next_time() {
    let yard = Yard::new();
    let at = yard.task(1, "pay");
    let (head, aside) = stopped_half_way(&yard, &at).await;
    // What is left is nobody's: it holds nothing, and is counted with the folder.
    let listed = yard.cleanup.list().await.unwrap().folders;
    assert_eq!(listed.len(), 1);
    assert!(listed[0].held.is_none(), "{:?}", listed[0].held);
    let_go(&aside);
    assert_eq!(yard.cleans().await, 0);
    assert!(!aside.exists() && !at.parent().unwrap().exists() && yard.cleaned(1));
    assert_eq!(yard.kept(1), Some(head));
}

#[tokio::test]
async fn what_somebody_put_where_a_half_removed_folder_was_is_theirs() {
    let yard = Yard::new();
    let at = yard.task(1, "pay");
    let (_, aside) = stopped_half_way(&yard, &at).await;
    write(&at.join("theirs.md"), "theirs\n");
    let_go(&aside);
    assert_eq!(yard.cleans().await, 0);
    assert!(at.join("theirs.md").exists() && !yard.cleaned(1));
}

#[tokio::test]
async fn a_folder_that_cannot_be_moved_aside_stays_whole_and_goes_the_next_time() {
    let yard = Yard::new();
    let at = yard.task(1, "pay");
    let around = at.parent().unwrap().to_owned();
    let lock = |mode| fs::set_permissions(&around, fs::Permissions::from_mode(mode)).unwrap();
    lock(0o555);
    // Nothing keeps whoever may do anything from moving it: only an ordinary user sees this.
    if fs::write(around.join("probe"), "").is_ok() {
        return;
    }
    assert_eq!(yard.cleans().await, 1);
    assert!(at.join("README.md").exists() && !yard.cleaned(1));
    assert_eq!(git(&at, &["status", "--porcelain"]), "");
    lock(0o755);
    assert_eq!(yard.cleans().await, 0);
    assert!(!at.exists() && yard.cleaned(1));
}

#[tokio::test]
async fn a_link_to_a_worktree_somewhere_else_is_held() {
    let yard = Yard::new();
    let at = yard.task(1, "pay");
    let elsewhere = yard.home.root().join("elsewhere");
    fs::rename(&at, &elsewhere).unwrap();
    git(&yard.repo, &["worktree", "repair", named(&elsewhere)]);
    std::os::unix::fs::symlink(&elsewhere, &at).unwrap();
    stays_until_told(&yard, 1, &at, held(FolderHold::Unreadable, None)).await;
    assert!(elsewhere.join("README.md").exists());
}

#[tokio::test]
async fn a_review_copy_goes_with_its_folder_only_as_the_worktree_it_is() {
    let yard = Yard::new();
    let (pay, plain) = (yard.task(1, "pay"), yard.task(2, "plain"));
    let copy = review_copy_of(&pay);
    git(
        &yard.repo,
        &["worktree", "add", "-q", "--detach", named(&copy)],
    );
    git(
        &copy,
        &["commit", "-q", "--allow-empty", "-m", "As it stood"],
    );
    let stood = git(&copy, &["rev-parse", "HEAD"]);
    // Somebody's folder, where the other's would be.
    let theirs = review_copy_of(&plain);
    write(&theirs.join("theirs.md"), "theirs\n");
    assert_eq!(yard.cleans().await, 1);
    assert!(!copy.exists() && !copy.parent().unwrap().exists());
    let kept = format!("{KEPT}{}-review", id("ws", 1));
    assert_eq!(git(&yard.repo, &["rev-parse", &kept]), stood);
    assert!(theirs.join("theirs.md").exists() && plain.exists());
    assert!(yard.cleaned(1) && !yard.cleaned(2));
}

#[tokio::test]
async fn commits_made_in_a_copy_meant_to_be_read_hold_it() {
    let yard = Yard::new();
    let at = yard.trees.join("meridian/look/repo");
    fs::create_dir_all(at.parent().unwrap()).unwrap();
    let (from, to) = (named(&yard.repo).to_owned(), named(&at).to_owned());
    git(&yard.repo, &["clone", "-q", "--no-hardlinks", &from, &to]);
    write(&at.join(".git/althar-read-copy"), "");
    yard.record(1, "look", &at, "read");
    git(&at, &["commit", "-q", "--allow-empty", "-m", "Only here"]);
    stays_until_told(&yard, 1, &at, held(FolderHold::Unpushed, Some(1))).await;
}

fn low(_: &Path) -> Option<Disk> {
    Some(Disk {
        total: 100,
        free: 5,
        used: 95,
    })
}

fn unknown(_: &Path) -> Option<u64> {
    None
}

fn one_device(_: &Path) -> Option<u64> {
    Some(1)
}

/// Settled a moment ago, its wait isn't up: it goes for room only on the disk that is low.
#[tokio::test]
async fn folders_go_before_their_wait_only_where_the_disk_known_to_be_low_is_theirs() {
    for (device, goes) in [
        (one_device as fn(&Path) -> Option<u64>, true),
        (unknown, false),
    ] {
        let yard = Yard::on(Disks { disk: low, device });
        let at = yard.task(1, "pay");
        yard.sql("UPDATE tasks SET settled_at = '2026-11-02T08:59:00.000Z'");
        yard.sql(&format!(
            "INSERT INTO settings (key, value, updated_at) VALUES ('folder_wait', 'month', '{LONG_AGO}')"
        ));
        yard.cleanup.sweep().await.unwrap();
        assert_eq!(at.exists(), !goes);
        assert_eq!(yard.cleaned(1), goes);
    }
}

#[tokio::test]
async fn one_opened_today_waits_and_never_takes_none() {
    let yard = Yard::new();
    let (opened, old) = (yard.task(1, "pay"), yard.task(2, "plain"));
    yard.sql("UPDATE tasks SET opened_at = '2026-11-02T08:00:00.000Z' WHERE slug = 'pay'");
    assert_eq!(yard.holds(1).await, held(FolderHold::Opened, None));
    yard.cleanup.set_wait(FolderWait::Never).await.unwrap();
    yard.home.background.settled().await;
    yard.cleanup.sweep().await.unwrap();
    assert!(opened.exists() && old.exists());
    yard.cleanup.set_wait(FolderWait::Day).await.unwrap();
    yard.home.background.settled().await;
    assert!(opened.exists() && !old.exists());
}

#[tokio::test]
async fn a_removed_projects_folders_are_held_back_from_the_sweep_alone() {
    let yard = Yard::new();
    let at = yard.task(1, "pay");
    yard.sql(&format!("UPDATE projects SET archived_at = '{LONG_AGO}'"));
    yard.cleanup.sweep().await.unwrap();
    assert!(at.exists() && !yard.cleaned(1));
    assert_eq!(yard.cleans().await, 0);
    assert!(!at.exists() && yard.cleaned(1));
}

/// Its lead's work still on its worker comes into its folder: it goes only once that isn't so, whoever asks, and isn't listed till then.
#[tokio::test]
async fn one_whose_worker_still_has_work_of_it_stays() {
    let yard = Yard::new();
    let at = yard.task(1, "pay");
    let keeps = |why| *yard.kept.lock().unwrap() = Some((at.clone(), why));
    for (why, says) in [
        (None, NotInWorkspaceWhy::Push),
        (Some(Behind::Kept), NotInWorkspaceWhy::Kept),
    ] {
        keeps(why);
        yard.cleanup.sweep().await.unwrap();
        assert_eq!(yard.cleans().await, 0);
        let ActError::Refused(code) = yard.removes(1, None).await.unwrap_err() else {
            panic!("a refusal by its code")
        };
        let refused = ErrorCode::NotInWorkspace {
            why: says,
            name: "hermes-box".to_owned(),
            said: None,
        };
        assert_eq!(*code, refused);
        assert!(yard.cleanup.list().await.unwrap().folders.is_empty());
        assert!(at.exists() && !yard.cleaned(1));
    }
    // What went with it there, nothing brings back: the folder goes as any does.
    keeps(Some(Behind::Lost));
    yard.cleanup.sweep().await.unwrap();
    assert!(!at.exists() && yard.cleaned(1));
}
