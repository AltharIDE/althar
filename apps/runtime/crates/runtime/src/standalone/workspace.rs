//! The workspace's runtime as its own service runs it (apps/host/src/workspace/workspace.ts), and as its operator sets it up.
//! No client's connection, terminal or window owns its life: it goes on until it is told to stop.

use std::sync::Arc;

use althar_kit::background::{AfterOpen, Background, Scope};
use althar_rt_host::config::configuration::configured_home;
use althar_rt_host::config::error::HostError;
use althar_rt_host::config::options::HostOptions;
use althar_rt_host::service::vault::{Vault, VaultOptions, initialize_vault};
use althar_wire::API_VERSION;
use serde::Serialize;
use tokio_util::sync::CancellationToken;

use super::commands::{Failed, Io};
use super::journal::journal;
use super::{network, version};
use crate::environment::{Environment, RunFor};
use crate::ground::Ground;
use crate::runtime::{App, Runtime, StartError, UnderWay};

/// A workspace that was made, or is set up again.
#[derive(Debug, Serialize)]
pub struct Initialized {
    #[serde(rename = "homeId")]
    pub workspace_id: String,
    pub profile: String,
    pub worktrees: String,
    pub projects: Vec<String>,
}

/// A workspace that is up: its id under the name it had first, as a desktop or a script of any release reads it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ready {
    pub state: &'static str,
    #[serde(rename = "homeId")]
    pub workspace_id: String,
    pub host_device_id: String,
    pub api_version: i64,
    pub version: String,
    pub pid: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worker_port: Option<u16>,
}

/// Runs the workspace's runtime for as long as `work` with it lasts, or until it is told to `stop`: none then. Either way its
/// agents stop and are recorded, and the profile is let go of.
async fn run<T>(
    (options, vault): (&HostOptions, &Vault),
    run_for: RunFor,
    (io, permit, stop): (&Io, Option<String>, &CancellationToken),
    work: impl AsyncFnOnce(&Runtime) -> Result<T, Failed>,
) -> Result<Option<T>, Failed> {
    // Its agents' adapters run on the Node its release carries.
    let node = io.running.join("node").join("bin").join("node");
    let node = node.exists().then(|| node.into_os_string());
    let variable = |name: &str| match name {
        "ALTHAR_NODE" => std::env::var_os(name).or_else(|| node.clone()),
        _ => std::env::var_os(name),
    };
    let environment =
        Environment::of_service(options, &version(), run_for, io.proxies.clone(), variable);
    let ground = Ground::read(variable).map_err(|error| Failed::Other(error.to_string()))?;
    let background = Background::new(ground.clock.clone());
    let scope = Scope::new();
    let app = App {
        secrets: Arc::new(vault.clone()),
        stderr: Some(journal(&background, &scope)),
        permit,
        draws: None,
        agents: None,
    };
    let under_way = UnderWay::default();
    let after_open = AfterOpen::immediate();
    let asks = (app, &under_way);
    let starting = Runtime::start(&environment, ground, asks, after_open, &background, &scope);
    let started = stop.run_until_cancelled(starting).await;
    let (runtime, done) = match started {
        None => (None, Ok(None)),
        Some(Err(error)) => (None, Err(Failed::Start(error))),
        Some(Ok(runtime)) => {
            let done = stop.run_until_cancelled(work(&runtime)).await;
            (Some(runtime), done.transpose())
        }
    };
    match &runtime {
        Some(runtime) => runtime.quit().await,
        None => under_way.quit().await,
    }
    scope.close().await;
    match runtime {
        Some(runtime) => runtime.stop().await,
        // One that failed before it was up says no end, as the next launch follows a failure; but for one whose workers alone
        // couldn't be listened for.
        None if matches!(&done, Err(Failed::Start(error)) if !matches!(error, StartError::Workers(_))) =>
            {}
        None => under_way.stop().await,
    }
    done
}

/// Makes a workspace where there is none, and opens the folders its operator names as its projects. Nothing reaches it
/// meanwhile, and nobody's turn starts.
pub async fn initialize(
    options: &HostOptions,
    io: &Io,
    stop: &CancellationToken,
) -> Result<Option<Initialized>, Failed> {
    let options = configured_home(options, true).await?;
    initialize_vault(VaultOptions::of(&options)).await?;
    let vault = Vault::open(VaultOptions::of(&options)).await?;
    let made = run(
        (&options, &vault),
        RunFor::SettingUp,
        (io, None, stop),
        async |runtime| {
            let mut projects = Vec::new();
            for path in &options.projects {
                let opened = runtime.open_project(path.clone()).await;
                let opened = opened.map_err(|error| Failed::Other(error.to_string()))?;
                projects.push(opened.project_id);
            }
            Ok(Initialized {
                workspace_id: runtime.instance().workspace_id.clone(),
                profile: options.profile.clone(),
                worktrees: options.worktrees.clone(),
                projects,
            })
        },
    );
    let made = made.await;
    vault.close().await;
    made
}

/// Serves a workspace until it is told to stop, saying once it is `ready`. `permit` opens its store while an update of its
/// installation has it reserved.
pub async fn serve(
    options: &HostOptions,
    (io, permit): (&Io, Option<String>),
    stop: &CancellationToken,
    ready: impl AsyncFnOnce(Ready) -> Result<(), Failed>,
) -> Result<Option<()>, Failed> {
    let options = configured_home(options, false).await?;
    let vault = Vault::open(VaultOptions::of(&options)).await?;
    let served = run(
        (&options, &vault),
        RunFor::Service,
        (io, permit, stop),
        async |runtime| {
            let fingerprint = network::serve(runtime, &options).await?;
            // Its operator and a window over SSH pair devices and add workers through it, as a workspace's service lets them.
            let listening = (runtime.command_line())
                .listen(fingerprint.as_deref())
                .await;
            listening.map_err(|error| Failed::Other(error.to_string()))?;
            let instance = runtime.instance();
            ready(Ready {
                state: "ready",
                workspace_id: instance.workspace_id.clone(),
                host_device_id: instance.device_id.clone(),
                api_version: API_VERSION,
                version: version(),
                pid: std::process::id(),
                worker_port: runtime.worker_port(),
            })
            .await?;
            stop.cancelled().await;
            Ok(())
        },
    );
    let served = served.await;
    vault.close().await;
    served
}

impl From<HostError> for Failed {
    fn from(error: HostError) -> Self {
        Self::Host(error)
    }
}
