//! A connection to a workspace already running: on this computer over its profile's private socket, or on a server by the
//! person's own SSH (`attachedClient`, apps/cli/src/attachment/attachment.ts; packages/transport-node).

use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use althar_contract::Client;
use althar_contract::transport::ssh::{self, SshTarget, is_identity};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt as _};

use super::options::{At, Target};
use crate::failure::Failure;

/// A client of a workspace, and what keeps its connection open.
pub struct Reached {
    pub client: Client,
    _ssh: Option<Box<dyn std::any::Any + Send + Sync>>,
}

/// The connection runs on a thread of its own, whatever this program waits on.
fn drives(driver: althar_contract::Driver) -> Result<(), Failure> {
    let started = driver.run_on_thread("althar-connection");
    started
        .map(drop)
        .map_err(|error| Failure::said(error.to_string()))
}

pub async fn reach(target: &Target) -> Result<Reached, Failure> {
    let workspace = target.workspace_id.as_deref();
    match &target.at {
        At::Profile(profile) => local(profile, workspace).await,
        At::Ssh(to) => {
            let Some(workspace) = workspace else {
                return Err(Failure::said(
                    "Verify the remote workspace ID before opening its connection.",
                ));
            };
            let environment = ssh::process_environment();
            let program = ssh::ssh_program(None, &environment);
            let environment = ssh::ssh_environment(&environment);
            let began = Instant::now();
            let opened = ssh::open(&program, &environment, to, workspace).await;
            let opened = opened.map_err(|error| {
                // OpenSSH that ended at once never reached the host: one that was reached has its whole time to answer.
                let ended = error.reason == "HostUnavailable" && began.elapsed() < STATUS_TIME;
                Failure::connecting(if ended { ssh::ssh_unavailable() } else { error })
            })?;
            drives(opened.driver)?;
            let client = Client::new(opened.connection, Some(&opened.identity)).await;
            Ok(Reached {
                client: client.map_err(Failure::connecting)?,
                _ssh: Some(Box::new(opened.child)),
            })
        }
    }
}

#[cfg(unix)]
async fn local(profile: &Path, workspace: Option<&str>) -> Result<Reached, Failure> {
    let opened = althar_contract::transport::local::open(profile, workspace).await;
    let (connection, driver, identity) = opened.map_err(Failure::connecting)?;
    drives(driver)?;
    let client = Client::new(connection, Some(&identity)).await;
    Ok(Reached {
        client: client.map_err(Failure::connecting)?,
        _ssh: None,
    })
}

#[cfg(windows)]
async fn local(profile: &Path, workspace: Option<&str>) -> Result<Reached, Failure> {
    use tokio::net::windows::named_pipe::ClientOptions;
    use tokio_util::compat::{TokioAsyncReadCompatExt as _, TokioAsyncWriteCompatExt as _};

    /// What Windows says of a pipe whose every end is taken: another is made as the workspace takes the one before.
    const BUSY: i32 = 231;
    let endpoint = althar_contract::transport::local::read_endpoint(profile, workspace);
    let endpoint = endpoint.map_err(Failure::connecting)?;
    let mut tries = 0;
    let pipe = loop {
        match ClientOptions::new().open(&endpoint.address) {
            Ok(pipe) => break pipe,
            Err(error) if error.raw_os_error() == Some(BUSY) && tries < 100 => {
                tries += 1;
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            Err(_) => {
                return Err(Failure::connecting(
                    althar_contract::ApiError::not_listening(),
                ));
            }
        }
    };
    let (reads, writes) = tokio::io::split(pipe);
    let opened = althar_contract::Connection::open(
        reads.compat(),
        writes.compat_write(),
        endpoint.handshake(),
    )
    .await;
    let (connection, driver, identity) = opened.map_err(Failure::connecting)?;
    drives(driver)?;
    let client = Client::new(connection, identity.as_ref()).await;
    Ok(Reached {
        client: client.map_err(Failure::connecting)?,
        _ssh: None,
    })
}

/// What a server's `althar-host status --json` says.
pub struct Status {
    pub workspace_id: String,
    pub host_device_id: String,
    pub api_version: i64,
    pub version: String,
}

impl Status {
    fn of(said: &[u8]) -> Option<Self> {
        let said: Value = serde_json::from_slice(said).ok()?;
        let text = |name: &str| said.get(name).and_then(Value::as_str).map(str::to_owned);
        let status = Self {
            workspace_id: text("homeId")?,
            host_device_id: text("hostDeviceId")?,
            api_version: said.get("apiVersion")?.as_i64()?,
            version: text("version")?,
        };
        let is_whole = text("state")? == "ready"
            && is_identity(&status.workspace_id, "home")
            && is_identity(&status.host_device_id, "dev")
            && ssh::js_length(&status.version) <= 128;
        is_whole.then_some(status)
    }
}

/// The most a server may say of itself, and how long it has to.
const MOST_STATUS: u64 = 16_384;
const STATUS_TIME: Duration = Duration::from_secs(30);
/// The most of what OpenSSH says on its stderr that is read for why it failed.
const MOST_SAID: usize = 65_536;

/// Checks a server with no workspace named yet: read-only, and nothing of it is trusted for having answered.
pub async fn inspect_ssh(to: &SshTarget) -> Result<Status, Failure> {
    let asked = tokio::time::timeout(STATUS_TIME, status(to)).await;
    asked.unwrap_or_else(|_| {
        Err(Failure::said(
            "The SSH host did not answer its status check.",
        ))
    })
}

async fn status(to: &SshTarget) -> Result<Status, Failure> {
    let arguments = ssh::ssh_arguments(to, None, None).map_err(Failure::connecting)?;
    let environment = ssh::process_environment();
    let unavailable = || Failure::connecting(ssh::ssh_unavailable());
    let mut command = tokio::process::Command::new(ssh::ssh_program(None, &environment));
    command
        .args(arguments)
        .env_clear()
        .envs(ssh::ssh_environment(&environment))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command.spawn().map_err(|_| unavailable())?;
    let (Some(out), Some(error)) = (child.stdout.take(), child.stderr.take()) else {
        return Err(unavailable());
    };
    let mut said = Vec::new();
    let reads = async {
        let read = out.take(MOST_STATUS + 1).read_to_end(&mut said).await;
        // Nothing more of one that says too much is waited for.
        if !matches!(read, Ok(read) if read as u64 <= MOST_STATUS) {
            let _ = child.start_kill();
        }
    };
    let ((), diagnostics) = tokio::join!(reads, last_of(error));
    if !child.wait().await.is_ok_and(|ended| ended.success()) {
        return Err(ssh::ssh_failure(&diagnostics).map_or_else(unavailable, Failure::connecting));
    }
    let status = Status::of(&said);
    status.ok_or_else(|| Failure::said("The remote host did not return valid status information."))
}

/// The last a program says, however much it says.
async fn last_of(mut from: impl AsyncRead + Unpin) -> Vec<u8> {
    let (mut kept, mut piece) = (Vec::new(), [0; 4096]);
    while let Ok(read @ 1..) = from.read(&mut piece).await {
        kept.extend_from_slice(&piece[..read]);
        let over = kept.len().saturating_sub(MOST_SAID);
        kept.drain(..over);
    }
    kept
}
