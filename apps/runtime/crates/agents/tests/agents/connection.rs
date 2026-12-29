//! The connection against agents that misbehave, each a real process written in the shell: none is left behind, nor
//! anything it started, however the connection to it ends.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_agents::connection::{
    ConnectOptions, Connection, Connector, Decided, NewSessionOptions, PermissionDecision,
    SessionEvent, Spawned, Transport,
};
use althar_agents::failures::AgentError;
use althar_agents::registry::{LaunchSpec, PermissionMeanings};
use althar_kit::machine::reader::runs;

use crate::support::{processes, until};

const LONG: Duration = Duration::from_secs(20);

/// What an agent answers to be connected to and to start a session, `more` being what it says it can do.
fn begins(more: &str) -> String {
    format!(
        r#"say() {{ printf '%s\n' "$1"; }}
           update() {{ say '{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s","update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"'"$1"'"}}}}}}}}'; }}
           read line; say '{{"jsonrpc":"2.0","id":0,"result":{{"protocolVersion":1{more}}}}}'
           read line; say '{{"jsonrpc":"2.0","id":1,"result":{{"sessionId":"s"}}}}'
           "#
    )
}

async fn connected(connector: &Connector, script: &str) -> Result<Connection, AgentError> {
    connected_as(connector, script, None).await
}

async fn connected_as(
    connector: &Connector,
    script: &str,
    on_spawn: Option<Spawned>,
) -> Result<Connection, AgentError> {
    let rejects = PermissionDecision {
        decision: Decided::Reject,
        reason: None,
        decided_by: None,
    };
    let options = ConnectOptions {
        transport: Transport::Process {
            spec: Box::new(LaunchSpec::new("sh", ["-c", script])),
            cwd: std::env::temp_dir(),
            expected_version: None,
            capture: None,
            stderr: None,
        },
        checkpoint: None,
        on_permission: Arc::new(move |_| {
            let rejects = rejects.clone();
            Box::pin(async move { rejects })
        }),
        permissions: PermissionMeanings::default(),
        fails_in_text: None,
        on_question: None,
        on_spawn,
    };
    connector.connect(options).await
}

/// A session of an agent without modes.
fn plain() -> NewSessionOptions {
    NewSessionOptions {
        cwd: "/tmp".to_owned(),
        ..NewSessionOptions::default()
    }
}

/// The pid an agent says.
fn pid_in(event: &SessionEvent) -> u32 {
    let SessionEvent::AgentMessage { text, .. } = event else {
        panic!("{event:?}");
    };
    text.parse().expect("a pid")
}

async fn gone(pid: u32) -> bool {
    until(LONG, || !runs(pid)).await
}

/// The pid an agent keeps in a file, once it has.
async fn pid_at(path: &Path) -> u32 {
    let read = || std::fs::read_to_string(path).ok()?.trim().parse().ok();
    assert!(until(LONG, || read().is_some()).await, "it never started");
    read().expect("a pid")
}

#[tokio::test]
async fn one_that_never_answers_is_stopped_once_no_one_waits() {
    let folder = tempfile::tempdir().expect("a folder");
    let (agent, child) = (folder.path().join("agent"), folder.path().join("child"));
    let script = format!(
        "sleep 600 & echo $! > {}; echo $$ > {}; wait",
        child.display(),
        agent.display()
    );
    let connector = Connector::new(&processes());
    let pids = {
        let connecting = connected(&connector, &script);
        let started = async { (pid_at(&agent).await, pid_at(&child).await) };
        tokio::select! {
            _ = connecting => panic!("it answered"),
            pids = started => pids,
        }
    };
    assert!(gone(pids.0).await && gone(pids.1).await);
    connector.close().await;
}

#[tokio::test]
async fn one_let_go_of_in_a_turn_is_closed_and_stopped_with_what_it_started() {
    let script = begins(",\"agentCapabilities\":{\"sessionCapabilities\":{\"close\":{}}}")
        + r#"read line; sleep 600 & update $!
             while read line; do case "$line" in *session/close*) echo closed > "$0";; esac; done"#;
    let folder = tempfile::tempdir().expect("a folder");
    let closed = folder.path().join("closed");
    let script = script.replace("$0", &closed.display().to_string());
    let connector = Connector::new(&processes());
    let connection = connected(&connector, &script).await.expect("connected");
    let pid = connection.process().expect("a process").pid;
    let process = connection.process().expect("a process").clone();
    let session = connection.new_session(plain()).await.expect("a session");
    let mut turn = session.prompt("go on", &[]).expect("a turn");
    let child = pid_in(&turn.next().await.expect("said").expect("said"));
    assert!(runs(pid) && runs(child));

    drop(connection);
    let ended = turn.next().await.expect("its end");
    assert!(matches!(ended, Err(AgentError::Exited(_))), "{ended:?}");
    assert!(process.stopped().await.is_some());
    assert!(gone(pid).await && gone(child).await);
    // Told that its session closed, as one closed is.
    assert!(closed.exists());
    connector.close().await;
}

#[tokio::test]
async fn one_that_never_answers_its_closing_is_stopped_all_the_same() {
    let script = begins(",\"agentCapabilities\":{\"sessionCapabilities\":{\"close\":{}}}")
        + "exec sleep 600";
    let connector = Connector::new(&processes());
    let connection = connected(&connector, &script).await.expect("connected");
    let pid = connection.process().expect("a process").pid;
    let _session = connection.new_session(plain()).await.expect("a session");
    let closing = tokio::time::timeout(LONG, connection.close()).await;
    assert!(closing.expect("it closes").is_some());
    assert!(!runs(pid));
}

#[tokio::test]
async fn a_turn_ends_with_the_agent_though_its_child_holds_its_output() {
    let script = begins("") + "read line; sleep 600 & update $!; sleep 0.1; exit 7";
    let connector = Connector::new(&processes());
    let connection = connected(&connector, &script).await.expect("connected");
    let session = connection.new_session(plain()).await.expect("a session");
    let mut turn = session.prompt("go on", &[]).expect("a turn");
    let child = pid_in(&turn.next().await.expect("said").expect("said"));
    assert_eq!(connection.closed().wait().await.code, Some(7));
    connection.close().await;
    let ended = turn.next().await.expect("its end");
    assert!(matches!(ended, Err(AgentError::Exited(_))), "{ended:?}");
    assert!(gone(child).await);
}

#[tokio::test]
async fn one_turn_runs_at_a_time_and_what_is_read_no_more_reaches_no_other() {
    let script = begins("")
        + r#"read line; update one; read line
             update two; say '{"jsonrpc":"2.0","id":2,"result":{"stopReason":"cancelled"}}'
             read line; update three; say '{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}'
             read line"#;
    let connector = Connector::new(&processes());
    let connection = connected(&connector, &script).await.expect("connected");
    let session = connection.new_session(plain()).await.expect("a session");
    let mut first = session.prompt("first", &[]).expect("a turn");
    let one = first.next().await.expect("said").expect("said");
    assert!(
        matches!(&one, SessionEvent::AgentMessage { text, .. } if text == "one"),
        "{one:?}"
    );
    let again = session.prompt("second", &[]);
    assert!(
        matches!(again, Err(AgentError::TurnInProgress(_))),
        "{again:?}"
    );
    // No one reads the rest of it.
    drop(first);
    session.interrupt().await.expect("interrupted");
    let second = session.prompt("second", &[]).expect("a turn").rest().await;
    let second = second.expect("it ends");
    assert!(
        matches!(&second[..], [SessionEvent::AgentMessage { text, .. }, SessionEvent::TurnEnded { .. }] if text == "three"),
        "{second:?}"
    );
    session.close().await;
    connection.close().await;
}

#[tokio::test]
async fn tells_of_the_process_before_it_answers_and_stops_it_where_that_fails() {
    let connector = Connector::new(&processes());
    let (told, hears) = tokio::sync::oneshot::channel();
    let on_spawn: Spawned = Box::new(move |process| {
        let _ = told.send(process.pid);
        Box::pin(async { Err("made up for a test".to_owned()) })
    });
    // It never answers: what is told of it can't wait for that.
    let connecting = connected_as(&connector, "exec sleep 98", Some(on_spawn));
    let failed = connecting.await.err().expect("it couldn't be recorded");
    assert!(
        failed.to_string().contains("made up for a test"),
        "{failed}"
    );
    let pid = hears.await.expect("it was told");
    assert!(gone(pid).await);
}

#[tokio::test]
async fn hears_the_protocol_as_it_crosses_and_no_error_or_log_says_it() {
    let heard = Arc::new(Mutex::new(Vec::new()));
    let kept = heard.clone();
    let script = "read line; echo made-up-for-a-test >&2; exit 5";
    let options = ConnectOptions {
        transport: Transport::Process {
            spec: Box::new(LaunchSpec::new("sh", ["-c", script])),
            cwd: std::env::temp_dir(),
            expected_version: None,
            capture: Some(Arc::new(move |frame| {
                kept.lock().expect("held by no one").push(frame);
            })),
            stderr: None,
        },
        checkpoint: None,
        on_permission: Arc::new(|_| Box::pin(std::future::pending())),
        permissions: PermissionMeanings::default(),
        fails_in_text: None,
        on_question: None,
        on_spawn: None,
    };
    let connector = Connector::new(&processes());
    let error = connector.connect(options).await.err().expect("it has gone");
    let AgentError::Exited(exited) = &error else {
        panic!("{error:?}");
    };
    assert_eq!(
        (exited.code, exited.stderr.trim()),
        (Some(5), "made-up-for-a-test")
    );
    assert!(!format!("{error:?} {error}").contains("made-up-for-a-test"));
    let heard = heard.lock().expect("held by no one");
    assert_eq!(heard.first().expect("it asked").sequence, 1);
    assert!(
        heard[0]
            .bytes
            .starts_with(br#"{"jsonrpc":"2.0","id":0,"method":"initialize""#)
    );
}
