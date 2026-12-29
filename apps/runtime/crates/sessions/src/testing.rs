//! The agents of a test: the scripted fake one (packages/provider-adapters/src/testing/fakeAgentMain.ts) as Claude Code and as
//! Codex, a process as any other, with everything the registry says of the two but how they are started and asked
//! (apps/desktop/src/runtime/fakeAgents.ts, which the conformance harness holds the TypeScript runtime with).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use althar_agents::connection::{ConfigOption, Transport};
use althar_agents::registry::{Adapters, Agent, Entry, LaunchSpec, NoLaunch, Registry, Sandbox};
use althar_agents::system::{Computer, Variables};
use althar_agents::usage::UsageWindow;
use althar_kit::background::Latch;
use althar_kit::errors::ErrorCode;
use althar_record::Ledger;
use althar_record::rusqlite::{Connection, params};
use althar_record::{Writing, set};
use althar_rt_place::agents::accounts::{Account, USUAL};
use althar_rt_place::agents::reaching::{Start, launch_in, without_sign_ins};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};
use futures_util::future::{BoxFuture, FutureExt};
use serde_json::{Value, json};

use crate::lead_choice::LeadChoice;
use crate::sessions::errors::SessionFailed;
use crate::sessions::ports::{
    AgentsHere, Further, Gone, Named, Picking, Route, Routing, SameModel,
};
use crate::stand_in::StandIn;

/// What starts the fake agent.
pub struct Program {
    pub command: String,
    pub args: Vec<String>,
    pub env: Variables,
    /// The variables it is given of this process's own.
    pub inherit: Vec<String>,
}

/// What a test says of the agents where they are asked: where work goes, what is spent. Otherwise all is as asked, and has
/// room.
#[derive(Default)]
pub struct Says {
    /// Where work asked of an agent, by its id, runs instead.
    pub routes: HashMap<String, Route>,
    /// Another agent that offers a model, by the model's id.
    pub further: HashMap<String, Further>,
    /// Until when an agent, by its id, has nothing left.
    pub spent: HashMap<String, String>,
    /// The models an agent listed lately.
    pub listed_lately: Vec<String>,
    /// The models it was heard to have stopped listing.
    pub gone: Vec<String>,
    /// What each start waits for before its agent's process is started.
    pub held: Option<Arc<Latch>>,
    /// What each start breaks down with as its agent is reached.
    pub panics: Option<String>,
    /// What each agent was started with, in order.
    pub reached: Vec<LaunchSpec>,
    /// A program started in the agent's place, with its arguments: one that isn't there, or that never answers.
    pub instead: Option<(String, Vec<String>)>,
    /// The agents turned off, by their ids.
    pub off: Vec<String>,
    /// Until when an account, by its agent's id, has nothing left.
    pub out: HashMap<String, String>,
    /// How many times it can't be read whether an agent is turned off, from now on.
    pub unreadable: usize,
    /// Has a turn that reaches its account's limit break down as its end is said.
    pub panics_at_limit: bool,
    /// The accounts read again after a turn reached their limit, by their agents' ids.
    pub limited: Vec<String>,
}

pub struct FakeAgents {
    agents: HashMap<String, Arc<Agent>>,
    ledger: Ledger,
    device_id: String,
    homes: PathBuf,
    says: Mutex<Says>,
}

/// The registry's entry of an agent, but for how it is started, asked and signed in.
fn entry_of(real: &Entry, program: &Program, homes: &Path) -> Result<Entry, serde_json::Error> {
    let mut entry = serde_json::to_value(real)?;
    let login = entry["signIn"]["login"].take();
    let Value::Object(fields) = &mut entry else {
        return serde_json::from_value(entry);
    };
    // Its commands run in no sandbox, and it drives no program of its own.
    for left_out in ["service", "holds", "program", "cli", "ready", "version"] {
        fields.remove(left_out);
    }
    let usual = homes.join(&real.id);
    let said = [
        (
            "launch",
            json!({
                "command": program.command,
                "args": program.args,
                "env": program.env,
                "inheritEnv": program.inherit,
            }),
        ),
        (
            "modes",
            json!({ "ask": "ask", "readOnly": "read-only", "reader": "read-only" }),
        ),
        (
            "options",
            json!({ "mode": "mode", "model": "model", "effort": "effort" }),
        ),
        // Signed in to a plan, as a scripted agent has nothing to ask.
        (
            "signIn",
            json!({
                "status": { "command": "true", "args": [] },
                "read": { "always": true },
                "paidBy": { "always": "plan" },
                "login": login,
            }),
        ),
        (
            "home",
            json!({
                "variable": "ALTHAR_FAKE_HOME",
                "usual": { "else": usual.to_string_lossy() },
                "shared": { "only": [] },
            }),
        ),
        (
            "permissions",
            json!({
                "rejectAndContinue": ["decline"],
                "rejectAndStop": ["cancel"],
                "carryOn": "decline",
                "allowScopes": {
                    "allow_once": "once",
                    "allow_permissions_turn": "turn",
                    "allow_permissions_turn_strict_auto_review": "turn",
                },
            }),
        ),
        (
            "permissionJudge",
            json!({ "sessionMeta": { "fake": { "tools": [] } } }),
        ),
    ];
    for (field, value) in said {
        fields.insert(field.to_owned(), value);
    }
    serde_json::from_value(entry)
}

impl FakeAgents {
    /// Claude Code and Codex, each `program`, with their homes under `homes`.
    pub fn new(
        program: &Program,
        homes: PathBuf,
        ledger: Ledger,
        device_id: String,
    ) -> Result<Self, serde_json::Error> {
        let adapters = Adapters::new("node", &homes);
        let registry = Registry::with_sandbox(Computer::here(), adapters, Sandbox::found(false))?;
        let mut agents = HashMap::new();
        for id in ["claude-code", "codex"] {
            if let Some(real) = registry.get(id) {
                let agent = registry.agent(entry_of(real, program, &homes)?);
                agents.insert(id.to_owned(), Arc::new(agent));
            }
        }
        Ok(Self {
            agents,
            ledger,
            device_id,
            homes,
            says: Mutex::default(),
        })
    }

    /// Them, in their order.
    pub fn agents(&self) -> Vec<Agent> {
        let mut agents: Vec<_> = self.agents.values().map(|one| Agent::clone(one)).collect();
        agents.sort_by(|one, other| one.id.cmp(&other.id));
        agents
    }

    /// Changes what is said of the agents from here on.
    pub fn says<T>(&self, change: impl FnOnce(&mut Says) -> T) -> T {
        change(&mut self.says.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// An account in its agent's usual folder.
fn account(id: String, agent_id: &str, name: String) -> Account {
    Account {
        id,
        agent_id: agent_id.to_owned(),
        name,
        home: None,
        position: 0,
        adopted_from: None,
        sign_in_host: None,
    }
}

/// An agent's first account on the device, or the one asked for.
fn account_in(
    connection: &Connection,
    device_id: &str,
    picking: &Picking,
) -> Result<Option<Account>, ReadError> {
    let asked = (picking.account_id.as_ref()).or(picking.prefer_account_id.as_ref());
    first(
        connection,
        "SELECT id, name FROM agent_accounts
        WHERE device_id = ?1 AND agent_id = ?2 AND removed_at IS NULL
        ORDER BY id IS NOT ?3, position, created_at LIMIT 1",
        params![device_id, picking.agent_id, asked],
        |row| {
            let (id, name) = (row.get(0)?, row.get(1)?);
            Ok(account(id, &picking.agent_id, name))
        },
    )
}

/// Its usual one, made the first time the agent is asked for.
fn usual(writing: &Writing<'_>, device_id: &str, agent_id: &str) -> Result<Account, ActError> {
    let id = writing.id::<althar_domain::kinds::AgentAccount>()?;
    let account = account(id, agent_id, USUAL.to_owned());
    writing.insert(&set!("agent_accounts";
        "id" => account.id.clone(),
        "agent_id" => account.agent_id.clone(),
        "device_id" => device_id.to_owned(),
        "name" => account.name.clone(),
        "position" => 0,
        "created_at" => writing.timestamp()?,
    ))?;
    Ok(account)
}

fn ready<'a, T: Send + 'a>(value: T) -> BoxFuture<'a, T> {
    std::future::ready(value).boxed()
}

impl AgentsHere for FakeAgents {
    fn agent(&self, agent_id: &str) -> Result<Arc<Agent>, ActError> {
        let unknown = || ErrorCode::UnknownAgent {
            agent_id: agent_id.to_owned(),
        };
        let agent = self.agents.get(agent_id).cloned();
        agent.ok_or_else(|| unknown().into())
    }

    fn pick(&self, picking: Picking) -> BoxFuture<'_, Result<Account, ActError>> {
        let device_id = self.device_id.clone();
        let picked = self.ledger.write(None, move |writing| {
            let known = writing.read(|connection| {
                Ok::<_, ActError>(account_in(connection, &device_id, &picking)?)
            })?;
            match known {
                Some(known) => Ok(known),
                None => usual(writing, &device_id, &picking.agent_id),
            }
        });
        picked.boxed()
    }

    fn env(&self, _: &Account) -> Variables {
        Variables::none()
    }

    fn home(&self, agent: &Agent, _: &Account) -> String {
        self.homes.join(&agent.id).to_string_lossy().into_owned()
    }

    fn prepare<'a>(&'a self, _: &'a Account) -> BoxFuture<'a, ()> {
        let held = self.says(|says| says.held.clone());
        async move {
            if let Some(held) = held {
                held.wait().await;
            }
        }
        .boxed()
    }

    fn reach(&self, agent: Arc<Agent>, start: Start) -> BoxFuture<'_, Result<Transport, NoLaunch>> {
        let (instead, panics) = self.says(|says| (says.instead.clone(), says.panics.clone()));
        if let Some(said) = panics {
            std::panic::panic_any(said);
        }
        // As the registry's are (`Reaching`), but for Althar's own agent, which there is none of here.
        let signed_out = self.homes.join("signed-out").to_string_lossy().into_owned();
        let reach = move || {
            let signed_out = (start.options.untrusted).then(|| without_sign_ins(&signed_out));
            let mut spec = launch_in(&agent, &start, signed_out.as_ref())?;
            if let Some((command, args)) = instead {
                (spec.command, spec.args) = (command, args);
            }
            self.says(|says| says.reached.push(spec.clone()));
            Ok(Transport::Process {
                spec: Box::new(spec),
                cwd: PathBuf::from(start.cwd),
                expected_version: None,
                capture: None,
                stderr: None,
            })
        };
        ready(reach())
    }

    fn install<'a>(&'a self, _: &'a Agent) -> BoxFuture<'a, Result<bool, String>> {
        ready(Ok(false))
    }

    fn refresh<'a>(&'a self, _: &'a str) -> BoxFuture<'a, ()> {
        ready(())
    }

    fn listed_lately<'a>(&'a self, _: &'a str, model: &'a str) -> BoxFuture<'a, bool> {
        ready(self.says(|says| says.listed_lately.iter().any(|listed| listed == model)))
    }

    fn model_gone<'a>(&'a self, _: &'a Account, model: &'a str) -> BoxFuture<'a, ()> {
        self.says(|says| says.gone.push(model.to_owned()));
        ready(())
    }

    fn named<'a>(&'a self, agent_id: &'a str, model: Option<&'a str>) -> BoxFuture<'a, Named> {
        let agent = self.agents.get(agent_id);
        ready(Named {
            agent: agent.map_or_else(|| agent_id.to_owned(), |agent| agent.name.clone()),
            model: model.map(str::to_owned),
        })
    }

    fn route(&self, routing: Routing) -> BoxFuture<'_, Result<Route, ActError>> {
        let route = self.says(|says| says.routes.get(&routing.agent_id).cloned());
        ready(Ok(route.unwrap_or(Route::Here)))
    }

    fn past_gone(&self, gone: Gone) -> BoxFuture<'_, Option<Further>> {
        let further = self.says(|says| says.further.get(&gone.model).cloned());
        ready(further.filter(|further| !gone.besides.contains(&further.to.agent_id)))
    }

    fn same_model(&self) -> BoxFuture<'_, Result<SameModel, ActError>> {
        let same = |one: &LeadChoice, other: &LeadChoice| {
            one.agent_id == other.agent_id && one.model == other.model
        };
        ready(Ok(Box::new(same) as SameModel))
    }

    fn spent<'a>(
        &'a self,
        lead: &'a StandIn,
        _: &'a str,
    ) -> BoxFuture<'a, Result<Option<String>, ActError>> {
        ready(Ok(self.says(|says| says.spent.get(&lead.agent_id).cloned())))
    }

    fn back_words<'a>(
        &'a self,
        given: &'a StandIn,
        _: &'a LeadChoice,
        _: Option<&'a str>,
    ) -> BoxFuture<'a, String> {
        ready(format!("{} leads again.", given.agent_id))
    }

    fn instead_of_switched_off<'a>(
        &'a self,
        _: &'a Agent,
        _: &'a str,
        _: &'a [ConfigOption],
    ) -> BoxFuture<'a, Result<Option<String>, Box<SessionFailed>>> {
        ready(Ok(None))
    }

    fn default_effort<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, Option<String>> {
        ready(None)
    }

    fn sign_in_fault<'a>(&'a self, _: &'a Account) -> BoxFuture<'a, bool> {
        ready(false)
    }

    fn heard<'a>(&'a self, _: &'a Account, _: Vec<UsageWindow>) -> BoxFuture<'a, ()> {
        ready(())
    }

    fn is_off<'a>(&'a self, agent_id: &'a str) -> BoxFuture<'a, Result<bool, ActError>> {
        ready(self.says(|says| {
            if says.unreadable > 0 {
                says.unreadable -= 1;
                return Err(ActError::owed("what is turned off"));
            }
            Ok(says.off.iter().any(|off| off == agent_id))
        }))
    }

    fn out_until<'a>(
        &'a self,
        account: &'a Account,
    ) -> BoxFuture<'a, Result<Option<String>, ActError>> {
        ready(Ok(
            self.says(|says| says.out.get(&account.agent_id).cloned())
        ))
    }

    fn nearly_out<'a>(
        &'a self,
        _: &'a StandIn,
        _: &'a str,
    ) -> BoxFuture<'a, Result<Option<String>, ActError>> {
        ready(Ok(None))
    }

    fn reached_its_limit<'a>(&'a self, account: &'a Account) -> BoxFuture<'a, ()> {
        let panics = self.says(|says| {
            says.limited.push(account.agent_id.clone());
            says.panics_at_limit
        });
        assert!(!panics, "The account can't be read");
        ready(())
    }
}
