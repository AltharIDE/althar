//! The agents' services, made of each other once for a runtime (packages/runtime/src/runtime.ts, `layer`): what its host
//! gives, and each on those below it. What runs on its own from then on begins here.

use std::sync::Arc;

use althar_agents::connection::Connector;
use althar_agents::native::Natives;
use althar_agents::processes::Processes;
use althar_agents::registry::Registry;
use althar_agents::sign_in::OpenPage;
use althar_rt_store::{ActError, ReadError};
use althar_web::Web;
use futures_util::future::BoxFuture;

use super::Base;
use super::accounts::copilot::CopilotAccounts;
use super::accounts::limits::{AccountRules, Limits, LimitsParts, ProjectAccounts};
use super::accounts::sign_ins::SignIns;
use super::accounts::signing_in::{AccountSignIns, Changed};
use super::accounts::usage::{PlanUsage, UsageSources};
use super::accounts::{Account, Accounts};
use super::installs::Installs;
use super::installs::catalog::{AgentCatalog, CatalogParts};
use super::models::facts::{FactsFrom, ModelFacts};
use super::models::{Models, ModelsParts};
use super::reaching::{AgentStderr, Reaches, Reaching};
use super::tools::{AgentTools, ToolsGiven};
use crate::policy::revisions::Policies;

/// What a host gives.
pub struct Given {
    /// What they stand on, with the agents there are, each where Installs finds it.
    pub base: Base,
    /// What makes an agent the person connects.
    pub registry: Arc<Registry>,
    /// The programs here.
    pub installs: Installs,
    /// Copilot's sign-ins.
    pub copilot: CopilotAccounts,
    /// What their processes run by.
    pub processes: Processes,
    /// The network.
    pub web: Web,
    /// Where the person's own servers and skills are.
    pub tools: ToolsGiven,
    /// Where plan usage is read.
    pub usage: Arc<dyn UsageSources>,
    /// Where what is known of models is; none, and nothing is known.
    pub facts: Option<FactsFrom>,
    /// Opens a page in the person's browser, where it can.
    pub open_page: Option<OpenPage>,
    /// Hears what their processes write to stderr.
    pub stderr: Option<AgentStderr>,
}

/// The agents' services. Cloning them shares them.
#[derive(Clone)]
pub struct AgentServices {
    /// What they stand on.
    pub base: Base,
    /// How an agent is reached.
    pub reaches: Arc<dyn Reaches>,
    /// Where one reached is connected to.
    pub connector: Connector,
    /// The programs here.
    pub installs: Installs,
    /// The accounts.
    pub accounts: Accounts,
    /// Their sign-ins, as they stand.
    pub sign_ins: SignIns,
    /// Their sign-ins under way in Althar.
    pub signing_in: AccountSignIns,
    /// What their plans have left.
    pub plan_usage: PlanUsage,
    /// The models they offer.
    pub models: Models,
    /// What is known of models: their prices, how well they do.
    pub facts: ModelFacts,
    /// Where work can run now.
    pub limits: Limits,
    /// The agents a person connects.
    pub catalog: AgentCatalog,
    /// The person's own servers and skills.
    pub tools: AgentTools,
}

/// The projects' rules, as the policy keeps them.
struct RulesKept(Policies);

impl ProjectAccounts for RulesKept {
    fn of<'a>(&'a self, project_id: &'a str) -> BoxFuture<'a, Result<AccountRules, ActError>> {
        Box::pin(async move {
            let rules = self.0.current(project_id).await?.rules;
            let accounts = rules.accounts();
            Ok(AccountRules {
                rotates: accounts.rotate,
                strategy: rules.account_strategy(),
                only: accounts.only.map(|only| only.0).unwrap_or_default(),
                usage_limit: rules.usage_limit(),
            })
        })
    }
}

/// What follows an account's sign-in changed.
fn changed(models: &Models, sign_ins: &SignIns, plan_usage: &PlanUsage) -> Changed {
    let (models, sign_ins, plan_usage) = (models.clone(), sign_ins.clone(), plan_usage.clone());
    Arc::new(move |account: Account| {
        let (models, sign_ins, plan_usage) = (models.clone(), sign_ins.clone(), plan_usage.clone());
        Box::pin(async move {
            models.forget_account(&account.id);
            sign_ins.account(&account, true).await;
            plan_usage.retell().await;
        })
    })
}

impl AgentServices {
    /// Them over what a host gives, with what runs on its own begun.
    pub async fn begin(given: Given) -> Result<Self, ReadError> {
        let Given {
            base,
            registry,
            installs,
            copilot,
            processes,
            web,
            tools,
            usage,
            facts,
            open_page,
            stderr,
        } = given;
        let providers = copilot.clone();
        let reaches: Arc<dyn Reaches> = Arc::new(Reaching::new(
            Natives::new(&processes, &web),
            Arc::new(move |account_id: &str| providers.provider(account_id)),
            stderr,
        ));
        let connector = Connector::new(&processes);
        let facts = match facts {
            Some(from) => ModelFacts::reading(&base, Arc::new(web.clone()), from).await,
            None => ModelFacts::new(),
        };
        let tools = AgentTools::begin(&base, tools, registry.clone(), installs.clone(), &web);
        // Before anything lists the agents, those the person connected are among them.
        let catalog = AgentCatalog::opened(CatalogParts {
            base: base.clone(),
            registry,
            installs: installs.clone(),
            reaches: reaches.clone(),
            processes: processes.clone(),
            downloads: Arc::new(web),
        })
        .await?;
        let accounts = Accounts::new(base.clone(), Arc::new(copilot.clone()));
        let sign_ins = SignIns::new(base.clone(), accounts.clone(), copilot.clone());
        let models = Models::new(
            base.clone(),
            ModelsParts {
                accounts: accounts.clone(),
                sign_ins: sign_ins.clone(),
                installs: installs.clone(),
                reaches: reaches.clone(),
                connector: connector.clone(),
            },
        );
        models.begin();
        let plan_usage = PlanUsage::new(base.clone(), accounts.clone(), sign_ins.clone(), usage);
        plan_usage.begin();
        let rules = Policies::new(
            base.ledger.clone(),
            base.reads.clone(),
            (*base.instance).clone(),
        );
        let limits = Limits::new(
            base.clone(),
            LimitsParts {
                accounts: accounts.clone(),
                sign_ins: sign_ins.clone(),
                rules: Arc::new(RulesKept(rules)),
                models: models.clone(),
                facts: facts.clone(),
                installs: installs.clone(),
            },
        );
        let signing_in = AccountSignIns::new(
            base.clone(),
            accounts.clone(),
            copilot,
            &processes,
            open_page,
            changed(&models, &sign_ins, &plan_usage),
        );
        Ok(Self {
            base,
            reaches,
            connector,
            installs,
            accounts,
            sign_ins,
            signing_in,
            plan_usage,
            models,
            facts,
            limits,
            catalog,
            tools,
        })
    }
}
