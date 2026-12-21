//! What reaches a workspace elsewhere, as the shell has it (`althar_client::elsewhere::ports::Transports`): Electron's
//! `main/workspaces/process.ts` and the connection process it forked, here in the app's own process. A connection runs
//! on a thread of its own, never the window's, and ends with OpenSSH.
//!
//! - Over SSH: the person's OpenSSH, with only its own environment (`ssh_environment`), runs the workspace's
//!   `connect-stdio` (a connection) or `status --json` (a check), as the contract's `ssh` says. In a build from source,
//!   another folder's OpenSSH may stand in (`ALTHAR_SSH_TOOLS`, as the end-to-end specs give a server of their own).
//! - Paired over HTTPS (the contract's `https`): a code exchanged for this device's place on its workspace, and a
//!   connection signed as that device, at the workspace's own address or through Althar's relay; its WebSocket pumped
//!   on a thread of its own, its calls driven on another.
//! - What isn't here yet, and says so as a refusal the window shows: security-key confirmations, and a distro in WSL
//!   (wsl.exe's bridge, which only Windows has).
//! - Over SSH as the workspace's owner, where the workspace took this window's key: the window signs in through the
//!   bridge itself, and where the workspace doesn't take the key any more, goes on as the SSH account's socket.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use althar_client::elsewhere::model::{HostStatus, SetupTarget};
use althar_client::elsewhere::ports::{ApprovalPage, Dial, Link, OwnerKey, Signer, Transports};
use althar_contract::transport::device::Sign;
use althar_contract::transport::https::{self, HttpsTarget};
use althar_contract::transport::pairing::PairingCode;
use althar_contract::transport::ssh::{
    self, SshTarget, process_environment, ssh_arguments, ssh_environment, ssh_program,
};
use althar_contract::{ApiError, Client};
use futures_lite::future::BoxedLocal;

use super::run::{Cancel, RunOptions, run_program};

/// How long a host's check may take.
const CHECK_TIME: Duration = Duration::from_secs(60);

/// The transports the app reaches workspaces elsewhere by.
pub struct ShellTransports {
    /// The folder whose `ssh` stands in for the system's, in a build from source.
    tools: Option<PathBuf>,
    environment: HashMap<String, String>,
}

fn not_yet(what: &str) -> Box<ApiError> {
    ApiError::new(
        "HostUnavailable",
        "This Althar can't reach a workspace this way yet.",
    )
    .with_detail(what.to_owned())
}

impl ShellTransports {
    /// With OpenSSH from `tools` where given, else the system's.
    pub fn new(tools: Option<PathBuf>) -> ShellTransports {
        ShellTransports {
            tools,
            environment: ssh_environment(&process_environment()),
        }
    }

    fn ssh(&self) -> PathBuf {
        let tool = self.tools.as_ref().map(|tools| tools.join("ssh"));
        ssh_program(tool.as_deref(), &self.environment)
    }

    /// A connection over SSH, its driver and OpenSSH on a thread of their own: the client once the workspace said what
    /// calls it has.
    fn over_ssh(
        &self,
        target: SshTarget,
        workspace_id: String,
        owner: Option<OwnerKey>,
    ) -> BoxedLocal<Result<Link, Box<ApiError>>> {
        let program = self.ssh();
        let environment = self.environment.clone();
        Box::pin(async move {
            let ssh::Bridged {
                connection,
                driver,
                identity,
                child,
            } = ssh::connect(
                &program,
                &environment,
                &target,
                &workspace_id,
                owner
                    .as_ref()
                    .map(|owner| (owner.device_id.as_str(), &*owner.signer as &dyn Sign)),
            )
            .await?;
            // OpenSSH goes with the connection.
            let ended = drive(driver, Some(child))?;
            let client = Client::new(connection, Some(&identity)).await?;
            Ok(Link {
                client,
                identity,
                ended,
            })
        })
    }
}

/// Drives a connection on a thread of its own, and what it holds goes with it: what says it ended.
fn drive(
    driver: althar_contract::transport::Driver,
    holding: Option<async_process::Child>,
) -> Result<BoxedLocal<()>, Box<ApiError>> {
    let (end, ended) = async_channel::bounded::<()>(1);
    std::thread::Builder::new()
        .name("althar-workspace-connection".into())
        .spawn(move || {
            async_io::block_on(driver);
            drop(holding);
            let _ = end.try_send(());
        })
        .map_err(|error| {
            ApiError::new("HostUnavailable", "The connection couldn't be run.")
                .with_detail(error.to_string())
        })?;
    Ok(Box::pin(async move {
        let _ = ended.recv().await;
    }))
}

/// What a check printed: its last line of JSON.
fn status_of(stdout: &str) -> Option<HostStatus> {
    stdout
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .and_then(|line| serde_json::from_str(line.trim()).ok())
}

impl Transports for ShellTransports {
    fn inspect(&self, target: &SetupTarget) -> BoxedLocal<Result<HostStatus, Box<ApiError>>> {
        let SetupTarget::Ssh(target) = target.clone() else {
            return Box::pin(async { Err(not_yet("a distro in WSL")) });
        };
        let program = self.ssh();
        let environment = self.environment.clone();
        let (answer, answered) = async_channel::bounded(1);
        let checking = std::thread::Builder::new()
            .name("althar-workspace-check".into())
            .spawn(move || {
                let checked = ssh_arguments(&target, None, None).and_then(|arguments| {
                    let mut options = RunOptions::new(Cancel::new(), CHECK_TIME);
                    options.environment = Some(environment);
                    let ran = run_program(&program, &arguments, options);
                    match (ran.code, status_of(&ran.stdout)) {
                        (Some(0), Some(status)) => Ok(status),
                        _ => Err(ApiError::new(
                            "HostUnavailable",
                            "The SSH host did not answer. Check its service and SSH connection.",
                        )),
                    }
                });
                let _ = answer.try_send(checked);
            });
        Box::pin(async move {
            checking.map_err(|error| not_yet(&error.to_string()))?;
            answered
                .recv()
                .await
                .unwrap_or_else(|_| Err(not_yet("the check ended")))
        })
    }

    fn pair(
        &self,
        code: &PairingCode,
        public_key: &str,
        signer: Signer,
        name: &str,
    ) -> BoxedLocal<Result<HttpsTarget, Box<ApiError>>> {
        let (code, public_key, name) = (code.clone(), public_key.to_owned(), name.to_owned());
        Box::pin(async move {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| since.as_millis() as i64);
            https::pair(&code, &public_key, &*signer, &name, now).await
        })
    }

    fn open(&self, dial: Dial) -> BoxedLocal<Result<Link, Box<ApiError>>> {
        match dial {
            Dial::Ssh {
                target,
                workspace_id,
                owner,
            } => self.over_ssh(target, workspace_id, owner),
            Dial::Wsl { .. } => Box::pin(async { Err(not_yet("a distro in WSL")) }),
            Dial::Https { target, signer } => Box::pin(async move {
                let (connection, driver, identity) = https::open(&target, &*signer).await?;
                let ended = drive(driver, None)?;
                let client = Client::new(connection, Some(&identity)).await?;
                Ok(Link {
                    client,
                    identity,
                    ended,
                })
            }),
        }
    }

    fn approve_permission(
        &self,
        _target: &HttpsTarget,
        _signer: Signer,
        _action: serde_json::Value,
    ) -> BoxedLocal<Result<ApprovalPage, Box<ApiError>>> {
        Box::pin(async { Err(not_yet("security-key confirmations")) })
    }

    fn enroll_approval_key(
        &self,
        _target: &HttpsTarget,
        _signer: Signer,
    ) -> BoxedLocal<Result<ApprovalPage, Box<ApiError>>> {
        Box::pin(async { Err(not_yet("security-key confirmations")) })
    }
}

#[cfg(test)]
mod tests {
    use super::status_of;

    #[test]
    fn reads_a_checks_last_line_of_json() {
        let status = status_of(
            "Welcome\n{\"homeId\":\"home_1\",\"hostDeviceId\":\"dev_2\",\"apiVersion\":2,\"version\":\"1.0\"}\n\n",
        )
        .unwrap();
        assert_eq!(status.workspace_id, "home_1");
        assert!(status_of("no json here").is_none());
    }
}
