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
//! - A paired workspace's security-key confirmations: a key's enrollment and a permission's confirmation prepared with
//!   the device's proof, the page the person opens in their browser, and the wait for their answer.
//! - In a WSL distro, on Windows: wsl.exe runs the distro's `connect-stdio` (a connection) or `status --json` (a
//!   check), its stdio the bridge as OpenSSH's is. It builds everywhere, but only Windows dials it, and only Windows'
//!   CI runs it for real; elsewhere a distro is refused in words the window shows.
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
use althar_contract::transport::wsl::{
    self, WslTarget, wsl_arguments, wsl_environment, wsl_program, wsl_text,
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
                relays: None,
                ended,
            })
        })
    }
}

impl ShellTransports {
    /// A connection to a distro's workspace through wsl.exe, on Windows; elsewhere there is no WSL to reach.
    fn in_wsl(
        &self,
        target: WslTarget,
        workspace_id: String,
    ) -> BoxedLocal<Result<Link, Box<ApiError>>> {
        if !cfg!(windows) {
            return Box::pin(async { Err(not_yet("a distro in WSL, which only Windows has")) });
        }
        let environment = wsl_environment(&process_environment());
        let program = wsl_program(None, &environment);
        Box::pin(async move {
            let ssh::Bridged {
                connection,
                driver,
                identity,
                child,
            } = wsl::open(&program, &environment, &target, &workspace_id).await?;
            let ended = drive(driver, Some(child))?;
            let client = Client::new(connection, Some(&identity)).await?;
            Ok(Link {
                client,
                identity,
                relays: None,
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
        let (program, environment, arguments) = match target.clone() {
            SetupTarget::Ssh(target) => (
                self.ssh(),
                self.environment.clone(),
                ssh_arguments(&target, None, None),
            ),
            SetupTarget::Wsl(_) if !cfg!(windows) => {
                return Box::pin(async { Err(not_yet("a distro in WSL, which only Windows has")) });
            }
            SetupTarget::Wsl(target) => {
                let environment = wsl_environment(&process_environment());
                (
                    wsl_program(None, &environment),
                    environment,
                    wsl_arguments(&target, None),
                )
            }
        };
        let (answer, answered) = async_channel::bounded(1);
        // Given up, as its window's Cancel does, the check ends its ssh too.
        let given_up = WhenDropped(Cancel::new());
        let cancel = given_up.0.clone();
        let checking = std::thread::Builder::new()
            .name("althar-workspace-check".into())
            .spawn(move || {
                let checked = arguments.and_then(|arguments| {
                    let mut options = RunOptions::new(cancel, CHECK_TIME);
                    options.environment = Some(environment);
                    let ran = run_program(&program, &arguments, options);
                    // wsl.exe of a release before WSL_UTF8 says it in UTF-16.
                    match (ran.code, status_of(&wsl_text(ran.stdout.as_bytes()))) {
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
            let _given_up = given_up;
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
            Dial::Wsl {
                target,
                workspace_id,
            } => self.in_wsl(target, workspace_id),
            Dial::Https { target, signer } => Box::pin(async move {
                let (connection, driver, identity) = https::open(&target, &*signer).await?;
                let ended = drive(driver, None)?;
                let client = Client::new(connection, Some(&identity)).await?;
                let relays = client.info().and_then(|info| info.relays.clone());
                Ok(Link {
                    client,
                    identity,
                    relays,
                    ended,
                })
            }),
        }
    }

    fn approve_permission(
        &self,
        target: &HttpsTarget,
        signer: Signer,
        action: serde_json::Value,
    ) -> BoxedLocal<Result<ApprovalPage, Box<ApiError>>> {
        let target = target.clone();
        Box::pin(async move {
            let (url, code) =
                https::prepare_permission_approval(&target, &*signer, &action).await?;
            let wait: BoxedLocal<Result<(), Box<ApiError>>> =
                Box::pin(async move { https::approval_answered(&target, &code).await });
            Ok(ApprovalPage {
                url,
                wait: Some(wait),
            })
        })
    }

    fn enroll_approval_key(
        &self,
        target: &HttpsTarget,
        signer: Signer,
    ) -> BoxedLocal<Result<ApprovalPage, Box<ApiError>>> {
        let target = target.clone();
        Box::pin(async move {
            let url = https::prepare_approval_key_enrollment(&target, &*signer).await?;
            Ok(ApprovalPage { url, wait: None })
        })
    }
}

/// Calls work off once nothing waits on it.
struct WhenDropped(Cancel);

impl Drop for WhenDropped {
    fn drop(&mut self) {
        self.0.cancel("");
    }
}

#[cfg(test)]
mod tests {
    use super::status_of;

    #[cfg(unix)]
    #[test]
    fn a_check_given_up_ends_its_ssh() {
        use std::os::unix::fs::PermissionsExt as _;
        use std::time::{Duration, Instant};

        use althar_client::elsewhere::model::SetupTarget;
        use althar_client::elsewhere::ports::Transports as _;
        use futures_lite::future::{FutureExt as _, block_on};

        let tools = tempfile::tempdir().unwrap();
        let (ssh, said) = (tools.path().join("ssh"), tools.path().join("pid"));
        let script = format!("#!/bin/sh\necho $$ > '{}'\nexec sleep 30\n", said.display());
        std::fs::write(&ssh, script).unwrap();
        std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o700)).unwrap();

        let transports = super::ShellTransports::new(Some(tools.path().to_owned()));
        let target: SetupTarget =
            serde_json::from_value(serde_json::json!({ "target": "me@host" })).unwrap();
        let mut check = transports.inspect(&target);
        let pid = block_on(async {
            let running = async {
                loop {
                    let pid = std::fs::read_to_string(&said).unwrap_or_default();
                    if let Ok(pid) = pid.trim().parse::<i32>() {
                        return Some(pid);
                    }
                    async_io::Timer::after(Duration::from_millis(10)).await;
                }
            };
            running
                .or(async { (&mut check).await.err().and(None) })
                .await
        })
        .expect("ssh runs");
        drop(check);
        // SAFETY: signal 0 only asks whether the process is there.
        let there = || unsafe { libc::kill(pid, 0) } == 0;
        let by = Instant::now() + Duration::from_secs(10);
        while there() && Instant::now() < by {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!there(), "its ssh runs still");
    }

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
