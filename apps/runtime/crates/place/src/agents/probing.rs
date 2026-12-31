//! The process of an agent started only to ask it something, kept as any agent's is: recorded before it is spawned, so one a
//! crash leaves behind is stopped at the next launch.

use althar_agents::connection::ProcessInfo;
use althar_domain::kinds;
use althar_record::{WriteError, set};

use super::Base;

/// Records it, about to be started: its id.
pub(super) async fn recorded(
    base: &Base,
    executable: String,
    args: String,
) -> Result<String, WriteError> {
    recorded_as(base, ("probe", None), (executable, args)).await
}

/// The same, for a purpose of its own, and the project it is asked for, where it is for one.
pub(super) async fn recorded_as(
    base: &Base,
    (purpose, project_id): (&'static str, Option<String>),
    (executable, args): (String, String),
) -> Result<String, WriteError> {
    let device = base.instance.device_id.clone();
    let launch = base.launch.to_string();
    let recording = base.ledger.write(None, move |writing| {
        let id = writing.id::<kinds::Process>()?;
        writing.insert(&set!("processes";
            "id" => id.clone(),
            "project_id" => project_id,
            "device_id" => device,
            "runtime_instance_id" => launch,
            "purpose" => purpose.to_owned(),
            "executable" => executable,
            "args_redacted" => args,
            "controller_generation" => 1,
            "state" => "launching".to_owned(),
            "launched_at" => writing.timestamp()?,
        ))?;
        Ok::<_, WriteError>(id)
    });
    recording.await
}

/// Records that it runs, as this process.
pub(super) async fn recorded_running(
    base: &Base,
    id: &str,
    process: ProcessInfo,
) -> Result<(), WriteError> {
    let id = id.to_owned();
    let running = base.ledger.write(None, move |writing| {
        let pid = i64::from(process.pid);
        let running = set!("processes";
            "pid" => pid,
            "process_group_id" => pid,
            "os_started_at" => process.os_started_at,
            "environment_digest" => process.environment_digest,
            "state" => "running".to_owned(),
        );
        writing.change(&id, &running).map(|_| ())
    });
    running.await
}

/// Records its end: `exited` where it is known to have stopped.
pub(super) async fn recorded_end(base: &Base, id: String, exited: bool) -> Result<(), WriteError> {
    let ended = base.ledger.write(None, move |writing| {
        let state = if exited { "exited" } else { "unknown" };
        let ended = set!("processes";
            "state" => state.to_owned(),
            "ended_at" => writing.timestamp()?,
        );
        writing.change(&id, &ended).map(|_| ())
    });
    ended.await
}
