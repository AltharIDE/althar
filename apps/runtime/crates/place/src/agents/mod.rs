//! The agents the person runs and what they have at each (packages/runtime/src/agents): their accounts, the models those
//! offer, and the programs they are. What an agent is, how its command is started and what it says is `althar-agents`'; here
//! is what Althar keeps of it, and what it makes of the two.

pub mod accounts;
pub mod installs;
pub mod judging;
pub mod models;
mod probing;
pub mod reaching;
pub mod services;
mod status;
pub mod tools;

use std::sync::{Arc, PoisonError, RwLock};

use althar_agents::registry::Agent;
use althar_agents::system::Computer;
use althar_kit::background::{AfterOpen, Background, Scope};
use althar_kit::clock::SharedClock;
use althar_kit::errors::ErrorCode;
use althar_kit::machine::spawner::Spawner;
use althar_record::Ledger;
use althar_rt_store::{ActError, Failures, Instance, Reads};

use self::accounts::limits::words::Face;

/// The agents there are, as the registry has them and with those the person connected, in the order they are shown: one
/// list, which each of these modules looks in as it needs one (`Agents`, packages/runtime/src/store/instance/config.ts).
/// Cloning it shares it.
#[derive(Clone, Default)]
pub struct Agents(Arc<RwLock<Vec<Arc<Agent>>>>);

impl Agents {
    /// These.
    pub fn new(agents: impl IntoIterator<Item = Agent>) -> Self {
        let agents = agents.into_iter().map(Arc::new).collect();
        Self(Arc::new(RwLock::new(agents)))
    }

    /// Each of them now, in order.
    pub fn all(&self) -> Vec<Arc<Agent>> {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// One, where it is there.
    pub fn find(&self, id: &str) -> Option<Arc<Agent>> {
        let agents = self.0.read().unwrap_or_else(PoisonError::into_inner);
        agents.iter().find(|agent| agent.id == id).cloned()
    }

    /// One, refused where there is none of that id.
    pub fn get(&self, id: &str) -> Result<Arc<Agent>, ActError> {
        self.find(id).ok_or_else(|| unknown_agent(id))
    }

    /// Whether this very one is still among them: an agent connected again under its id is another.
    pub fn has(&self, agent: &Arc<Agent>) -> bool {
        let agents = self.0.read().unwrap_or_else(PoisonError::into_inner);
        agents.iter().any(|one| Arc::ptr_eq(one, agent))
    }

    /// Puts an agent the person connected among them: in place of the one of its id, else last.
    pub fn put(&self, agent: Agent) -> Arc<Agent> {
        let agent = Arc::new(agent);
        let mut agents = self.0.write().unwrap_or_else(PoisonError::into_inner);
        match agents.iter_mut().find(|one| one.id == agent.id) {
            Some(there) => *there = agent.clone(),
            None => agents.push(agent.clone()),
        }
        agent
    }

    /// Takes one out.
    pub fn remove(&self, id: &str) {
        let mut agents = self.0.write().unwrap_or_else(PoisonError::into_inner);
        agents.retain(|agent| agent.id != id);
    }
}

/// `UnknownAgent`.
fn unknown_agent(id: &str) -> ActError {
    let agent_id = id.to_owned();
    ErrorCode::UnknownAgent { agent_id }.into()
}

/// Where Althar keeps what is the agents' in its profile, as its host said.
#[derive(Clone, Debug, Default)]
pub struct Roots {
    /// The folders it makes for accounts; none where it can make none.
    pub accounts: Option<String>,
    /// Where an agent is asked its models, where the system's temporary folder isn't the one the device sees too (a
    /// Flatpak's).
    pub probe: Option<String>,
}

/// What these modules stand on. Cloning it shares it.
#[derive(Clone)]
pub struct Base {
    /// What they write through.
    pub ledger: Ledger,
    /// What they read on.
    pub reads: Reads,
    /// Which workspace this is.
    pub instance: Arc<Instance>,
    /// This launch's id.
    pub launch: Arc<str>,
    /// The agents there are.
    pub agents: Agents,
    /// This computer, and the environment Althar runs in.
    pub computer: Arc<Computer>,
    /// The person's language and country, as its host said ("en-GB"); none where it didn't.
    pub language: Option<Arc<str>>,
    /// Where what is theirs is kept.
    pub roots: Arc<Roots>,
    /// Starts their commands.
    pub spawner: Arc<dyn Spawner>,
    /// Starts background work, by name.
    pub background: Background,
    /// Where that work runs.
    pub scope: Arc<Scope>,
    /// What waits for the first screen.
    pub after_open: AfterOpen,
    /// What failed and was kept to where it did, for the app's crash reports.
    pub failures: Failures,
}

impl Base {
    /// The time.
    fn clock(&self) -> &SharedClock {
        self.background.clock()
    }

    /// How this computer tells it.
    pub fn face(&self) -> Face {
        Face::here(self.language.as_deref(), &self.computer.env)
    }
}

/// Work that waits on the disk, off the threads that answer. It isn't background work: whoever asked waits for it.
pub(crate) async fn off_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    match tokio::task::spawn_blocking(work).await {
        Ok(done) => done,
        Err(failed) => std::panic::resume_unwind(failed.into_panic()),
    }
}
