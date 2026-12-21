//! The wait for a workspace's connection (`data/workspaceConnection.test.ts`), as a value moved by what is heard and by
//! the clock.

use althar_window::data::workspace_connection::{
    Connection, LOCAL_WITHIN, Outcome, REMOTE_WITHIN, Receiving, WorkspaceState,
};

fn remote(connection: Connection, problem: Option<&str>) -> WorkspaceState {
    WorkspaceState {
        remote: true,
        connection,
        identified: false,
        problem: problem.map(str::to_owned),
    }
}

fn failed(outcome: Option<Outcome<&'static str>>) -> (String, Option<&'static str>) {
    match outcome {
        Some(Outcome::Failed { why, port }) => (why, port),
        other => panic!("it was to fail: {other:?}"),
    }
}

#[test]
fn opens_local_connections_on_older_hosts_without_workspaces_metadata() {
    let mut waiting = Receiving::new(0);
    waiting.state_read(None, 0);
    waiting.port_arrived("port");
    waiting.workspace_read(None);
    assert_eq!(
        waiting.outcome(),
        Some(Outcome::Opened {
            port: "port",
            workspace: WorkspaceState::local()
        })
    );
}

#[test]
fn rejects_disconnected_metadata_and_closes_a_port_already_received() {
    for problem in [None, Some("SSH lost")] {
        let mut waiting = Receiving::new(0);
        waiting.port_arrived("port");
        waiting.state_read(Some(remote(Connection::Disconnected, problem)), 0);
        let (why, port) = failed(waiting.outcome());
        assert_eq!(why, problem.unwrap_or("The workspace disconnected."));
        assert_eq!(port, Some("port"), "given back to be closed");
    }
}

#[test]
fn refuses_an_unverified_remote_connection() {
    for connection in [Connection::Connecting, Connection::Connected] {
        let mut waiting = Receiving::new(0);
        waiting.state_read(Some(remote(connection, None)), 0);
        waiting.port_arrived("port");
        waiting.workspace_read(Some(remote(connection, None)));
        let (why, port) = failed(waiting.outcome());
        assert!(why.contains("verified connection"), "{why}");
        assert_eq!(port, Some("port"));
    }
}

#[test]
fn bounds_startup_when_no_port_arrives() {
    for (state, within, said) in [
        (
            WorkspaceState::local(),
            LOCAL_WITHIN,
            "runtime didn’t start",
        ),
        (
            remote(Connection::Connecting, None),
            REMOTE_WITHIN,
            "workspace did not connect",
        ),
    ] {
        let mut waiting: Receiving<&'static str> = Receiving::new(0);
        waiting.state_read(Some(state), 0);
        assert_eq!(waiting.deadline(), within);
        waiting.tick(within - 1);
        assert!(!waiting.done());
        waiting.tick(within);
        let (why, port) = failed(waiting.outcome());
        assert!(why.contains(said), "{why}");
        assert_eq!(port, None);
    }
}

#[test]
fn rejects_a_disconnect_event_without_a_problem_while_waiting_for_the_port() {
    let mut waiting: Receiving<&'static str> = Receiving::new(0);
    waiting.state_read(Some(remote(Connection::Connecting, None)), 0);
    waiting.state_changed(&remote(Connection::Disconnected, None));
    let (why, _) = failed(waiting.outcome());
    assert_eq!(why, "The workspace disconnected.");
}
