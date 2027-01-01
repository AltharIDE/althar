//! `althar workers` (apps/cli/src/workers/workers.ts): the workers an operator enrolls by certificates of their own, and a
//! task's files brought from the worker that has them.

mod copy;
pub mod options;

use std::io::Write as _;
use std::path::{Path, PathBuf};

use althar_contract::{Client, GetThreadPayload, ReadWorkerFilePayload, WorkerFile};
use althar_kit::clock::SystemClock;
use althar_rt_workers::ledger::{Ledger, LedgerError, as_operator};
use althar_rt_workers::operator;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use tokio::sync::watch;

use crate::attachment::options::{At, Target};
use crate::attachment::reach::{Reached, reach};
use crate::failure::Failure;
use crate::here::over;
use crate::terminal::Output;
use options::{Asked, Does, Task};

/// Does what is asked and says what came of it; none where it was told to stop first.
pub async fn run(
    asked: Asked,
    out: &Output,
    stopped: watch::Receiver<bool>,
) -> Result<Option<String>, Failure> {
    // Testing a copy puts away what it began as it stops: nothing cuts it short.
    if let Asked::Files {
        target,
        task,
        folder_id,
        does: Does::Test { into, program },
    } = asked
    {
        let found = async {
            let reached = reach(&target).await?;
            let task = task_of(&reached.client, task).await?;
            Ok::<_, Failure>((reached, task))
        };
        let (reached, task) = tokio::select! {
            biased;
            () = over(stopped.clone()) => return Ok(None),
            found = found => found?,
        };
        let copies = copy::Copies {
            client: &reached.client,
            task,
            folder_id,
            into,
        };
        return copies.tests(&program, out, stopped).await;
    }
    tokio::select! {
        biased;
        () = over(stopped) => Ok(None),
        done = does(asked) => done.map(Some),
    }
}

async fn does(asked: Asked) -> Result<String, Failure> {
    match asked {
        Asked::Configure {
            profile,
            worktrees,
            named,
        } => {
            let is_on = named.is_some();
            aside(move || operator::configure(&profile, &worktrees, named.as_ref()).map_err(said))
                .await?;
            let how = if is_on { "configured" } else { "disabled" };
            Ok(format!(
                "Worker listener {how}. Restart Desktop to apply it."
            ))
        }
        Asked::Enroll {
            profile,
            certificate,
            project_id,
        } => {
            let (reached, workspace_id) = here(&profile).await?;
            let projects = reached.client.list_projects(()).await?.projects;
            if !projects.iter().any(|project| project.id == project_id) {
                return Err(Failure::said(
                    "That project is unavailable on this workspace.",
                ));
            }
            let (workspace, project) = (workspace_id.clone(), project_id.clone());
            let enrolls = move || {
                let ledger = ledger(&profile, &workspace)?;
                let fingerprint = operator::certificate(&certificate).map_err(said)?;
                as_operator(|| ledger.enroll(&fingerprint, Some(&project))).map_err(refused)
            };
            let worker_id = aside(enrolls).await?;
            // Its key as every release prints it, and althar-host's own output: scripts read homeId.
            let printed = [
                ("homeId", workspace_id),
                ("workerId", worker_id),
                ("projectId", project_id),
            ];
            Ok(printed_line(
                &printed.map(|(name, value)| (name, json!(value))),
            ))
        }
        Asked::Revoke {
            profile,
            worker_id,
            project_id,
        } => {
            let (_reached, workspace_id) = here(&profile).await?;
            let mut printed = vec![("workerId", json!(worker_id))];
            printed.extend(
                project_id
                    .as_ref()
                    .map(|project_id| ("projectId", json!(project_id))),
            );
            printed.push(("revoked", json!(true)));
            let revokes = move || {
                let ledger = ledger(&profile, &workspace_id)?;
                let revokes = || match &project_id {
                    Some(project_id) => ledger.unassign(&worker_id, project_id),
                    None => ledger.revoke(&worker_id),
                };
                as_operator(revokes).map_err(refused)
            };
            aside(revokes).await?;
            Ok(printed_line(&printed))
        }
        Asked::Files {
            target,
            task,
            folder_id,
            does,
        } => {
            let Does::Fetch { path, out } = does else {
                unreachable!("a copy is tested as it is asked");
            };
            let reached = reach(&target).await?;
            let (project_id, task_id) = task_of(&reached.client, task).await?;
            let asked = ReadWorkerFilePayload {
                project_id,
                task_id,
                relative_path: path,
                folder_id,
                ..Default::default()
            };
            let file = reached.client.read_worker_file(asked).await?;
            aside(move || saves(&out, &file)).await
        }
    }
}

/// An object as JSON, its fields in this order.
fn printed_line(fields: &[(&str, Value)]) -> String {
    let fields: Vec<String> = fields
        .iter()
        .map(|(name, value)| format!("{}:{value}", json!(name)))
        .collect();
    format!("{{{}}}", fields.join(","))
}

fn said(error: impl std::fmt::Display) -> Failure {
    Failure::said(error.to_string())
}

fn refused(error: LedgerError) -> Failure {
    said(error)
}

/// What waits on the disk, off the threads that answer.
async fn aside<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Failure> + Send + 'static,
) -> Result<T, Failure> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|failed| Err(said(failed)))
}

/// A profile's own workspace, running, and its id.
async fn here(profile: &Path) -> Result<(Reached, String), Failure> {
    let target = Target {
        at: At::Profile(profile.to_owned()),
        workspace_id: None,
    };
    let reached = reach(&target).await?;
    let info = reached.client.shared_info();
    let workspace_id = info.map(|info| info.identity.workspace_id.clone());
    Ok((reached, workspace_id.unwrap_or_default()))
}

fn ledger(profile: &Path, workspace_id: &str) -> Result<Ledger, Failure> {
    as_operator(|| Ledger::open(profile, workspace_id, SystemClock::shared())).map_err(refused)
}

/// The project and the task asked of.
async fn task_of(client: &Client, task: Task) -> Result<(String, String), Failure> {
    match task {
        Task::Named {
            project_id,
            task_id,
        } => Ok((project_id, task_id)),
        Task::Thread(thread_id) => {
            let asked = GetThreadPayload {
                thread_id,
                limit: Some(1),
                ..Default::default()
            };
            let thread = client.get_thread(asked).await?;
            Ok((thread.project.id, thread.task.id))
        }
    }
}

/// Keeps a file a worker sent, once it is the one it said, where there is none by that name (`saveFetchedFile`).
fn saves(out: &PathBuf, file: &WorkerFile) -> Result<String, Failure> {
    let bytes = STANDARD.decode(&file.body_base64).unwrap_or_default();
    let digest = Sha256::digest(&bytes);
    let sha256: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    let is_whole =
        i64::try_from(bytes.len()) == Ok(file.size) && STANDARD.encode(&bytes) == file.body_base64;
    if !is_whole || sha256 != file.sha256 {
        return Err(Failure::said(
            "The file did not match its verified size and checksum.",
        ));
    }
    let folder = out.parent().unwrap_or(Path::new("."));
    let mut staged = tempfile::Builder::new()
        .prefix(".althar-file-")
        .tempfile_in(folder)
        .map_err(said)?;
    staged.write_all(&bytes).map_err(said)?;
    staged.as_file().sync_all().map_err(said)?;
    std::fs::hard_link(staged.path(), out).map_err(|error| match error.kind() {
        std::io::ErrorKind::AlreadyExists => Failure::said("That output file already exists."),
        _ => said(error),
    })?;
    Ok(printed_line(&[
        ("path", json!(out)),
        ("bytes", json!(bytes.len())),
        ("sha256", json!(sha256)),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_kept_once_it_is_the_one_it_said_and_never_over_another() {
        let root = tempfile::tempdir().unwrap();
        let out = root.path().join("result.bin");
        let payload = [0, 82, 255, 7];
        let sha256: String = Sha256::digest(payload)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let file = WorkerFile {
            sha256: sha256.clone(),
            size: 4,
            body_base64: STANDARD.encode(payload),
            ..Default::default()
        };
        let listed = || std::fs::read_dir(root.path()).unwrap().count();
        for wrong in [
            WorkerFile {
                size: 3,
                ..file.clone()
            },
            WorkerFile {
                sha256: "0".repeat(64),
                ..file.clone()
            },
            WorkerFile {
                body_base64: file.body_base64.trim_end_matches('=').to_owned(),
                ..file.clone()
            },
        ] {
            let failed = saves(&out, &wrong).unwrap_err().words();
            assert_eq!(
                failed,
                "The file did not match its verified size and checksum."
            );
            assert_eq!(listed(), 0);
        }
        let saved = saves(&out, &file).unwrap();
        let path = json!(out);
        assert_eq!(
            saved,
            format!("{{\"path\":{path},\"bytes\":4,\"sha256\":\"{sha256}\"}}")
        );
        let again = saves(&out, &file).unwrap_err().words();
        assert_eq!(again, "That output file already exists.");
        assert_eq!(
            (std::fs::read(&out).unwrap().as_slice(), listed()),
            (payload.as_slice(), 1)
        );
    }
}
