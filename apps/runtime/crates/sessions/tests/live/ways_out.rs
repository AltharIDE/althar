//! A session that starts or ends where something goes wrong beside it: Althar quits, the disk is full, a start breaks down,
//! a stop comes at the same moment. Nothing the person said is lost, no agent is left running, and nobody waits for ever.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_agents::connection::McpServer;
use althar_agents::connection::ServerNotice;
use althar_agents::processes::child_environment;
use althar_agents::system::Variables;
use althar_kit::background::Latch;
use althar_kit::background::Scope;
use althar_rt_place::agents::tools::HeldSkills;
use althar_rt_place::policy::permissions::Reach;
use althar_rt_sessions::sessions::Asked;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::ports::{Bare, ForSession, GivenSkills, Outfit};
use althar_rt_store::ActError;
use althar_rt_store::live::LiveEvent;
use althar_rt_store::live::TurnStopper;
use futures_util::future::{BoxFuture, FutureExt as _, join, ready};
use serde_json::json;

use crate::common::support::home::THREAD;
use crate::support::{COORDINATOR, Runtime, asked, is_there, message, runs, until};
use crate::turns::at_work;

const SESSIONS: &str = "SELECT agent_id, state FROM provider_sessions ORDER BY rowid";
const PROCESSES: &str =
    "SELECT state, pid IS NOT NULL, ended_at IS NOT NULL FROM processes ORDER BY rowid";
const INPUTS: &str = "SELECT body, state FROM user_inputs ORDER BY rowid";
const NOTICES: &str =
    "SELECT json_extract(content, '$.title'), json_extract(content, '$.description')
    FROM thread_items WHERE kind = 'notice' ORDER BY rowid";
/// How long what waits for nothing takes at most.
const SOON: Duration = Duration::from_secs(10);

/// Skills for every session, and the folders of those thrown away.
#[derive(Default)]
pub struct WithSkills(pub Mutex<Vec<String>>);

impl Outfit for WithSkills {
    fn skills<'a>(
        &'a self,
        session: ForSession<'a>,
        _: BTreeSet<String>,
    ) -> BoxFuture<'a, Result<Option<GivenSkills>, String>> {
        let folder = format!("skills of {}", session.agent.id).into();
        let given = GivenSkills {
            folder,
            ..GivenSkills::default()
        };
        ready(Ok(Some(given))).boxed()
    }

    fn skills_over<'a>(&'a self, skills: &'a GivenSkills) -> BoxFuture<'a, ()> {
        let folder = skills.folder.to_string_lossy().into_owned();
        self.0.lock().unwrap().push(folder);
        ready(()).boxed()
    }

    fn held_skills<'a>(&'a self, session: ForSession<'a>) -> BoxFuture<'a, HeldSkills> {
        Bare.held_skills(session)
    }

    fn servers<'a>(
        &'a self,
        session: ForSession<'a>,
        theirs: bool,
        web: bool,
    ) -> BoxFuture<'a, Vec<McpServer>> {
        Bare.servers(session, theirs, web)
    }

    fn server_said(&self, _: &ServerNotice, _: &str) {}

    fn reach<'a>(
        &'a self,
        project_id: &'a str,
        task_id: Option<&'a str>,
    ) -> BoxFuture<'a, Option<Reach>> {
        Bare.reach(project_id, task_id)
    }
}

fn failed(error: &SessionError) -> &str {
    match error {
        SessionError::Failed(failed) => &failed.summary,
        SessionError::Act(error) => panic!("{error}"),
    }
}

impl Runtime {
    /// Has every fact recorded from here on meet a full disk, or no more.
    async fn disk_full(&self, full: bool) {
        // The store's own writer, and only it, has no room for what a fact brings with it.
        let sql = if full {
            "CREATE TEMP TABLE room (bytes BLOB); PRAGMA temp.max_page_count = 8;
             CREATE TEMP TRIGGER no_room AFTER INSERT ON main.record_events
             BEGIN INSERT INTO room VALUES (zeroblob(1000000)); END;"
        } else {
            "DROP TRIGGER no_room; DROP TABLE room;"
        };
        let done = self.home.ledger.write(None, move |writing| {
            writing.read(|connection| {
                Ok::<_, ActError>(
                    connection
                        .execute_batch(sql)
                        .map_err(althar_rt_store::ReadError::from)?,
                )
            })
        });
        done.await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_message_whose_agent_was_starting_as_althar_quit_is_carried_on() {
    let runtime = Runtime::start().await;
    runtime.sends(message(THREAD, "Fix it")).await;
    let silent = ("sleep".to_owned(), vec!["98441".to_owned()]);
    runtime.now.agents.says(|says| says.instead = Some(silent));
    let sessions = runtime.sessions().clone();
    let starting = tokio::spawn(async move { sessions.start(asked("codex")).await });
    until("it is started", || is_there("98441")).await;
    let runtime = runtime.restart().await;
    assert!(starting.await.unwrap().unwrap_err().error.is_stopped());
    assert!(!is_there("98441"));
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","queued"]]"#);
    assert_eq!(runtime.rows(NOTICES), "[]");

    runtime.sessions().recover_queued();
    runtime.turns(1).await;
    runtime.settled().await;
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","delivered"]]"#);
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","failed"],["codex","active"]]"#
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_start_the_person_stopped_is_not_carried_on() {
    let runtime = Runtime::start().await;
    runtime.sends(message(THREAD, "Fix it")).await;
    let silent = ("sleep".to_owned(), vec!["98442".to_owned()]);
    runtime.now.agents.says(|says| says.instead = Some(silent));
    let sessions = runtime.sessions().clone();
    let starting = tokio::spawn(async move { sessions.start(asked("codex")).await });
    until("it is started", || is_there("98442")).await;
    runtime
        .sessions()
        .stop(THREAD, TurnStopper::Person)
        .await
        .unwrap();
    assert!(starting.await.unwrap().is_err());
    let runtime = runtime.restart().await;
    runtime.sessions().recover_queued();
    runtime.settled().await;
    assert_eq!(runtime.rows(SESSIONS), r#"[["codex","failed"]]"#);
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","queued"]]"#);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn quitting_stops_what_runs_beside_a_start_that_takes_its_time() {
    let runtime = Runtime::start().await;
    runtime.lead().await;
    let pid = runtime.sessions().on(THREAD).unwrap().process.clone();
    let slow = Arc::new(Latch::default());
    let held = Some(slow.clone());
    runtime.now.agents.says(|says| says.held = held);
    let coordinator = Asked {
        thread_id: COORDINATOR.to_owned(),
        ..asked("claude-code")
    };
    let sessions = runtime.sessions().clone();
    let starting = tokio::spawn(async move { sessions.start(coordinator).await });
    until("the coordinator's begins", || {
        runtime.rows(SESSIONS).contains("starting")
    })
    .await;
    let sessions = runtime.sessions().clone();
    let quitting = tokio::spawn(async move { sessions.stop_all(Scope::new().over().await).await });
    until("the lead's end is recorded", || {
        runtime.rows(SESSIONS) == r#"[["codex","completed"],["claude-code","starting"]]"#
    })
    .await;
    assert!(!runs(pid.unwrap().pid) && !quitting.is_finished());
    slow.open();
    quitting.await.unwrap();
    assert!(starting.await.unwrap().is_err());
    assert!(runtime.sessions().all().is_empty());
}

#[tokio::test]
async fn a_stop_that_comes_before_a_start_has_begun_calls_it_off() {
    let runtime = Runtime::start().await;
    // On one thread: the start is asked for first, and none of its work is done until both have been asked.
    let (started, stopped) = join(
        runtime.sessions().start(asked("codex")),
        runtime.sessions().stop(THREAD, TurnStopper::Person),
    )
    .await;
    assert!(started.unwrap_err().error.is_stopped());
    stopped.unwrap();
    assert!(runtime.sessions().on(THREAD).is_none());
    assert_eq!(runtime.rows(SESSIONS), "[]");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_workspace_without_workers_starts_no_lead_on_one_and_says_so() {
    let runtime = Runtime::start().await;
    let on_a_worker = r#"
        PRAGMA foreign_keys = 0;
        INSERT INTO task_plans (id, project_id, task_id, workflow_version_id, parameters, proposed_by_actor_id, state, proposed_at, decided_at)
        VALUES ('plan_00000000000000000000000000000001', 'proj_00000000000000000000000000000001', 'task_00000000000000000000000000000001',
          'wfv_1', '{"workerId":"worker_1"}', 'act_00000000000000000000000000000001', 'accepted', '2026-11-02T08:59:10.000Z', '2026-11-02T08:59:10.000Z');
        INSERT INTO threads (id, project_id, kind, task_id, execution_id, node_key, created_at) VALUES
          ('thr_00000000000000000000000000000009', 'proj_00000000000000000000000000000001', 'step', 'task_00000000000000000000000000000001', 'exec_00000000000000000000000000000001', 'review', '2026-11-02T08:59:20.000Z');
    "#;
    runtime.home.beside.execute_batch(on_a_worker).unwrap();
    let why = "Codex wouldn't start: This agent or task can’t run on a worker.";
    let refused = runtime.sessions().start(asked("codex")).await.unwrap_err();
    assert_eq!((failed(&refused.error), refused.said), (why, true));
    let lead = format!(r#"["Codex couldn't start.","{why}"]"#);
    assert_eq!(runtime.rows(NOTICES), format!("[{lead}]"));

    // Its reviewer reads the work here instead, where this one's copy of it was never made.
    let review = Asked {
        thread_id: "thr_00000000000000000000000000000009".to_owned(),
        ..asked("codex")
    };
    runtime.sessions().start(review).await.unwrap_err();
    let here = r#"["Reviewing on the workspace, not on Linux worker rker_1.","This workspace can’t start a reviewer on a worker."]"#;
    let said = runtime.rows(NOTICES);
    assert!(said.starts_with(&format!("[{lead},{here},")), "{said}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_leads_git_works_with_all_it_is_started_with() {
    let runtime = Runtime::start().await;
    runtime.lead().await;
    let spec = runtime.now.agents.says(|says| says.reached[0].clone());
    let git = |args: &[&str]| {
        let mut git = std::process::Command::new("git");
        git.args(args).current_dir(runtime.home.folder.join("app"));
        git.envs(spec.env.iter());
        let done = git.output().unwrap();
        let said = |bytes| String::from_utf8_lossy(bytes).trim().to_owned();
        assert!(done.status.success(), "{}", said(&done.stderr));
        said(&done.stdout)
    };
    assert_eq!(git(&["branch", "--show-current"]), "althar/fix-the-total");
    assert_eq!(git(&["config", "branch.autoSetupMerge"]), "false");
    // Althar's guard is among it.
    assert!(git(&["config", "core.hooksPath"]).contains("althar"));
    assert_eq!(spec.env.get("GIT_TERMINAL_PROMPT"), Some("0"));
}

/// The task as a review of a stranger's pull request, whose code its lead only reads.
const A_REVIEW: &str = r##"
PRAGMA foreign_keys = 0;
UPDATE folders SET access = 'read';
INSERT INTO external_links (id, project_id, task_id, connection_id, product, kind, external_id, ref, key, url, snapshot, created_at, updated_at)
VALUES ('xlink_00000000000000000000000000000001', 'proj_00000000000000000000000000000001', 'task_00000000000000000000000000000001', 'conn_1',
  'github', 'review', 'x1', '12', '#12', 'https://github.com/acme/app/pull/12',
  '{"repository":["acme","app"],"number":12,"url":"https://github.com/acme/app/pull/12","title":"Fix it","author":"someone","member":false,
    "fork":["someone","app"],"outside":true,"head":"cccccccccccccccccccccccccccccccccccccccc","base":"main",
    "baseCommit":"cccccccccccccccccccccccccccccccccccccccc","additions":1,"deletions":1,"changedFiles":1,
    "words":{"noun":"pull request","short":"PR","prefix":"#"}}',
  '2026-11-02T08:59:31.000Z', '2026-11-02T08:59:31.000Z');
"##;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_sign_in_reaches_an_agent_that_reviews_a_strangers_change() {
    // What signs the person in where Althar is started, as a shell's profile leaves it.
    let own = [
        "GH_TOKEN",
        "GH_ENTERPRISE_TOKEN",
        "GITHUB_TOKEN",
        "GITLAB_TOKEN",
        "GITLAB_ACCESS_TOKEN",
        "GLAB_TOKEN",
        "SSH_AUTH_SOCK",
        "GIT_ASKPASS",
        "GIT_SSH",
        "GIT_SSH_COMMAND",
        "GH_CONFIG_DIR",
        "GLAB_CONFIG_DIR",
    ];
    let althars = Variables::from_iter(own.map(|name| (name, "made-up-for-a-test")));
    let given = |runtime: &Runtime| {
        let spec = runtime.now.agents.says(|says| says.reached[0].clone());
        let env = child_environment(&spec, &althars);
        let reached = |name: &&str| env.get(name) == Some("made-up-for-a-test");
        own.iter().filter(|name| reached(name)).count()
    };
    let runtime = Runtime::start().await;
    runtime.home.beside.execute_batch(A_REVIEW).unwrap();
    runtime.lead().await;
    assert_eq!(given(&runtime), 0);
    // A task's own lead works with the person's sign-ins (ADR-097).
    let runtime = Runtime::start().await;
    runtime.lead().await;
    assert_eq!(given(&runtime), own.len());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_waits_for_no_room_on_the_disk() {
    let runtime = Runtime::start().await;
    runtime.script.then("lead", json!([{ "say": "Ready." }]));
    runtime.lead().await;
    runtime.turns(1).await;
    runtime.script.then("lead", json!([{ "steered": "takes" }]));
    runtime.say("Fix it").await;
    at_work(&runtime, 2).await;
    let pid = runtime.sessions().on(THREAD).unwrap().process.clone();
    runtime.now.said.clear();
    runtime.disk_full(true).await;

    let stopping = runtime.as_time_goes(runtime.sessions().stop(THREAD, TurnStopper::Person));
    tokio::time::timeout(SOON, stopping).await.unwrap().unwrap();
    assert!(!runs(pid.unwrap().pid));
    assert!(runtime.sessions().on(THREAD).is_none());
    let said = runtime.now.said.clear();
    let ended = |one: &LiveEvent| matches!(one, LiveEvent::SessionEnded(_));
    assert_eq!(said.iter().filter(|one| ended(one)).count(), 1);
    // The record has none of it yet, and takes it all, its turn's end first, once there is room.
    assert_eq!(runtime.rows(SESSIONS), r#"[["codex","active"]]"#);
    runtime.disk_full(false).await;
    runtime
        .as_time_goes(until("its end is recorded", || {
            runtime.rows(SESSIONS) == r#"[["codex","completed"]]"#
        }))
        .await;
    let order = "SELECT type FROM record_events WHERE type IN ('turn_delivery.interrupted', 'turn_delivery.failed', 'provider_session.completed') ORDER BY sequence";
    assert_eq!(
        runtime.rows(order),
        r#"[["turn_delivery.interrupted"],["provider_session.completed"]]"#
    );
    runtime.settled().await;
    let said = runtime.now.said.clear();
    assert_eq!(said.iter().filter(|one| ended(one)).count(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_start_that_breaks_down_is_recorded_as_one_that_failed() {
    let skills = Arc::new(WithSkills::default());
    let runtime = Runtime::with(skills.clone()).await;
    let broken = Some("made up for a test".to_owned());
    runtime.now.agents.says(|says| says.panics = broken);
    let start = runtime.sessions().start(asked("codex")).await.unwrap_err();
    assert!(!start.error.is_stopped());
    let why = "Something went wrong in Althar as it started the agent.";
    assert_eq!((failed(&start.error), start.said), (why, true));
    runtime.settled().await;
    assert_eq!(runtime.rows(SESSIONS), r#"[["codex","failed"]]"#);
    assert_eq!(runtime.rows(NOTICES), r#"[["Codex couldn't start.",null]]"#);
    // What was laid out for it is thrown away, though nothing of the start was there to do it.
    assert_eq!(*skills.0.lock().unwrap(), ["skills of codex"]);
    // Its thread is free again.
    runtime.now.agents.says(|says| says.panics = None);
    runtime.lead().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agent_whose_process_cannot_be_recorded_is_not_left_running() {
    let skills = Arc::new(WithSkills::default());
    let runtime = Runtime::with(skills.clone()).await;
    let refused = "CREATE TRIGGER refuses BEFORE UPDATE OF pid ON processes
        BEGIN SELECT RAISE(ABORT, 'made up for a test'); END";
    runtime.home.beside.execute_batch(refused).unwrap();
    let silent = ("sleep".to_owned(), vec!["98443".to_owned()]);
    runtime.now.agents.says(|says| says.instead = Some(silent));
    let starting = runtime.sessions().start(asked("codex"));
    let failed = tokio::time::timeout(SOON, starting).await.unwrap();
    let failed = failed.unwrap_err();
    assert!(failed.error.to_string().contains("made up for a test"));
    assert!(!is_there("98443"));
    runtime.settled().await;
    assert_eq!(runtime.rows(SESSIONS), r#"[["codex","failed"]]"#);
    assert_eq!(runtime.rows(PROCESSES), r#"[["unknown",0,1]]"#);
    assert_eq!(*skills.0.lock().unwrap(), ["skills of codex"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agent_slow_to_answer_is_found_by_the_next_launch() {
    let runtime = Runtime::start().await;
    let silent = ("sleep".to_owned(), vec!["98444".to_owned()]);
    runtime.now.agents.says(|says| says.instead = Some(silent));
    let sessions = runtime.sessions().clone();
    let starting = tokio::spawn(async move { sessions.start(asked("codex")).await });
    until("its process is recorded", || {
        runtime.rows(PROCESSES) == r#"[["running",1,0]]"#
    })
    .await;
    let pid = "SELECT pid FROM processes";
    let pid: u32 = (runtime.home.beside)
        .query_row(pid, [], |row| row.get(0))
        .unwrap();
    assert!(runs(pid));
    // The store as a runtime killed now leaves it.
    let left = runtime.home.as_it_stands();
    let launch = althar_rt_store::Launch::begin(&left.ledger, "0.0.0-test", "Host").await;
    launch.unwrap();
    assert!(!runs(pid));
    let state = "SELECT state FROM processes";
    assert_eq!(left.said(&left.read(state)).text(), r#"[["killed"]]"#);
    runtime
        .sessions()
        .stop(THREAD, TurnStopper::Person)
        .await
        .unwrap();
    assert!(starting.await.unwrap().is_err());
}
