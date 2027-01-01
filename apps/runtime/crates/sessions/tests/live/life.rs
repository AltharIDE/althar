//! A session's life: started, stopped, lost, called off as it starts, and what a restart finds.

use althar_kit::background::Latch;
use althar_kit::background::Scope;
use althar_rt_sessions::sessions::Asked;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::ports::{Further, Onward, Route};
use althar_rt_store::live::LiveEvent;
use althar_rt_store::live::TurnStopper;
use std::sync::Arc;

use crate::common::support::home::{SESSION, THREAD};
use crate::support::{COORDINATOR, Runtime, asked, fake_agent, is_there, runs, until};

const SESSIONS: &str =
    "SELECT agent_id, state, model, effort FROM provider_sessions ORDER BY rowid";
const FACTS: &str = "SELECT type, payload FROM record_events WHERE aggregate_type = 'provider_session' ORDER BY rowid";
const PROCESSES: &str =
    "SELECT purpose, state, exit_code, signal, ended_at IS NOT NULL FROM processes ORDER BY rowid";
const NOTICES: &str = "SELECT json_extract(content, '$.title'), json_extract(content, '$.description'), provider_session_id
    FROM thread_items WHERE kind = 'notice' ORDER BY rowid";

fn said(error: &SessionError) -> &str {
    match error {
        SessionError::Failed(failed) => &failed.summary,
        SessionError::Act(error) => panic!("{error}"),
    }
}

fn onward(agent_id: &str, model: Option<&str>) -> Onward {
    Onward {
        agent_id: agent_id.to_owned(),
        account_id: None,
        model: model.map(str::to_owned),
        off: false,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lead_is_started_recorded_and_stopped() {
    let runtime = Runtime::start().await;
    let session = runtime.lead().await;
    let running = runtime.sessions().on(THREAD).unwrap();
    assert_eq!(running.session_id, session);
    let pid = running.process.as_ref().unwrap().pid;
    assert!(runs(pid));
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","active","small","medium"]]"#
    );
    assert_eq!(
        runtime.rows(PROCESSES),
        r#"[["agent","running",null,null,0]]"#
    );
    match runtime.now.said.take().await.unwrap() {
        LiveEvent::SessionStarted {
            thread_id,
            session_id,
            agent_id,
            model,
        } => {
            assert_eq!((thread_id.as_str(), session_id), (THREAD, session));
            assert_eq!(
                (agent_id.as_str(), model.as_deref()),
                ("codex", Some("small"))
            );
        }
        other => panic!("{other:?}"),
    }
    // It works where the task does, and is given Althar's tools and nothing else.
    let asked_with = runtime.script.played().sessions[0].clone();
    assert_eq!(
        asked_with["cwd"],
        runtime.home.folder.join("app").to_string_lossy().as_ref()
    );
    assert_eq!(asked_with["mcpServers"][0]["name"], "althar");
    assert_eq!(asked_with["mcpServers"].as_array().unwrap().len(), 1);

    let again = runtime.sessions().start(asked("codex")).await.unwrap_err();
    assert_eq!(again.error.to_string(), "refused: SessionRunning");
    assert!(!again.said);

    runtime
        .sessions()
        .stop(THREAD, TurnStopper::Person)
        .await
        .unwrap();
    assert!(runtime.sessions().on(THREAD).is_none());
    assert!(!runs(pid));
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","completed","small","medium"]]"#
    );
    assert_eq!(
        runtime.rows(PROCESSES),
        r#"[["agent","killed",null,"SIGTERM",1]]"#
    );
    assert_eq!(
        runtime.rows(FACTS),
        concat!(
            r#"[["provider_session.starting","{\"agentId\":\"codex\",\"accountId\":\"acc#1\"}"],"#,
            r#"["provider_session.active","{\"externalSessionId\":\"fake-1\",\"mode\":\"ask\"}"],"#,
            r#"["provider_session.stop_requested","{\"state\":\"completed\",\"reason\":\"stopped\",\"stoppedBy\":\"person\"}"],"#,
            r#"["provider_session.completed","{\"stop\":{\"signal\":\"SIGTERM\",\"survivors\":false},\"reason\":\"stopped\"}"]]"#,
        )
    );
    // Asked for, it says nothing in the thread.
    assert_eq!(runtime.rows(NOTICES), "[]");
    let none = runtime
        .sessions()
        .stop(THREAD, TurnStopper::Person)
        .await
        .unwrap_err();
    assert_eq!(none.to_string(), "refused: NoSession");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lead_whose_process_dies_is_lost_and_starts_again() {
    let runtime = Runtime::start().await;
    runtime.lead().await;
    // Its first turn, which it is briefed in, is over: it dies at rest.
    runtime.turns(1).await;
    let running = runtime.sessions().on(THREAD).unwrap();
    let pid = running.process.as_ref().unwrap().pid;
    let killed = std::process::Command::new("kill")
        .args(["-9", &pid.to_string()])
        .status();
    assert!(killed.unwrap().success());
    until("its end is recorded", || {
        runtime.rows(SESSIONS).contains("lost")
    })
    .await;
    assert!(runtime.sessions().on(THREAD).is_none());
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","lost","small","medium"]]"#
    );
    assert_eq!(
        runtime.rows(PROCESSES),
        r#"[["agent","exited",null,"SIGKILL",1]]"#
    );
    // No turn of its was cut short, so the thread has nothing to say.
    assert_eq!(runtime.rows(NOTICES), "[]");

    assert!(runtime.sessions().start_last(THREAD).await.unwrap());
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","lost","small","medium"],["codex","active","small","medium"]]"#
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_start_that_fails_says_why_in_its_thread() {
    let runtime = Runtime::start().await;
    let nowhere = ("/nowhere/agent".to_owned(), Vec::new());
    runtime.now.agents.says(|says| says.instead = Some(nowhere));
    let failed = runtime.sessions().start(asked("codex")).await.unwrap_err();
    let why = "/nowhere/agent isn't installed, or isn't on this computer's PATH.";
    assert_eq!((said(&failed.error), failed.said), (why, true));

    runtime.now.agents.says(|says| says.instead = None);
    let unknown = Asked {
        model: Some("medium".to_owned()),
        ..asked("claude-code")
    };
    let failed = runtime.sessions().start(unknown).await.unwrap_err();
    assert_eq!(said(&failed.error), "The agent doesn't offer medium.");
    runtime.settled().await;
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","failed",null,null],["claude-code","failed","medium",null]]"#
    );
    assert_eq!(
        runtime.rows(NOTICES),
        concat!(
            r#"[["Codex couldn't start.","/nowhere/agent isn't installed, or isn't on this computer's PATH.","sess#1"],"#,
            r#"["Claude Code couldn't start.","The agent doesn't offer medium.","sess#2"]]"#
        )
    );
}

/// An agent that crashes as it starts, as often as said, and then is the fake one: and how many times it was started.
fn crashes(runtime: &Runtime, times: usize) -> impl Fn() -> usize + use<> {
    let starts = runtime.script.path.with_file_name("starts");
    let (agent, file) = (fake_agent(), starts.to_string_lossy().into_owned());
    let script = format!(
        r#"echo start >> "$0"; if [ "$(grep -c start "$0")" -le {times} ]; then echo "thread 'main' panicked" >&2; exit 101; fi; exec bun "$1""#
    );
    let args = vec!["-c".to_owned(), script, file, agent];
    let instead = Some(("sh".to_owned(), args));
    runtime.now.agents.says(|says| says.instead = instead);
    move || std::fs::read_to_string(&starts).map_or(0, |started| started.lines().count())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_start_whose_agent_crashed_is_made_once_more_and_nobody_hears_of_it() {
    let runtime = Runtime::start().await;
    let started = crashes(&runtime, 1);
    runtime.sessions().start(asked("codex")).await.unwrap();
    assert_eq!(started(), 2);
    assert_eq!(
        runtime.rows("SELECT state FROM provider_sessions"),
        r#"[["active"]]"#
    );
    assert_eq!(runtime.rows(NOTICES), "[]");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_start_whose_agent_crashes_twice_is_made_no_more_and_says_what_stopped_it() {
    let runtime = Runtime::start().await;
    let started = crashes(&runtime, 9);
    let failed = runtime.sessions().start(asked("codex")).await.unwrap_err();
    assert!(failed.said);
    assert_eq!(started(), 2);
    runtime.settled().await;
    let notices = runtime.rows(NOTICES);
    assert!(notices.contains("Codex couldn't start."), "{notices}");
    assert!(notices.contains("panicked"), "{notices}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_calls_off_a_start_and_leaves_no_process() {
    let runtime = Runtime::start().await;
    // An agent that never answers, named by how long it would sleep.
    let silent = ("sleep".to_owned(), vec!["98431".to_owned()]);
    runtime.now.agents.says(|says| says.instead = Some(silent));
    let sessions = runtime.sessions().clone();
    let starting = tokio::spawn(async move { sessions.start(asked("codex")).await });
    until("it is started", || is_there("98431")).await;
    runtime
        .sessions()
        .stop(THREAD, TurnStopper::Person)
        .await
        .unwrap();
    let failed = starting.await.unwrap().unwrap_err();
    assert!(failed.error.is_stopped());
    assert!(!is_there("98431"));
    runtime.settled().await;
    assert_eq!(runtime.rows(SESSIONS), r#"[["codex","failed",null,null]]"#);
    assert_eq!(runtime.rows(NOTICES), "[]");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_start_no_one_waits_for_any_more_is_whole() {
    let runtime = Runtime::start().await;
    let held = Arc::new(Latch::default());
    runtime
        .now
        .agents
        .says(|says| says.held = Some(held.clone()));
    let sessions = runtime.sessions().clone();
    let starting = tokio::spawn(async move { sessions.start(asked("codex")).await });
    until("it is recorded", || {
        runtime.rows(SESSIONS).contains("starting")
    })
    .await;
    // Whoever asked for it goes, as a client whose window closes does.
    starting.abort();
    held.open();
    until("it has its thread", || {
        runtime.sessions().on(THREAD).is_some()
    })
    .await;
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","active","small","medium"]]"#
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn quitting_ends_every_session_and_calls_off_every_start() {
    let runtime = Runtime::start().await;
    runtime.lead().await;
    let running = runtime.sessions().on(THREAD).unwrap();
    let pid = running.process.as_ref().unwrap().pid;
    let silent = ("sleep".to_owned(), vec!["98432".to_owned()]);
    runtime.now.agents.says(|says| says.instead = Some(silent));
    let coordinator = Asked {
        thread_id: COORDINATOR.to_owned(),
        ..asked("claude-code")
    };
    let sessions = runtime.sessions().clone();
    let starting = tokio::spawn(async move { sessions.start(coordinator).await });
    until("the coordinator's is started", || is_there("98432")).await;

    runtime.sessions().stop_all(Scope::new().over().await).await;
    assert!(starting.await.unwrap().is_err());
    assert!(!runs(pid) && !is_there("98432"));
    assert_eq!(
        runtime.rows("SELECT agent_id, state FROM provider_sessions ORDER BY rowid"),
        r#"[["codex","completed"],["claude-code","starting"]]"#
    );
    assert!(runtime.rows(FACTS).contains(r#"\"reason\":\"shutdown\""#));
    // Nothing starts from here on.
    runtime.now.agents.says(|says| says.instead = None);
    assert!(runtime.sessions().start(asked("codex")).await.is_err());
    assert!(runtime.sessions().all().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_next_launch_starts_the_agent_last_on_a_thread() {
    let runtime = Runtime::start().await;
    assert!(!runtime.sessions().start_last(THREAD).await.unwrap());
    let large = Asked {
        model: Some("large".to_owned()),
        effort: Some("high".to_owned()),
        ..asked("claude-code")
    };
    runtime.sessions().start(large).await.unwrap();
    let runtime = runtime.restart().await;
    assert!(runtime.sessions().all().is_empty());
    assert!(runtime.sessions().start_last(THREAD).await.unwrap());
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["claude-code","completed","large","high"],["claude-code","active","large","high"]]"#
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nothing_starts_where_an_undo_is_left_between_the_files_and_the_record() {
    let runtime = Runtime::start().await;
    let prepared = format!(
        "INSERT INTO turn_undo_recoveries (command_id, thread_id, plans, state) VALUES ('undo', '{THREAD}', '[]', 'prepared')"
    );
    runtime.home.beside.execute_batch(&prepared).unwrap();
    let failed = runtime.sessions().start(asked("codex")).await.unwrap_err();
    assert_eq!(
        said(&failed.error),
        "An interrupted chat undo needs recovery. Keep or move later file edits, then retry Undo from here before starting the agent."
    );
    assert!(!failed.said);
    assert_eq!(runtime.rows(SESSIONS), "[]");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lead_goes_where_its_model_runs_and_the_thread_says_so() {
    let runtime = Runtime::start().await;
    runtime.now.agents.says(|says| {
        let route = Route::Onward {
            to: onward("claude-code", Some("large")),
            said: "Claude Code leads on the same model.".to_owned(),
        };
        says.routes.insert("codex".to_owned(), route);
    });
    runtime.lead().await;
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["claude-code","active","large","medium"]]"#
    );
    assert_eq!(
        runtime.rows(NOTICES),
        r#"[["Claude Code leads on the same model.",null,"sess#1"]]"#
    );
    runtime
        .sessions()
        .stop(THREAD, TurnStopper::Person)
        .await
        .unwrap();
    let nowhere = Route::Refused("Turn a model of Codex's on.".to_owned());
    runtime
        .now
        .agents
        .says(|says| says.routes.insert("codex".to_owned(), nowhere));
    let failed = runtime.sessions().start(asked("codex")).await.unwrap_err();
    assert_eq!(said(&failed.error), "Turn a model of Codex's on.");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_model_its_agent_stopped_listing_runs_through_another() {
    let runtime = Runtime::start().await;
    runtime.now.agents.says(|says| {
        says.listed_lately = vec!["medium".to_owned()];
        let further = Further {
            to: onward("claude-code", Some("large")),
            agent: "Claude Code".to_owned(),
            said: "Claude Code offers it.".to_owned(),
        };
        says.further.insert("medium".to_owned(), further);
    });
    let medium = Asked {
        model: Some("medium".to_owned()),
        ..asked("codex")
    };
    // It is asked again for a while first, by the runtime's clock.
    runtime
        .as_time_goes(runtime.sessions().start(medium))
        .await
        .unwrap();
    runtime.settled().await;
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","failed","medium",null],["claude-code","active","large","medium"]]"#
    );
    assert_eq!(
        runtime.now.agents.says(|says| says.gone.clone()),
        ["medium"]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_coordinator_starts_beside_its_copies() {
    let runtime = Runtime::start().await;
    let coordinator = Asked {
        thread_id: COORDINATOR.to_owned(),
        ..asked("claude-code")
    };
    runtime.sessions().start(coordinator).await.unwrap();
    let running = runtime.sessions().on(COORDINATOR).unwrap();
    assert!(running.now().brief.is_some());
    let asked_with = runtime.script.played().sessions[0].clone();
    let copies = runtime.home.root().join("worktrees");
    let cwd = asked_with["cwd"].as_str().unwrap();
    assert!(cwd.starts_with(copies.to_string_lossy().as_ref()), "{cwd}");
    assert_ne!(running.session_id, SESSION);
}
