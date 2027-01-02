//! The agents' own services over the scripted agents (`AgentServices`), as a runtime has them: nothing of theirs asks the
//! network, and no plan says what it has left.

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::sync::Arc;

use althar_agents::processes::Processes;
use althar_agents::registry::{Adapters, Agent, Registry};
use althar_agents::system::{Computer, Variables};
use althar_agents::usage::{CredentialsRead, EndpointRead, UsageAccount, UsageRead};
use althar_kit::background::{AfterOpen, Scope};
use althar_kit::machine::spawner::Lanes;
use althar_rt_place::agents::accounts::copilot::{Clients, CopilotAccounts, CopilotParts};
use althar_rt_place::agents::accounts::usage::UsageSources;
use althar_rt_place::agents::installs::{Installs, InstallsOptions};
use althar_rt_place::agents::services::{AgentServices, Given};
use althar_rt_place::agents::tools::ToolsGiven;
use althar_rt_place::agents::{Agents, Base, Roots};
use althar_rt_place::secrets::InMemory;
use althar_rt_store::{Failures, Launch, Reads};
use althar_web::Web;
use futures_util::future::{BoxFuture, FutureExt as _, ready};

use crate::common::support::home::Home;

/// Where no plan says anything.
struct Silent;

impl UsageSources for Silent {
    fn version(&self, _: Arc<Agent>) -> BoxFuture<'_, Option<String>> {
        ready(None).boxed()
    }

    fn channel(&self, _: Arc<Agent>, _: Variables) -> BoxFuture<'_, UsageRead> {
        ready(UsageRead::None).boxed()
    }

    fn endpoint(&self, _: String, _: UsageAccount, _: bool) -> BoxFuture<'_, EndpointRead> {
        ready(EndpointRead::None).boxed()
    }

    fn credentials(&self, _: Arc<Agent>, _: Variables) -> BoxFuture<'_, CredentialsRead> {
        let credentials = Vec::new();
        ready(CredentialsRead::Credentials { credentials }).boxed()
    }

    fn go(&self, _: Arc<Agent>, _: Variables) -> BoxFuture<'_, UsageRead> {
        ready(UsageRead::None).boxed()
    }
}

/// Althar's own copy of each agent's command, there and never run: it is the scripted one that starts.
fn installed(installs: &Installs, agents: &[Agent]) {
    for kept in agents.iter().filter_map(|agent| installs.kept_at(agent)) {
        let kept = Path::new(&kept);
        std::fs::create_dir_all(kept.parent().unwrap()).unwrap();
        std::fs::write(kept, "").unwrap();
        let runs = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(kept, runs).unwrap();
    }
}

/// The services of a launch over `agents`.
pub async fn over(
    home: &Home,
    launch: &Launch,
    scope: &Arc<Scope>,
    agents: Vec<Agent>,
) -> AgentServices {
    let root = home.root();
    let within = |name: &str| root.join(name).to_string_lossy().into_owned();
    let computer = Arc::new(Computer {
        home: within("person"),
        ..Computer::here()
    });
    let (background, spawner) = (&home.background, Arc::new(Lanes::new()));
    let web = Web::new(computer.env.proxies());
    let registry = Registry::new((*computer).clone(), Adapters::new("node", root));
    let installs = Installs::new(InstallsOptions {
        root: Some(within("agents")),
        computer: computer.clone(),
        dirs: Some(Vec::new()),
        on_device: None,
        downloads: Arc::new(web.clone()),
        spawner: spawner.clone(),
        clock: background.clock().clone(),
    });
    installed(&installs, &agents);
    let secrets = Arc::<InMemory>::default();
    let clients = Clients::default();
    let copilot = CopilotParts::over(&web, secrets, clients, "0.0.0-test", background, scope);
    let base = Base {
        ledger: home.ledger.clone(),
        reads: Reads::new(home.ledger.store().clone()),
        instance: Arc::new(launch.instance.clone()),
        launch: launch.id.as_str().into(),
        agents: Agents::new(agents),
        computer: computer.clone(),
        language: Some("en-GB".into()),
        roots: Arc::new(Roots {
            accounts: Some(within("accounts")),
            probe: Some(within("probe")),
        }),
        spawner,
        background: background.clone(),
        scope: scope.clone(),
        after_open: AfterOpen::immediate(),
        failures: Failures::default(),
    };
    let services = AgentServices::begin(Given {
        base,
        registry: Arc::new(registry.unwrap()),
        installs,
        copilot: CopilotAccounts::new(copilot),
        processes: Processes::new(background, computer.env.clone()),
        web,
        tools: ToolsGiven {
            theirs: Computer::clone(&computer),
            folder: within("agent-sync").into(),
            skills: within("skills").into(),
        },
        usage: Arc::new(Silent),
        facts: None,
        open_page: None,
        stderr: None,
    });
    services.await.unwrap()
}
