//! The agents as this computer has them, given to their services (apps/desktop/src/runtime/runtime.ts, `options`): the
//! registry's, the network by the proxy the environment names, secrets the app seals, and what opens a page or a line in
//! the person's own programs. Under test, a harness's agents stand in for them ([`crate::testing::agents`]).

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use althar_agents::processes::Processes;
use althar_agents::registry::{Adapters, Agent, Registry};
use althar_agents::sign_in::OpenPage;
use althar_agents::system::{Computer, Variables};
use althar_kit::background::{AfterOpen, Background, Scope};
use althar_kit::machine::name::name;
use althar_kit::machine::spawner::{Command, Lanes, Spawner};
use althar_protocol::pipe::Control;
use althar_record::Ledger;
use althar_rt_api::{Editors, OpenTerminal};
use althar_rt_place::agents::accounts::copilot::{Clients, CopilotAccounts, CopilotParts};
use althar_rt_place::agents::accounts::usage::{Sources, UsageSources};
use althar_rt_place::agents::installs::{Installs, InstallsOptions, OnDevice};
use althar_rt_place::agents::models::facts::FactsFrom;
use althar_rt_place::agents::reaching::AgentStderr;
use althar_rt_place::agents::services::{AgentServices, Given};
use althar_rt_place::agents::tools::ToolsGiven;
use althar_rt_place::agents::{Agents, Base, Roots};
use althar_rt_place::secrets::{Sealer, Secrets, SecretsUnavailable};
use althar_rt_store::{Failures, Launch, ReadError, Reads};
use althar_web::{Secret, Web};
use futures_util::future::BoxFuture;

use crate::agents_log::agents_log;
use crate::connections;
use crate::editors::EditorsHere;
use crate::environment::Environment;
use crate::on_device::Device;
use crate::sealing::{Seal, Sealing};
#[cfg(feature = "testing")]
use crate::testing::agents::Fakes;

/// What is known of models beside what their agents say (`MODEL_LIST`).
const MODEL_LIST: &str = "https://openrouter.ai/api/v1/models";

/// What starts the Codex out on the device a Flatpak's Codex adapter drives (apps/desktop/flatpak/codex-host.sh).
const CODEX_BRIDGE: &str = "/app/bin/althar-host-codex";

/// What the app's environment says of the agents.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentsGiven {
    /// The Node the app ships, which the adapters run on.
    pub node: String,
    /// A folder the adapters' packages are found from: where the app says, else the program's own.
    pub packages: PathBuf,
    /// Althar's app at GitHub for Copilot, which is no secret: a developer's, else the one this build has.
    pub copilot_client_id: Option<String>,
    /// The folder the app keeps its logs in, which what agents write to their stderr goes to; none, and it goes nowhere.
    pub logs: Option<PathBuf>,
    /// Another home the person's agents' settings are read in, as a demo or a screenshot does, so their own aren't touched.
    pub home: Option<String>,
    /// The harness's agents, in place of this computer's.
    #[cfg(feature = "testing")]
    pub fakes: Option<Fakes>,
}

/// The agents, and what else is made of what they stand on.
pub struct Begun {
    pub services: AgentServices,
    /// What opens a page in the person's browser, where it can.
    pub open_page: Option<OpenPage>,
    /// What opens a line of theirs in the person's terminal, where that can be done here.
    pub open_terminal: Option<OpenTerminal>,
    /// The person's editors here, where they are at this computer.
    pub editors: Option<Arc<dyn Editors>>,
    /// The way out of the runtime they have, which the person's connections share: one keychain, one pool of connections.
    pub outside: connections::Outside,
    /// Where it starts the processes it owns, runs' too: one identity of this runtime's for all they start.
    pub processes: Processes,
    /// What the person calls this computer, which is theirs alone.
    pub computer_name: String,
}

impl AgentsGiven {
    /// Reads it, through `variable`.
    pub fn read(variable: impl Fn(&str) -> Option<OsString>) -> Self {
        let set = |name: &str| variable(name).filter(|value| !value.is_empty());
        let text = |name: &str| set(name).and_then(|value| value.into_string().ok());
        let beside = || {
            let program = std::env::current_exe().unwrap_or_default();
            program.parent().map(PathBuf::from).unwrap_or_default()
        };
        let built = option_env!("ALTHAR_COPILOT_CLIENT_ID").filter(|id| !id.is_empty());
        let copilot = || built.map(str::to_owned).or_else(bundled_copilot);
        Self {
            node: text("ALTHAR_NODE").unwrap_or_else(|| "node".to_owned()),
            packages: set("ALTHAR_PACKAGES").map_or_else(beside, PathBuf::from),
            copilot_client_id: text("ALTHAR_COPILOT_CLIENT_ID").or_else(copilot),
            logs: set("ALTHAR_LOGS").map(PathBuf::from),
            home: text("ALTHAR_AGENT_HOME"),
            #[cfg(feature = "testing")]
            fakes: Fakes::read(&text),
        }
    }
}

/// Althar's own app at GitHub for Copilot, whose public id is in the repository, as the TypeScript's builds have it.
fn bundled_copilot() -> Option<String> {
    let bundled = include_str!("../../../../../packages/runtime/bundledApps.json");
    let bundled: serde_json::Value = serde_json::from_str(bundled).ok()?;
    Some(bundled["copilot"].as_str()?.to_owned())
}

/// The app's keychain, asked over the control channel.
pub struct AppSealer {
    pub sealing: Arc<Sealing>,
    pub control: Control,
}

impl AppSealer {
    fn ask<'a>(
        &'a self,
        what: Seal,
        value: String,
    ) -> BoxFuture<'a, Result<String, SecretsUnavailable>> {
        Box::pin(async move {
            let answer = self.sealing.ask(&self.control, what, &value).await;
            answer.map_err(|unavailable| SecretsUnavailable {
                reason: unavailable.reason,
                keyring: unavailable.keyring,
                unreadable: unavailable.unreadable,
            })
        })
    }
}

impl Sealer for AppSealer {
    fn seal(&self, value: Secret) -> BoxFuture<'_, Result<String, SecretsUnavailable>> {
        self.ask(Seal::Seal, value.told().to_owned())
    }

    fn open(&self, sealed: String) -> BoxFuture<'_, Result<Secret, SecretsUnavailable>> {
        Box::pin(async move { Ok(Secret::new(self.ask(Seal::Open, sealed).await?)) })
    }
}

/// What the agents' services are made on: what the runtime is over as it starts, and what its host keeps for it.
pub struct Standing {
    pub ledger: Ledger,
    pub reads: Reads,
    pub launch: Launch,
    pub after_open: AfterOpen,
    pub secrets: Arc<dyn Secrets>,
    /// Where what agents write to their stderr goes, where its host hears it itself; else the app's log of it.
    pub stderr: Option<AgentStderr>,
    pub failures: Failures,
}

/// Which agents there are, and what of the person's they are asked with.
struct Theirs {
    agents: Vec<Agent>,
    secrets: Arc<dyn Secrets>,
    usage: Arc<dyn UsageSources>,
}

/// The agents, on what the app gives them.
pub async fn begin(
    environment: &Environment,
    standing: Standing,
    background: &Background,
    scope: &Scope,
) -> Result<Begun, ReadError> {
    let given = &environment.agents;
    let real = given.are_real();
    let within = |name: &str| (environment.profile.join(name).to_string_lossy()).into_owned();
    let mut computer = Computer::here();
    let spawner: Arc<dyn Spawner> = Arc::new(Lanes::new());
    // The person's own agents and editors where a Flatpak's sandbox can't see them.
    let device = Device::here(&computer, spawner.as_ref())
        .await
        .map(Arc::new);
    if device.is_some() {
        // The Codex its adapter drives, out on the device, where Codex's own sandbox works.
        computer.env.set("CODEX_PATH", CODEX_BRIDGE);
    }
    let computer = Arc::new(computer);
    let web = Web::new(environment.proxies.clone());
    let processes = Processes::new(background, computer.env.clone());
    #[cfg(feature = "testing")]
    let processes = match &given.fakes {
        Some(fakes) if fakes.in_front() => processes.with_agents_in_front(),
        _ => processes,
    };
    let adapters = Adapters::new(given.node.as_str(), given.packages.clone());
    let registry = Registry::new((*computer).clone(), adapters);
    let registry = Arc::new(registry.map_err(|error| ReadError::unreadable("the agents", error))?);
    let installs = Installs::new(InstallsOptions {
        root: Some(within("agents")),
        computer: computer.clone(),
        // The person's own only on the PATH a harness gives: not in the usual places outside it, which are this computer's.
        dirs: (!real).then(Vec::new),
        on_device: device.clone().map(|device| device as Arc<dyn OnDevice>),
        downloads: Arc::new(web.clone()),
        spawner: spawner.clone(),
        clock: background.clock().clone(),
    });
    let sources = Sources::new(background, &web, &processes, spawner.clone());
    let theirs = given.theirs(environment, &registry, &installs, sources, standing.secrets)?;
    let scope = Arc::new(scope.child());
    let clients = Clients {
        usual: (given.copilot_client_id.clone()).filter(|_| real),
        ..Clients::default()
    };
    let outside = connections::Outside {
        secrets: theirs.secrets.clone(),
        web: web.clone(),
        spawner: spawner.clone(),
        env: computer.env.clone(),
    };
    let copilot = CopilotAccounts::new(CopilotParts::over(
        &web,
        theirs.secrets,
        clients,
        &environment.app_version,
        background,
        &scope,
    ));
    let roots = Roots {
        accounts: Some(within("accounts")),
        probe: computer.flatpak().map(|_| within("probe")),
    };
    let tools = ToolsGiven {
        theirs: given.settings_read_on(environment, &computer),
        folder: environment.profile.join("agent-sync"),
        skills: environment.profile.join("skills"),
    };
    let editors = environment.has_app().then(|| {
        let here = EditorsHere::new(computer.clone(), spawner.clone(), device);
        Arc::new(here) as Arc<dyn Editors>
    });
    let base = Base {
        ledger: standing.ledger,
        reads: standing.reads,
        instance: Arc::new(standing.launch.instance),
        launch: standing.launch.id.as_str().into(),
        agents: Agents::new(theirs.agents),
        computer,
        language: environment.language.as_deref().map(Arc::from),
        roots: Arc::new(roots),
        spawner: spawner.clone(),
        background: background.clone(),
        scope: scope.clone(),
        after_open: standing.after_open,
        failures: standing.failures,
    };
    // Nothing of the person's opens while a harness drives the runtime.
    let open_page =
        (real && environment.has_app()).then(|| in_browser(background, &scope, spawner.clone()));
    let services = AgentServices::begin(Given {
        base,
        registry,
        installs,
        copilot,
        processes: processes.clone(),
        web,
        tools,
        usage: theirs.usage,
        facts: real.then(|| FactsFrom {
            url: MODEL_LIST.to_owned(),
            cache: Some(within("model-facts.json")),
        }),
        open_page: open_page.clone(),
        stderr: (standing.stderr).or_else(|| agents_log(given.logs.as_deref(), background, &scope)),
    });
    let (services, computer_name) = tokio::join!(services, given.computer_name(&*spawner));
    Ok(Begun {
        services: services?,
        computer_name,
        open_page,
        open_terminal: (real && environment.has_app() && cfg!(target_os = "macos"))
            .then(|| in_terminal(spawner)),
        editors,
        outside,
        processes,
    })
}

impl AgentsGiven {
    /// Whether the agents are this computer's, and not a harness's.
    #[cfg(feature = "testing")]
    pub fn are_real(&self) -> bool {
        self.fakes.is_none()
    }

    /// Whether the agents are this computer's: in this build they always are.
    #[cfg(not(feature = "testing"))]
    pub fn are_real(&self) -> bool {
        true
    }

    /// The root a harness's phones' attestations end in, in Google's place.
    #[cfg(feature = "testing")]
    pub fn attestation_root(&self) -> Option<Vec<u8>> {
        use base64::Engine as _;
        let root = self.fakes.as_ref()?.attestation_root.as_ref()?;
        base64::engine::general_purpose::STANDARD.decode(root).ok()
    }

    /// None: in this build a phone's attestation ends in its platform's own.
    #[cfg(not(feature = "testing"))]
    pub fn attestation_root(&self) -> Option<Vec<u8>> {
        None
    }

    /// What the person calls this computer: on a Mac, the name System Settings gives it, else its host name, as elsewhere.
    /// A harness's is named as it says, never the computer running it.
    async fn computer_name(&self, spawner: &dyn Spawner) -> String {
        const SAYS_WITHIN: Duration = Duration::from_secs(2);
        #[cfg(feature = "testing")]
        if let Some(fakes) = &self.fakes {
            return (fakes.computer.clone()).unwrap_or_else(|| "Test Mac".to_owned());
        }
        if cfg!(target_os = "macos") {
            let command = Command::new("scutil").args(["--get", "ComputerName"]);
            let started = spawner.start(command.with_env_of_this_process());
            let ended = started.ended_within(|| tokio::time::sleep(SAYS_WITHIN));
            let said = ended.await.filter(|ended| ended.code == Some(0));
            let said = said.map(|ended| ended.stdout.trim().to_owned());
            if let Some(said) = said.filter(|said| !said.is_empty()) {
                return said;
            }
        }
        name()
    }

    /// This computer as the person's agents' settings are read on it: a harness's agents have a home of the profile's, and
    /// none of the variables that say where the person's are.
    fn settings_read_on(&self, environment: &Environment, computer: &Computer) -> Computer {
        let mut theirs = computer.clone();
        if !self.are_real() {
            let home = environment.profile.join("agent-home");
            theirs.home = home.to_string_lossy().into_owned();
            theirs.env = Variables::default();
        }
        if let Some(home) = &self.home {
            theirs.home.clone_from(home);
        }
        theirs
    }

    /// This computer's agents, or the harness's.
    #[cfg_attr(not(feature = "testing"), allow(unused_variables))]
    fn theirs(
        &self,
        environment: &Environment,
        registry: &Registry,
        installs: &Installs,
        sources: Sources,
        secrets: Arc<dyn Secrets>,
    ) -> Result<Theirs, ReadError> {
        #[cfg(feature = "testing")]
        if let Some(fakes) = &self.fakes {
            let mut agents = fakes.agents(registry, &environment.profile)?;
            let others = here(registry, installs).into_iter();
            agents.extend(others.filter(|agent| fakes.is_another(&agent.id)));
            return Ok(Theirs {
                agents,
                secrets: Arc::<althar_rt_place::secrets::InMemory>::default(),
                usage: Arc::new(fakes.usage(sources)),
            });
        }
        Ok(Theirs {
            agents: here(registry, installs),
            secrets,
            usage: Arc::new(sources),
        })
    }
}

/// The registry's agents, each where its program is found here.
fn here(registry: &Registry, installs: &Installs) -> Vec<Agent> {
    let located = |agent: &Agent| {
        let (installs, of) = (installs.clone(), agent.clone());
        agent.located(Arc::new(move || installs.locate(&of)))
    };
    registry.agents().iter().map(located).collect()
}

/// Whether a program of the person's took what it was given. It is theirs: Althar stopping leaves it running.
pub(crate) async fn took(spawner: &dyn Spawner, command: Command) -> bool {
    let started = spawner.start(command.with_env_of_this_process()).left();
    let ended = started.ended().await;
    ended.error.is_none() && ended.code == Some(0)
}

/// The command that opens a page (`browserCommand`): on Windows the shell's own handler for links, which takes the address
/// as it is, with no command line to quote it for.
fn browser_command(url: &str) -> Command {
    if cfg!(target_os = "macos") {
        Command::new("open").args([url])
    } else if cfg!(windows) {
        Command::new("rundll32").args(["url.dll,FileProtocolHandler", url])
    } else {
        Command::new("xdg-open").args([url])
    }
}

/// Opens a page in the person's browser: an agent's sign-in that doesn't open one itself. Nothing but a page over HTTPS.
fn in_browser(background: &Background, scope: &Scope, spawner: Arc<dyn Spawner>) -> OpenPage {
    let (background, scope) = (background.clone(), scope.child());
    Arc::new(move |url: &str| {
        if !url.starts_with("https://") {
            return;
        }
        let (command, spawner) = (browser_command(url), spawner.clone());
        background.run("Host.openPage", &scope, move |looping| async move {
            looping
                .round(async move {
                    if !took(spawner.as_ref(), command).await {
                        tracing::warn!("A page couldn't be opened in the person's browser");
                    }
                })
                .await;
        });
    })
}

/// Opens a line in a new Terminal window, for the person to run there: an agent's own sign-in for an account (ADR-012),
/// which asks for a browser or a key. Only on macOS; elsewhere it isn't opened, and the window says the line to run.
fn in_terminal(spawner: Arc<dyn Spawner>) -> OpenTerminal {
    Arc::new(move |line: String| {
        let spawner = spawner.clone();
        Box::pin(async move {
            let written = tokio::task::spawn_blocking(move || script_of(&line)).await;
            match written.map_err(std::io::Error::other).flatten() {
                Ok(script) => {
                    let open = Command::new("open").args(["-a", "Terminal"]).args([script]);
                    took(spawner.as_ref(), open).await
                }
                Err(error) => {
                    tracing::warn!(%error, "A sign-in's script couldn't be written");
                    false
                }
            }
        })
    })
}

/// The line as a script Terminal runs, in a folder of its own that only the person reads.
#[cfg(target_os = "macos")]
fn script_of(line: &str) -> std::io::Result<PathBuf> {
    use std::os::unix::fs::PermissionsExt;

    let folder = althar_kit::files::private_temp("althar-sign-in-")?.keep();
    let script = folder.join("sign-in.command");
    std::fs::write(&script, format!("#!/bin/sh\n{line}\n"))?;
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700))?;
    Ok(script)
}

#[cfg(not(target_os = "macos"))]
fn script_of(_: &str) -> std::io::Result<PathBuf> {
    Err(std::io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_where_the_agents_run_from() {
        let read = AgentsGiven::read(|name| match name {
            "ALTHAR_NODE" => Some("/app/node".into()),
            "ALTHAR_PACKAGES" => Some("/app/lib".into()),
            "ALTHAR_COPILOT_CLIENT_ID" => Some("a-developer's".into()),
            _ => None,
        });
        assert_eq!(read.node, "/app/node");
        assert_eq!(read.packages, PathBuf::from("/app/lib"));
        assert_eq!(read.copilot_client_id.as_deref(), Some("a-developer's"));
        let none = AgentsGiven::read(|_| None);
        assert_eq!(none.node, "node");
        // The id the repository has, where neither the build nor the environment gives another.
        assert!(
            none.copilot_client_id
                .is_some_and(|id| id.starts_with("Ov23"))
        );
        // Beside the program itself, where nothing says.
        assert!(!none.packages.as_os_str().is_empty());
    }
}
