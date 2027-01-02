//! Usage limits (docs/architecture/03 and 05, ADR-012; packages/runtime/src/agents/accounts/limits.ts): which accounts are
//! out, until when, and how much room each has; which account work on an agent runs on; and which other agent and model
//! could take it, by one ranking.

mod marks;
pub mod off_route;
mod ranking;
mod routes;
mod ways;
pub mod words;

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_agents::registry::Agent;
use althar_rt_store::ActError;
use althar_wire::generated::{AccountStrategy, UsageLimit};
use futures_util::future::BoxFuture;

use super::Accounts;
use super::sign_ins::SignIns;
use crate::agents::installs::Installs;
use crate::agents::models::Models;
use crate::agents::models::facts::ModelFacts;
use crate::agents::models::offered::AgentModels;
use crate::agents::{Base, off_thread};

pub use marks::{Marks, NEARLY_OUT, Out, Room, out_of};
pub(crate) use ranking::named;
pub use ranking::{Choice, Ranking, SameModels, Takeover};
pub use routes::{Routed, Routing, Standing, Unable, Why, WorkStands};
pub use ways::Pick;
pub(crate) use ways::{on_plan_provider, through};
use words::{AgentOff, Who};

/// What a project's rules say of the accounts its work runs on.
#[derive(Clone, Debug, PartialEq)]
pub struct AccountRules {
    /// It moves work through an agent's accounts (ADR-012).
    pub rotates: bool,
    /// How a new conversation's is picked, where it does.
    pub strategy: AccountStrategy,
    /// The only accounts it allows of each agent it names some of.
    pub only: Vec<(String, Vec<String>)>,
    /// What happens to work whose agent is out of usage.
    pub usage_limit: UsageLimit,
}

/// Where a project's rules are read: the policy's.
pub trait ProjectAccounts: Send + Sync {
    /// Those of a project now.
    fn of<'a>(&'a self, project_id: &'a str) -> BoxFuture<'a, Result<AccountRules, ActError>>;
}

/// What limits stand on.
pub struct LimitsParts {
    /// The accounts.
    pub accounts: Accounts,
    /// Their sign-ins.
    pub sign_ins: SignIns,
    /// The projects' rules.
    pub rules: Arc<dyn ProjectAccounts>,
    /// The agents' models.
    pub models: Models,
    /// What is known of them.
    pub facts: ModelFacts,
    /// The programs here.
    pub installs: Installs,
}

struct Shared {
    base: Base,
    parts: LimitsParts,
    /// The projects whose coordinator's sign-in is being checked behind an answer already given.
    checked_after: Mutex<HashSet<String>>,
}

/// Where work can run now. Cloning it shares it.
#[derive(Clone)]
pub struct Limits(Arc<Shared>);

/// An agent and a model, as people know them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalledAs {
    /// The agent's name, with the account's where it has more than one.
    pub agent: String,
    /// The model's.
    pub model: Option<String>,
}

impl CalledAs {
    /// As what a thread says takes it.
    pub fn who(&self) -> Who<'_> {
        Who {
            agent: &self.agent,
            model: self.model.as_deref(),
        }
    }
}

impl Limits {
    /// Those the store keeps.
    pub fn new(base: Base, parts: LimitsParts) -> Self {
        Self(Arc::new(Shared {
            base,
            parts,
            checked_after: Mutex::default(),
        }))
    }

    pub fn base(&self) -> &Base {
        &self.0.base
    }

    /// The projects whose coordinator's sign-in is being checked behind an answer.
    pub(crate) fn checked_after(&self) -> MutexGuard<'_, HashSet<String>> {
        (self.0.checked_after.lock()).unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn parts(&self) -> &LimitsParts {
        &self.0.parts
    }

    /// The models each agent offers.
    pub async fn catalog(&self) -> Result<Vec<AgentModels>, ActError> {
        self.0.parts.models.catalog().await
    }

    /// Whether the agent's program is here.
    pub(crate) async fn is_installed(&self, agent: &Arc<Agent>) -> bool {
        let (installs, agent) = (self.0.parts.installs.clone(), agent.clone());
        off_thread(move || installs.is_installed(&agent)).await
    }
}
