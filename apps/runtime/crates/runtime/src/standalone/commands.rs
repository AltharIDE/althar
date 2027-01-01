//! What each of the host's commands does and says (apps/host/src/commands/commands.ts): in words, or as JSON a desktop, an
//! update or a script of another release reads; and what one that fails ends with.

use std::borrow::Cow;

use althar_record::OpenError;
use althar_rt_host::config::configuration::configured_home;
use althar_rt_host::config::error::{Code, HostError};
use althar_rt_host::config::options::{Command, HostOptions};
use althar_rt_host::service::status::host_status;
use althar_rt_host::service::unit::{ServiceCommands, install_service, run_external};
use althar_rt_workers::WorkersErrorCode;
use althar_web::Proxies;
use serde::Serialize;
use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::workspace::{initialize, serve};
use super::{say, version};
use crate::runtime::StartError;

/// What a command has of the system it runs on.
pub struct Io {
    /// This program, by its whole path.
    pub program: String,
    /// The `PATH` it runs with, which a unit it installs has too.
    pub path: String,
    /// Where systemd hears that the workspace is up, where it started it.
    pub notify_socket: Option<String>,
    /// The proxies its own requests go by.
    pub proxies: Proxies,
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
                let code = match error.code {
                    WorkersErrorCode::UnsafePermissions => Code::UnsafePermissions,
                    WorkersErrorCode::InvalidConfig => Code::InvalidConfig,
                    WorkersErrorCode::HostUnavailable => Code::HostUnavailable,
                    WorkersErrorCode::StorageUnavailable => Code::StorageUnavailable,
                };
                let error = HostError::new(code, error.message.clone());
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
            let ready = async |ready: super::workspace::Ready| {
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
            serve(options, io, stop, ready).await?
        }
        _ => {
            let done = stop.run_until_cancelled(finite(options, io, &out)).await;
            done.transpose()?
        }
    };
    Ok(over.map_or(Ended::Interrupted, |()| Ended::Done))
}

/// How a command says what it did.
struct Out(bool);

impl Out {
    fn say(&self, value: &impl Serialize, words: &str) {
        match serde_json::to_string(value) {
            Ok(value) if self.0 => say(&value),
            _ => say(words),
        }
    }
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
            let commands = ServiceCommands {
                program: vec![io.program.clone()],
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
        _ => {
            let words = format!(
                "This host ({}) doesn’t have this command yet. Use the one its release carries.",
                version()
            );
            return Err(HostError::new(Code::UnsupportedPlatform, words).into());
        }
    }
    Ok(())
}
