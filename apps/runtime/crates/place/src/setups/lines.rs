//! A line Althar runs for a task's folder in the person's login shell, a setup or a teardown (`runLine`,
//! packages/runtime/src/workspace/launches/setups.ts): recorded as Althar's own process before it is started, so one a crash
//! leaves behind is known at the next launch, in a group of its own, and gone with it before its end is told.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_agents::processes::{Owned, ProcessExit, SpawnOptions};
use althar_agents::registry::LaunchSpec;
use althar_domain::kinds;
use althar_kit::background::Scope;
use althar_record::json::Json;
use althar_record::{WriteError, Writing, set};
use althar_rt_store::redact::redact;
use althar_rules::system::Platform;

use super::Inner;
use super::words::{last_lines_of, shell_for};
use crate::launches::printed::{Printed, read_output};
use crate::launches::run_process::{COMPOSE, compose_of};

/// How long it is given to end, once asked, before it is killed.
const GRACE: Duration = Duration::from_secs(2);
/// How long what it printed last is waited for once it ended: something it left can hold the pipe open.
const DRAINED: Duration = Duration::from_secs(2);

/// How a line ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Ran {
    /// Its exit code; none where it didn't end by itself, or couldn't start.
    pub code: Option<i64>,
    /// It ran out of time, and was stopped.
    pub timed_out: bool,
    pub started: bool,
    /// The end of what it printed, both streams.
    pub printed: String,
}

/// What to run, and where.
pub(super) struct Line<'a> {
    pub project_id: &'a str,
    pub folder: &'a Path,
    pub line: &'a str,
    pub within: Duration,
    /// The task's folder, which names the Compose stack of what starts in it.
    pub task_folder: Option<&'a Path>,
    /// What its environment has over Althar's own.
    pub env: &'a [(&'a str, &'a str)],
}

/// How a line's process is over, as its row says.
enum Over {
    Exited(ProcessExit),
    /// Stopped, its time up or its folder going.
    Killed,
    /// It couldn't start.
    Unknown,
}

impl Inner {
    /// Runs a line in a folder until it ends or its time is up, when it is stopped. None where `stops`
    /// closes meanwhile: it is stopped too, whole. As Althar stops, what it had under way is left on record for the next
    /// launch to say so.
    pub(super) async fn run_line(
        &self,
        asked: Line<'_>,
        stops: &Scope,
    ) -> Result<Option<Ran>, WriteError> {
        let mut spec = shell_for(asked.line, Platform::here(), self.shell.as_deref());
        let stack = (asked.task_folder).and_then(|folder| compose_of(&folder.to_string_lossy()));
        if let Some(stack) = stack {
            spec.env.set(COMPOSE, stack);
        }
        for (name, value) in asked.env {
            spec.env.set(*name, *value);
        }
        let id = self.recorded(asked.project_id, &spec).await?;
        // An install or a build is agents' work: in the background, as a lead runs.
        let options = SpawnOptions {
            background: true,
            stop_with_owner: true,
            ..SpawnOptions::default()
        };
        let mut owned = match self.processes.spawn(&spec, asked.folder, options).await {
            Ok(owned) => owned,
            Err(failed) => {
                self.over(&id, Over::Unknown).await?;
                return Ok(Some(Ran {
                    code: None,
                    timed_out: false,
                    started: false,
                    printed: format!("Althar couldn't start it: {}", failed.reason),
                }));
            }
        };
        self.running(&id, &owned).await?;
        // Nothing in it waits on the person: what it would read ends at once.
        let stdout = owned.take_stdio().map(|(_, stdout)| stdout);
        // What it prints is read as it comes, so it never waits on a full pipe.
        let printed = Arc::new(Mutex::new(Printed::default()));
        let beside = Scope::new();
        let reading = stdout.map(|stdout| {
            let printed = printed.clone();
            (self.background).run("a setup's output", &beside, |_| {
                read_output(stdout, printed)
            })
        });
        let exited = owned.exited();
        let ended = tokio::select! {
            biased;
            exit = exited.wait() => Some(Some(exit)),
            () = tokio::time::sleep(asked.within) => Some(None),
            () = stops.closing() => None,
        };
        let Some(ended) = ended else {
            owned.stop(GRACE).await;
            if !self.scope.is_closed() {
                self.over(&id, Over::Killed).await?;
            }
            return Ok(None);
        };
        if ended.is_some()
            && let Some(reading) = reading
        {
            let _ = tokio::time::timeout(DRAINED, reading.join()).await;
        }
        let said = last_lines_of(
            &printed
                .lock()
                .unwrap_or_else(|held| held.into_inner())
                .text(),
        );
        // Anything it left behind is stopped with its group.
        owned.stop(GRACE).await;
        let code = ended.as_ref().and_then(|exit| exit.code);
        let timed_out = ended.is_none();
        self.over(&id, ended.map_or(Over::Killed, Over::Exited))
            .await?;
        Ok(Some(Ran {
            code,
            timed_out,
            started: true,
            printed: said,
        }))
    }

    async fn recorded(&self, project_id: &str, spec: &LaunchSpec) -> Result<String, WriteError> {
        let args = spec.args.iter().map(|one| Json::from(redact(one)));
        let args = Json::from(args.collect::<Vec<_>>()).text();
        let (executable, project_id) = (spec.command.clone(), project_id.to_owned());
        let (device, launch) = (self.instance.device_id.clone(), self.launch.to_string());
        let write = move |writing: &Writing<'_>| {
            let id = writing.id::<kinds::Process>()?;
            writing.insert(&set!("processes";
                "id" => id.clone(),
                "project_id" => project_id,
                "device_id" => device,
                "runtime_instance_id" => launch,
                "purpose" => "setup".to_owned(),
                "executable" => executable,
                "args_redacted" => args,
                "controller_generation" => 1,
                "state" => "launching".to_owned(),
                "launched_at" => writing.timestamp()?,
            ))?;
            Ok(id)
        };
        self.ledger.write(None, write).await
    }

    async fn running(&self, id: &str, owned: &Owned) -> Result<(), WriteError> {
        let id = id.to_owned();
        let pid = i64::from(owned.pid);
        let running = set!("processes";
            "pid" => pid,
            "process_group_id" => pid,
            "os_started_at" => owned.os_started_at.clone(),
            "environment_digest" => owned.environment_digest.clone(),
            "state" => "running".to_owned(),
        );
        let write = move |writing: &Writing<'_>| writing.change(&id, &running).map(|_| ());
        self.ledger.write(None, write).await
    }

    async fn over(&self, id: &str, over: Over) -> Result<(), WriteError> {
        let id = id.to_owned();
        let write = move |writing: &Writing<'_>| {
            let at = writing.timestamp()?;
            let ended = match over {
                Over::Exited(exit) => set!("processes";
                    "state" => "exited".to_owned(),
                    "exit_code" => exit.code,
                    "signal" => exit.signal,
                    "ended_at" => at,
                ),
                Over::Killed => set!("processes"; "state" => "killed".to_owned(), "ended_at" => at),
                Over::Unknown => {
                    set!("processes"; "state" => "unknown".to_owned(), "ended_at" => at)
                }
            };
            writing.change(&id, &ended).map(|_| ())
        };
        self.ledger.write(None, write).await
    }
}
