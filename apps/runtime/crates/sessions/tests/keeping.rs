//! What the record keeps of an agent's process as it goes.

mod common;

use althar_agents::processes::ProcessExit;
use althar_kit::machine::groups::{StopReport, StopSignal};
use althar_record::json::Json;
use althar_rt_sessions::sessions::keeping::process_gone;
use althar_rt_store::ActError;

use common::support::home::{Home, SESSION};

const ROWS: &str = "
PRAGMA foreign_keys = 0;
INSERT INTO processes (id, project_id, device_id, runtime_instance_id, provider_session_id, purpose, executable, pid, state, launched_at)
VALUES ('proc_00000000000000000000000000000001', 'proj_00000000000000000000000000000001', 'dev_1', 'rt_1',
  'sess_00000000000000000000000000000001', 'agent', 'codex', 98451, 'running', '2026-11-02T08:59:00.000Z');
";
/// What the next launch looks for, to stop it (`store::launch`).
const LOOKED_FOR: &str =
    "SELECT pid, ended_at FROM processes WHERE state IN ('launching', 'running')";

async fn after(survivors: bool) -> String {
    let home = Home::of(&Json::Fields(Vec::new()));
    home.beside.execute_batch(ROWS).unwrap();
    let kept = home.ledger.write(None, move |writing| {
        let stop = StopReport {
            signal: StopSignal::Kill,
            survivors,
        };
        let exit = ProcessExit::default();
        process_gone(writing, SESSION, Some(stop), Some(&exit))
    });
    let kept: Result<(), ActError> = kept.await;
    kept.unwrap();
    home.read(LOOKED_FOR).text()
}

#[tokio::test]
async fn an_agent_that_left_something_running_is_looked_for_by_the_next_launch() {
    assert_eq!(after(false).await, "[]");
    assert_eq!(after(true).await, "[[98451,null]]");
}
