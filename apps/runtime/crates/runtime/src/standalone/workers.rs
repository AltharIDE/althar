//! What is asked of the workspace's workers from a terminal: a worker enrolled by its operator's certificate or let go of, and
//! a diagnostic or a project's command run on one, stopped and read.

use althar_rt_host::config::error::HostError;
use althar_rt_host::config::options::{Command, HostOptions};
use althar_rt_host::worker_port::{enroll_worker, readable, worker_operation};
use althar_rt_workers::ledger::Command as Runs;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::json;

use super::commands::{Failed, Out};

/// Does one of them, on a workspace that is set up.
pub async fn run(options: &HostOptions, out: &Out) -> Result<(), Failed> {
    let worker_id = options.worker_id.clone().unwrap_or_default();
    let attempt_id = options.worker_attempt_id.clone().unwrap_or_default();
    let project_id = options.worker_project_id.as_deref();
    match options.command {
        Command::EnrollWorker => {
            let worker_id = enroll_worker(options).await?;
            let mut said = json!({ "workerId": worker_id });
            let mut words = format!("Enrolled worker {worker_id}");
            if let Some(project_id) = project_id {
                said["projectId"] = project_id.into();
                words += &format!(" for project {project_id}");
            }
            out.say(&said, &words);
        }
        Command::RevokeWorker => match project_id {
            None => {
                let of = worker_id.clone();
                worker_operation(options, None, move |ledger| ledger.revoke(&of)).await?;
                let said = json!({ "workerId": worker_id, "revoked": true });
                out.say(&said, "Worker certificate revoked");
            }
            Some(project_id) => {
                let (of, project) = (worker_id.clone(), project_id.to_owned());
                let unassign =
                    worker_operation(options, None, move |ledger| ledger.unassign(&of, &project));
                unassign.await?;
                let said =
                    json!({ "workerId": worker_id, "projectId": project_id, "revoked": true });
                out.say(&said, "Worker access to the project revoked");
            }
        },
        Command::WorkerRun => {
            let queue = move |ledger: &_| enqueue(ledger, &worker_id, None);
            let attempt_id = worker_operation(options, None, queue).await?;
            out.say(
                &json!({ "attemptId": attempt_id, "state": "queued" }),
                &format!("Diagnostic queued as {attempt_id}"),
            );
        }
        Command::WorkerProjectRun => {
            let asked = options.worker_project.as_ref();
            let asked =
                asked.ok_or_else(|| HostError::invalid("Choose a project and command name"))?;
            let command = Runs {
                project_id: asked.project_id.clone(),
                name: asked.command_name.clone(),
            };
            let queue = move |ledger: &_| enqueue(ledger, &worker_id, Some(&command));
            let attempt_id = worker_operation(options, Some(&asked.project_id), queue).await?;
            out.say(
                &json!({ "attemptId": attempt_id, "state": "queued" }),
                &format!("Project run queued as {attempt_id}"),
            );
        }
        Command::WorkerCancel => {
            let of = attempt_id.clone();
            let (state, requested) =
                worker_operation(options, None, move |ledger| ledger.cancel(&of)).await?;
            let stands = match state.as_str() {
                "claimed" if requested => "cancellation requested",
                state => state,
            };
            out.say(
                &json!({ "attemptId": attempt_id, "state": state, "cancellationRequested": requested }),
                &format!("{attempt_id} {stands}"),
            );
        }
        Command::WorkerResult => {
            let of = attempt_id.clone();
            let result = worker_operation(options, None, move |ledger| ledger.result(&of)).await?;
            let output = result.output.as_deref();
            let output = output.map(|output| format!("\n{}", json!(output)));
            out.say(
                &json!({
                    "attemptId": result.attempt_id,
                    "workerId": result.worker_id,
                    "state": result.state,
                    "output": result.output,
                }),
                &format!(
                    "{} {}{}",
                    result.attempt_id,
                    result.state,
                    output.unwrap_or_default()
                ),
            );
        }
        _ => {
            let offset = options.worker_log_offset.unwrap_or_default();
            let (of, from) = (
                attempt_id.clone(),
                usize::try_from(offset).unwrap_or(usize::MAX),
            );
            let log = worker_operation(options, None, move |ledger| ledger.log(&of, from)).await?;
            out.say(
                &json!({
                    "attemptId": attempt_id,
                    "state": log.state,
                    "offset": offset,
                    "nextOffset": log.next_offset,
                    "bytesBase64": STANDARD.encode(&log.bytes),
                }),
                &format!(
                    "{attempt_id} {} ({offset}–{})\n{}",
                    log.state,
                    log.next_offset,
                    readable(&log.bytes)
                ),
            );
        }
    }
    Ok(())
}

fn enqueue(
    ledger: &althar_rt_workers::ledger::Ledger,
    worker_id: &str,
    command: Option<&Runs>,
) -> Result<String, althar_rt_workers::ledger::LedgerError> {
    ledger.enqueue(worker_id, command)
}
