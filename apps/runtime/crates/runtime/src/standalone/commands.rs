//! What each of the host's commands does and says (apps/host/src/commands/commands.ts): in words, or as JSON a desktop, an
//! update or a script of another release reads; and what one that fails ends with.

use std::borrow::Cow;
use std::io::IsTerminal as _;
use std::path::{Path, PathBuf};

use althar_kit::clock::{Clock as _, SystemClock};
use althar_record::OpenError;
use althar_rt_host::config::configuration::configured_home;
use althar_rt_host::config::error::{Code, HostError};
use althar_rt_host::config::options::{Command, HostOptions};
use althar_rt_host::network::configuration::{configure_network, disable_network};
use althar_rt_host::network::owner::claim_owner;
use althar_rt_host::network::pairing;
use althar_rt_host::network::stdio::{Bridged, serve_stdio};
use althar_rt_host::service::status::host_status;
use althar_rt_host::service::unit::{ServiceCommands, install_service, run_external};
use althar_rt_host::updates::controller::{Purpose, assert_managed, commit_ready};
use althar_rt_host::updates::info::ReleaseInfo;
use althar_rt_host::updates::store::{ENTRY, load};
use althar_rt_host::worker_port::configure_workers;
use althar_web::Proxies;
use serde::Serialize;
use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::workspace::{initialize, serve};
use super::{say, updating, version, workers};
use crate::runtime::StartError;

/// What a command has of the system it runs on.
pub struct Io {
    /// The release this runs from, and this program of it.
    pub running: PathBuf,
    pub program: PathBuf,
    /// The `PATH` it runs with, which a unit it installs has too.
    pub path: String,
    /// Where systemd hears that the workspace is up, where it started it.
    pub notify_socket: Option<String>,
    /// The installation whose lock the updater's service holds as it runs this.
    pub update_locked: Option<String>,
    /// The proxies its own requests go by.
    pub proxies: Proxies,
}

impl Io {
    /// What starts this program again, by a service above all: as every release is started, where this is one.
    pub fn starts(&self) -> Vec<String> {
        let (node, entry) = (self.running.join("node/bin/node"), self.running.join(ENTRY));
        let words = match node.exists() && entry.exists() {
            true => vec![node, entry],
            false => vec![self.program.clone()],
        };
        let words = words.iter().map(|word| word.to_string_lossy().into_owned());
        words.collect()
    }
}

/// How a command ended that didn't fail.
#[derive(Debug, PartialEq, Eq)]
pub enum Ended {
    Done,
    Interrupted,
}

/// Why a command failed.
#[derive(Debug)]
pub enum Failed {
    Host(HostError),
    Start(StartError),
    /// What nobody expected: a diagnostic of its own, never words for a terminal, as it may say what is private.
    Other(#[allow(dead_code)] String),
}

impl Failed {
    /// What whoever ran the command is told, and the code it ends with.
    pub fn said(&self) -> (Cow<'static, str>, u8) {
        let unexpected =
            "The host stopped unexpectedly. Inspect its operational journal for the cause.";
        let (words, code) = match self {
            Self::Host(error) => return (error.message.clone(), error.exit_code()),
            Self::Start(StartError::Workers(error)) => {
                let error = HostError::from(error.clone());
                return (error.message.clone(), error.exit_code());
            }
            Self::Start(StartError::Store(OpenError::DatabaseInUse { .. })) => (
                "Another runtime owns this profile. Stop that service before provisioning or starting another workspace.",
                75,
            ),
            Self::Start(StartError::Store(OpenError::DatabaseInMaintenance { .. })) => (
                "This profile is reserved for update or recovery. Check its managed host update status before opening it.",
                75,
            ),
            Self::Start(StartError::Store(OpenError::DatabaseSchemaTooNew { .. })) => (
                "This database was updated by newer code. Start a compatible host release; do not downgrade it in place.",
                78,
            ),
            Self::Start(StartError::Store(
                OpenError::MigrationFailed { .. }
                | OpenError::ForeignKeyViolations { .. }
                | OpenError::BackupFailed { .. },
            )) => (
                "The host could not prepare its database safely. Inspect its journal and the profile’s backups before retrying.",
                78,
            ),
            Self::Start(_) | Self::Other(_) => (unexpected, 1),
        };
        (words.into(), code)
    }
}

/// Runs a command until it is over, or told to `stop`.
pub async fn run(
    options: &HostOptions,
    io: &Io,
    stop: &CancellationToken,
) -> Result<Ended, Failed> {
    let out = Out(options.json);
    let over = match options.command {
        // Each of these stops its runtime, and is over.
        Command::Init => match initialize(options, io, stop).await? {
            Some(made) => {
                let words = format!(
                    "Workspace initialized: {}\nProfile: {}\nKeep the master key backup separate from this profile.",
                    made.workspace_id, made.profile
                );
                out.say(&made, &words);
                Some(())
            }
            None => None,
        },
        Command::Serve => {
            let info = ReleaseInfo::here(&version());
            let managed = options.installation.as_ref().map(PathBuf::from);
            let permit = match &managed {
                None => None,
                Some(root) => assert_managed(root, &io.running, &info, Purpose::Serve)?.permit()?,
            };
            let ready = async |ready: super::workspace::Ready| {
                if let Some(root) = &managed {
                    let checked = host_status(&options.profile, false, None).await?;
                    commit_ready(root, &checked.workspace_id, &info)?;
                }
                if let Some(socket) = &io.notify_socket {
                    let args = vec!["--ready".to_owned(), format!("--pid={}", ready.pid)];
                    let env = vec![("NOTIFY_SOCKET".to_owned(), socket.clone())];
                    run_external("systemd-notify", args, env).await?;
                }
                let port = ready.worker_port;
                let port = port.map(|port| format!("\nWorker listener on port {port}"));
                let words = format!("Workspace ready: {}", ready.workspace_id);
                out.say(&ready, &(words + &port.unwrap_or_default()));
                Ok(())
            };
            serve(options, (io, permit), stop, ready).await?
        }
        _ => {
            let done = stop.run_until_cancelled(finite(options, io, &out)).await;
            done.transpose()?
        }
    };
    Ok(over.map_or(Ended::Interrupted, |()| Ended::Done))
}

/// How a command says what it did.
pub struct Out(bool);

impl Out {
    pub fn say(&self, value: &impl Serialize, words: &str) {
        match serde_json::to_string(value) {
            Ok(value) if self.0 => say(&value),
            _ => say(words),
        }
    }
}

/// The service a workspace runs as: its managed installation's, where this profile is the one it runs, else the one named.
fn service_of(options: &HostOptions) -> String {
    let installed = load(Path::new(&options.update_root)).ok();
    let profile = std::fs::canonicalize(&options.profile).unwrap_or_default();
    let its = installed.filter(|one| Path::new(&one.config.profile) == profile);
    its.map_or_else(
        || options.service_name.clone(),
        |one| one.config.service_name,
    )
}

/// The commands that start no runtime.
async fn finite(options: &HostOptions, io: &Io, out: &Out) -> Result<(), Failed> {
    match options.command {
        Command::Status => {
            let status = host_status(&options.profile, options.wait, None).await?;
            let words = format!(
                "Workspace ready: {} (host {}, API {})",
                status.workspace_id, status.version, status.api_version
            );
            out.say(&status, &words);
        }
        Command::InstallService => {
            let configured = configured_home(options, false).await?;
            if let Some(root) = &options.installation {
                let installed = load(Path::new(root))?.config;
                let same = installed.profile == configured.profile
                    && installed.worktrees == configured.worktrees
                    && installed.service_name == configured.service_name;
                if !same {
                    let words = "This installation belongs to another workspace, worktree location or service.";
                    return Err(HostError::new(Code::UpdateFailed, words).into());
                }
            }
            let commands = ServiceCommands {
                program: io.starts(),
                path: io.path.clone(),
                run: &run_external,
            };
            let unit = install_service(&configured, commands).await?;
            let name = format!("{}.service", options.service_name);
            let start = match options.start {
                true => String::new(),
                false => format!("\nStart with systemctl --user enable --now {name}."),
            };
            out.say(
                &json!({ "unit": unit, "name": name, "started": options.start }),
                &format!("Installed {name}.{start}\nRestart a running service explicitly to apply changes to its configuration."),
            );
        }
        Command::ConfigureNetwork => {
            let configured = configured_home(options, false).await?;
            let network = configure_network(&configured, SystemClock.now_millis()).await?;
            let words = format!(
                "Direct access configured: {}\nRestart the host explicitly to apply this setting.",
                network.origin
            );
            out.say(&network, &words);
        }
        Command::DisableNetwork => {
            let configured = configured_home(options, false).await?;
            disable_network(&configured.profile).await?;
            out.say(
                &json!({ "enabled": false }),
                "Direct access disabled for the next start. Restart the host to close its listener.",
            );
        }
        Command::Pair => {
            let configured = configured_home(options, false).await?;
            let invitation = pairing::issue_pairing(&configured).await?;
            let words = format!(
                "Workspace: {}\nPairing code (single use, expires in five minutes):\n{}\nFor a phone, show this link as a QR; its camera opens it:\n{}",
                invitation.workspace_id, invitation.code, invitation.link
            );
            out.say(&invitation, &words);
        }
        Command::Devices => {
            let page = pairing::list_devices(options).await?;
            out.say(&page, &pairing::devices_said(&page));
        }
        Command::RevokeDevice => {
            pairing::revoke_device(options).await?;
            out.say(
                &json!({ "deviceId": options.revoke_device_id, "revoked": true }),
                "Device access revoked. Its live connections close; work already admitted may finish.",
            );
        }
        Command::ClaimOwner => {
            let claimed = claim_owner(options, &service_of(options)).await?;
            let is = if claimed.enrolled { "is now" } else { "is" };
            let already = if claimed.enrolled { "" } else { " already" };
            let words = format!(
                "This window {is} the workspace’s owner{already}: {}",
                claimed.device_id
            );
            out.say(&claimed, &words);
        }
        Command::ConfigureWorkers | Command::DisableWorkers => {
            let configured = configured_home(options, false).await?;
            let enabled = configure_workers(&configured).await?;
            let stands = if enabled { "configured" } else { "disabled" };
            out.say(
                &json!({ "enabled": enabled }),
                &format!("Worker listener {stands}. Restart the workspace to apply this setting."),
            );
        }
        Command::EnrollWorker
        | Command::RevokeWorker
        | Command::WorkerRun
        | Command::WorkerProjectRun
        | Command::WorkerCancel
        | Command::WorkerResult
        | Command::WorkerLog => {
            let configured = configured_home(options, false).await?;
            workers::run(&configured, out).await?;
        }
        Command::ConnectStdio => {
            if std::io::stdin().is_terminal() || std::io::stdout().is_terminal() {
                let words = "connect-stdio is a framed client transport. Run it through an Althar SSH client, without a terminal.";
                return Err(HostError::invalid(words).into());
            }
            let to = Bridged {
                profile: &options.profile,
                workspace_id: options.expected_home.as_deref().unwrap_or_default(),
                api_version: options.client_api_version.unwrap_or_default(),
                device: options.bridge_device.as_deref(),
            };
            serve_stdio(to, (tokio::io::stdin(), tokio::io::stdout())).await?;
        }
        command => updating::run(command, options, io, out).await?,
    }
    Ok(())
}
