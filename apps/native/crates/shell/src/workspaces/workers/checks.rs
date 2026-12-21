//! Asking a worker already added, over its SSH address, as `workerSetup.ts`'s `agents`, `check` and `reach` do: its agents
//! and their sign-ins by its whole check, its sandbox as soon as the check sees it, and whether it reaches its workspace.
//! None of these touches the setup being run: each is its own call over a connection of its own.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use althar_client::elsewhere::model::{CheckedAgent, WorkerCheck, WorkerReachFound, WorkerSandbox};
use althar_contract::transport::ssh::SshTarget;
use serde_json::json;

use super::events::{check_of, reach_of};
use super::lines::{ssh_address_of, ssh_target_of};
use super::over::{CHECK, Call, Fail, Over};
use crate::workspaces::run::Cancel;
use crate::workspaces::setup::steps::Event;

fn last_done<'a>(events: &'a [Event], step: &str) -> Option<&'a Event> {
    events.iter().rev().find(|one| one.is(step, "done"))
}

fn what_stopped(error: &Fail) -> serde_json::Value {
    match error.code() {
        Some(code) => json!(code),
        None => json!(format!("{error:?}")),
    }
}

fn sandbox_said(sandbox: &WorkerSandbox) -> String {
    match sandbox {
        WorkerSandbox::Starts { .. } => "starts".to_owned(),
        WorkerSandbox::Fails { problem, .. } => problem.clone(),
    }
}

impl Over {
    /// The worker's whole check, run over SSH at its address, for its agents; it writes what it found where the worker tells
    /// its workspace.
    pub fn check_over(&self, ssh: &str) -> Result<Option<WorkerCheck>, Fail> {
        let ran = self
            .bootstrap(
                &ssh_target_of(ssh),
                "worker-check",
                &[],
                &Cancel::new(),
                Call {
                    timeout: Duration::from_secs(5 * 60),
                    ..Call::default()
                },
            )
            .inspect_err(|error| {
                self.log.warn(
                    "A worker couldn’t be checked",
                    vec![("target", json!(ssh)), ("code", what_stopped(error))],
                );
            })?;
        Ok(check_of(last_done(&ran.events, "check")))
    }

    /// The worker's agents and their sign-ins, by its whole check over SSH: each signed in started once, as a task would
    /// start it, which also says its models to the workspace, and whether it did, with why where not. One that can't say
    /// whether it is signed in is signed in only once it starts.
    pub fn agents(&self, ssh: &str) -> Result<Vec<CheckedAgent>, Fail> {
        Ok(self
            .check_over(ssh)?
            .map(|check| check.agents)
            .unwrap_or_default())
    }

    /// The worker's sandbox, by its check run now over SSH, as Check again runs it: said as soon as the check sees it, while
    /// the rest of the check (each agent started) goes on there, on a thread of its own. None from a release that doesn't
    /// say it; it fails where the check couldn't run.
    pub fn check(&self, ssh: &str) -> Result<Option<WorkerSandbox>, Fail> {
        let (said, heard) = mpsc::channel::<Result<Option<WorkerSandbox>, Fail>>();
        let over = self.clone();
        let ssh = ssh.to_owned();
        std::thread::spawn(move || {
            let told = AtomicBool::new(false);
            let tell = |sandbox: WorkerSandbox| {
                if told.swap(true, Ordering::SeqCst) {
                    return;
                }
                over.log.info(
                    "A worker checked",
                    vec![
                        ("target", json!(ssh)),
                        ("sandbox", json!(sandbox_said(&sandbox))),
                    ],
                );
                let _ = said.send(Ok(Some(sandbox)));
            };
            let mut seen = |one: &Event| {
                if one.is("sandbox", "seen")
                    && let Some(check) = check_of(Some(one))
                {
                    tell(check.sandbox);
                }
            };
            let result = over.bootstrap(
                &ssh_target_of(&ssh),
                "worker-check",
                &[],
                &Cancel::new(),
                Call {
                    timeout: Duration::from_secs(5 * 60),
                    event: Some(&mut seen),
                    ..Call::default()
                },
            );
            match result {
                Ok(ran) => {
                    if let Some(check) = check_of(last_done(&ran.events, "check")) {
                        return tell(check.sandbox);
                    }
                    if told.load(Ordering::SeqCst) {
                        return;
                    }
                    // Nothing said of its check: a release from before it said one, or a command that ended without its words.
                    over.log.warn(
                        "A worker’s check said nothing of its sandbox",
                        vec![("target", json!(ssh)), ("exit", json!(ran.ran.code))],
                    );
                    let _ = said.send(if ran.ran.code == Some(0) {
                        Ok(None)
                    } else {
                        Err(Fail::stopped("Failed", CHECK))
                    });
                }
                Err(error) => {
                    over.log.warn(
                        "A worker couldn’t be checked",
                        vec![("target", json!(ssh)), ("code", what_stopped(&error))],
                    );
                    if !told.load(Ordering::SeqCst) {
                        let _ = said.send(Err(error));
                    }
                }
            }
        });
        heard.recv().unwrap_or(Err(Fail::Aborted))
    }

    /// Whether the worker at its SSH target reaches its workspace, by its own `reach` there: a release from before it had one
    /// can't say; SSH failing to reach it says it may be off, or off this network.
    pub fn reach_over(
        &self,
        target: &SshTarget,
        cancel: &Cancel,
        worker_id: &str,
        addresses: &[String],
    ) -> Result<WorkerReachFound, Fail> {
        // The worker asked about, which the computer there must still be enrolled as; then the workspace's addresses now,
        // first, so one it gained since (Tailscale's, a new network's) is tried too.
        let args: Vec<String> = std::iter::once(worker_id.to_owned())
            .chain(addresses.iter().cloned())
            .collect();
        let ran = self.bootstrap(
            target,
            "worker-reach",
            &args,
            cancel,
            Call {
                timeout: Duration::from_secs(60),
                ..Call::default()
            },
        );
        match ran {
            Ok(ran) => {
                let Some(reach) = reach_of(last_done(&ran.events, "reach")) else {
                    return Ok(WorkerReachFound::Unknown);
                };
                self.log.info(
                    "A worker’s way back",
                    vec![
                        ("target", json!(ssh_address_of(target))),
                        (
                            "tried",
                            json!(
                                reach
                                    .tried
                                    .iter()
                                    .map(|one| format!(
                                        "{} {}",
                                        one.address,
                                        serde_json::to_value(one.result)
                                            .ok()
                                            .and_then(|value| value.as_str().map(str::to_owned))
                                            .unwrap_or_default()
                                    ))
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            ),
                        ),
                        ("tailscale", json!(reach.own.tailscale)),
                    ],
                );
                Ok(WorkerReachFound::Reach { reach })
            }
            Err(Fail::Aborted) => Err(Fail::Aborted),
            Err(_) if cancel.is_cancelled() => Err(Fail::Aborted),
            Err(error) => match error.code() {
                Some("Unreachable" | "AuthFailed") => Ok(WorkerReachFound::Off),
                // Enrolled as another worker now, with another workspace: nothing there is this worker's.
                Some("OtherEnrollment") => Ok(WorkerReachFound::Elsewhere),
                // An older release doesn't know the command, or the worker isn't enrolled there: it can't say.
                Some(_) => Ok(WorkerReachFound::Unknown),
                None => Err(error),
            },
        }
    }
}
