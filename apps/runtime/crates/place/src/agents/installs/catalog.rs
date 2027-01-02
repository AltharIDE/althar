//! The agents a person connects themselves, over ACP (packages/runtime/src/agents/installs/agentCatalog.ts): the catalog of
//! those there are, the public registry's and Althar's profiles, and the connections saved. One is among the agents only once
//! a check the person started has passed, at the version it passed at; browsing the catalog starts and saves nothing.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_agents::connection::{CheckFailed, OnProcess, Transport, qualify};
use althar_agents::failures::AgentError;
use althar_agents::processes::Processes;
use althar_agents::registry::{AcpConnection, Agent, Manifest, Profile, Registry};
use althar_agents::system::Variables;
use althar_domain::AggregateType;
use althar_kit::background::Work;
use althar_kit::errors::AgentConnectionRefusedWhy as Why;
use althar_kit::js::{patterns, trim};
use althar_record::{Cause, Change, Lane, StoreError, WriteError, Writing, sql};
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::redact::redact;
use futures_util::StreamExt as _;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::oneshot;

use super::Installs;
use super::downloads::{Downloads, within};
use crate::agents::Base;
use crate::agents::models::preferences::{agents_off, prefer};
use crate::agents::probing::{recorded, recorded_end, recorded_running};
use crate::agents::reaching::{Reaches, Start};

/// How long the registry may take to answer, its body and all.
const WITHIN: Duration = Duration::from_secs(30);

/// The most it may weigh.
const MOST: usize = 2_000_000;

patterns! {
    UNSAFE_MODE = any_case(
        r"yolo|bypass|auto.?approve|auto.?edit|full.?access|always.?allow|unrestricted|brave"
    );
}

/// Where an agent of the catalog comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum From {
    /// The public registry.
    Registry,
    /// A profile of Althar's.
    Profile,
}

/// An agent a person may connect, and what seeds its settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(
    missing_docs,
    reason = "each is the contract's, by its name (AcpCatalogItem)"
)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    pub version: Option<String>,
    pub guide: Option<String>,
    pub command: Option<String>,
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<Variables>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode_option: Option<String>,
    pub mode: Option<String>,
    pub reader_mode: Option<String>,
    pub source: From,
}

/// How a connection saved stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// Never checked as it is now.
    Unchecked,
    /// A check of it runs.
    Checking,
    /// It passed, and is among the agents.
    Ready,
    /// It didn't.
    Failed,
}

/// A connection the person saved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    /// What is started, and how.
    pub connection: AcpConnection,
    /// How it stands.
    pub state: State,
    /// Why it failed, or has to be checked again.
    pub reason: Option<String>,
    /// The version it passed at.
    pub version: Option<String>,
}

/// The catalog as it is read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct View {
    /// Counts each change of it.
    pub revision: i64,
    /// The agents there are to connect.
    pub items: Vec<Item>,
    /// Those the person connected.
    pub connections: Vec<Saved>,
    /// What couldn't be read, in a sentence.
    pub problem: Option<String>,
    /// The registry is being read again.
    pub refreshing: bool,
}

/// A connection not changed: why, and what its workspace says of it where its why has no words of its own.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the connection wasn't changed: {why:?}")]
pub struct ConnectionRefused {
    /// Why.
    pub why: Why,
    /// The catalog's words for an agent it refuses.
    pub said: Option<String>,
}

fn refused(why: Why) -> ConnectionRefused {
    ConnectionRefused { why, said: None }
}

/// What it stands on.
pub struct CatalogParts {
    /// The agents' own.
    pub base: Base,
    /// What an agent the person connects is made by, and which are refused.
    pub registry: Arc<Registry>,
    /// Where their programs are.
    pub installs: Installs,
    /// Reaches one to check it.
    pub reaches: Arc<dyn Reaches>,
    /// What a check's processes run by.
    pub processes: Processes,
    /// The network.
    pub downloads: Arc<dyn Downloads>,
}

/// The agents a person connects. Cloning it shares it.
#[derive(Clone)]
pub struct AgentCatalog(Arc<Shared>, Option<Cause>);

struct Shared {
    parts: CatalogParts,
    /// One change at a time.
    changing: tokio::sync::Mutex<()>,
    held: Mutex<Held>,
}

struct Kept {
    saved: Saved,
    /// The check of it under way.
    check: Option<Check>,
}

struct Check {
    /// Which it is, so one a removed connection's check ends with changes nothing of the next.
    mark: u64,
    work: Option<Work<()>>,
}

struct Held {
    /// By when each was first saved.
    kept: Vec<Kept>,
    items: Vec<Item>,
    problem: Option<String>,
    refreshing: bool,
    revision: i64,
    marks: u64,
}

impl Held {
    fn find(&mut self, id: &str) -> Option<&mut Kept> {
        self.kept
            .iter_mut()
            .find(|kept| kept.saved.connection.id == id)
    }

    fn put(&mut self, saved: Saved, check: Option<Check>) {
        match self.find(&saved.connection.id) {
            Some(kept) => *kept = Kept { saved, check },
            None => self.kept.push(Kept { saved, check }),
        }
    }
}

/// A profile, as the catalog lists it.
fn item_of(profile: &Profile) -> Item {
    Item {
        id: profile.id.clone(),
        name: profile.name.clone(),
        description: "Use an existing installation and sign-in.".to_owned(),
        problem: None,
        version: None,
        guide: Some(profile.guide.clone()),
        command: Some(profile.command.clone()),
        args: profile.args.clone(),
        env: (!profile.env.is_empty()).then(|| profile.env.clone()),
        mode_option: profile.mode_option.clone(),
        mode: profile.mode.clone(),
        reader_mode: profile.reader_mode.clone(),
        source: From::Profile,
    }
}

fn upsert(writing: &Writing<'_>, key: &str, value: String) -> Result<(), WriteError> {
    writing.run(
        sql!(
            "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
          ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at"
        ),
        (key, value, writing.timestamp()?),
    )?;
    Ok(())
}

/// Why the registry couldn't be read, as the catalog says it.
fn problem_of(said: &str) -> String {
    format!(
        "{} The last available catalog is still shown.",
        redact(said)
    )
}

/// Why a check failed, as the connection says it.
fn reason_of(failed: &CheckFailed) -> String {
    if let CheckFailed::Agent(AgentError::OptionUnavailable(option)) = failed {
        let offers = match option.available.as_slice() {
            [] => "no modes".to_owned(),
            all => all.join(", "),
        };
        return format!(
            "The configured mode or option is unavailable. This agent offers: {offers}. Edit the connection and check again."
        );
    }
    redact(&failed.to_string())
}

/// What the store has of it: each row by its key, the registry kept, and the revision.
type Stored = (Vec<String>, Option<String>, Option<String>);

impl AgentCatalog {
    /// As it was kept, each connection that passed its check among the agents.
    pub async fn opened(parts: CatalogParts) -> Result<Self, ReadError> {
        let device = parts.base.instance.device_id.clone();
        let read = parts.base.reads.run(Lane::Interactive, move |conn| {
            let text = |row: &rusqlite::Row<'_>| row.get::<_, String>(0);
            let one = |key: String| {
                first(
                    conn,
                    "SELECT value FROM settings WHERE key = ?1",
                    [key],
                    text,
                )
            };
            let saved = rows(
                conn,
                "SELECT value FROM settings WHERE key LIKE ?1 ORDER BY key",
                [format!("acp:{device}:%")],
                text,
            )?;
            let cached = one(format!("acp-registry:{device}"))?;
            let revision = one(format!("acp-revision:{device}"))?;
            Ok::<Stored, ReadError>((saved, cached, revision))
        });
        let (saved, cached, revision) = read.await?;
        let revision = revision.and_then(|kept| kept.parse().ok());
        let mut held = Held {
            kept: Vec::new(),
            items: parts
                .registry
                .catalog()
                .profiles
                .iter()
                .map(item_of)
                .collect(),
            problem: None,
            refreshing: false,
            revision: revision.filter(|kept| *kept >= 0).unwrap_or(0),
            marks: 0,
        };
        for row in saved {
            let read = serde_json::from_str::<Saved>(&row).ok().and_then(|saved| {
                let connection = saved.connection.read()?;
                Some(Saved {
                    connection,
                    ..saved
                })
            });
            let Some(saved) = read else {
                let what = "One saved ACP connection could not be read. The other connections are available.";
                held.problem = Some(what.to_owned());
                continue;
            };
            held.put(saved, None);
        }
        if let Some(cached) = cached {
            match serde_json::from_str::<Vec<Item>>(&cached) {
                Ok(items) => held.items = items,
                Err(_) => {
                    let what = "The saved agent catalog could not be read. Refresh the registry to replace it.";
                    held.problem = Some(what.to_owned());
                }
            }
        }
        let own = Self(
            Arc::new(Shared {
                parts,
                changing: tokio::sync::Mutex::default(),
                held: Mutex::new(held),
            }),
            None,
        );
        own.settle();
        own.brings_outgrown();
        Ok(own)
    }

    /// Brings, once the first screen is shown, the version pinned now of each agent the person has here at one left behind
    /// (`Installs::bring_outgrown`), and has the windows read the agents and their models again. One turned off is left as it
    /// is: nothing offers it.
    fn brings_outgrown(&self) {
        let (own, base) = (self.clone(), self.base());
        let (agents, clock) = (base.agents.all(), base.background.clock().clone());
        let bringing = async move {
            let off = (own.base().reads).run(Lane::Interactive, agents_off).await;
            let off = match off {
                Ok(off) => off,
                Err(error) => {
                    tracing::warn!(%error, "Could not see whether an agent is out of date");
                    return;
                }
            };
            let on: Vec<_> = (agents.into_iter())
                .filter(|agent| !off.contains(&agent.id))
                .collect();
            let came = |agent_id: String| {
                let own = own.clone();
                async move {
                    let _one = own.0.changing.lock().await;
                    let told = own.write(move |writing| prefer(writing, &agent_id, |_| Ok(())));
                    if let Err(error) = told.await {
                        tracing::warn!(%error, "Could not say that an agent came");
                    }
                }
            };
            let installs = &own.0.parts.installs;
            installs.bring_outgrown(&clock, &on, came).await;
        };
        let gate = base.after_open.clone();
        (base.background).after_open("AgentCatalog.outgrown", &base.scope, gate, bringing);
    }

    /// Reads what was kept as it stands now: one Althar refuses since has failed, a check cut short is to be made again, and
    /// one that passed is among the agents.
    fn settle(&self) {
        let Shared { parts, .. } = &*self.0;
        let catalog = parts.registry.catalog();
        let mut held = self.held();
        for item in &mut held.items {
            if let Some(why) = catalog.blocked.get(&item.id) {
                item.command = None;
                item.problem = Some(why.clone());
            }
        }
        for Kept { saved, .. } in &mut held.kept {
            if let Some(why) = catalog.blocker(&saved.connection) {
                saved.state = State::Failed;
                saved.version = None;
                saved.reason = Some(why.to_owned());
            } else if saved.state == State::Checking {
                saved.state = State::Unchecked;
                let why = "The compatibility check was interrupted. Check again.";
                saved.reason = Some(why.to_owned());
            }
            if let (State::Ready, Some(version)) = (saved.state, &saved.version) {
                let agent = self.agent(&saved.connection).expecting(version);
                parts.base.agents.put(agent);
            }
        }
    }

    /// It as a command changes it: what it writes names who asked and the command. What goes on after the command, a check
    /// or a refresh, names neither.
    pub fn caused(&self, cause: Cause) -> Self {
        Self(self.0.clone(), Some(cause))
    }

    fn uncaused(&self) -> Self {
        Self(self.0.clone(), None)
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.0.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn base(&self) -> &Base {
        &self.0.parts.base
    }

    fn device(&self) -> &str {
        &self.base().instance.device_id
    }

    fn key(&self, id: &str) -> String {
        format!("acp:{}:{id}", self.device())
    }

    /// The agent of a connection, its command found where the person's are.
    fn agent(&self, connection: &AcpConnection) -> Agent {
        let agent = self.0.parts.registry.connected(connection);
        let (installs, found) = (self.0.parts.installs.clone(), agent.clone());
        agent.located(Arc::new(move || installs.locate(&found)))
    }

    /// Writes a change of it, and the next revision with it.
    async fn write(
        &self,
        change: impl FnOnce(&Writing<'_>) -> Result<(), WriteError> + Send + 'static,
    ) -> Result<i64, WriteError> {
        let next = self.held().revision + 1;
        let device = self.device().to_owned();
        let writing = self.base().ledger.write(self.1.clone(), move |writing| {
            change(writing)?;
            upsert(writing, &format!("acp-revision:{device}"), next.to_string())?;
            writing.notify(&Change {
                project_id: None,
                aggregate_type: AggregateType::Setting,
                aggregate_id: &format!("acp-catalog:{device}"),
                revision: next,
            })
        });
        writing.await?;
        self.held().revision = next;
        Ok(next)
    }

    async fn persist(&self, saved: &Saved) -> Result<i64, WriteError> {
        let key = self.key(&saved.connection.id);
        let value = serde_json::to_string(saved).unwrap_or_default();
        self.write(move |writing| upsert(writing, &key, value))
            .await
    }

    /// As it stands. Asked to `refresh`, it reads the registry again behind the answer, once at a time.
    pub fn read(&self, refresh: bool) -> View {
        let mut held = self.held();
        if refresh && !std::mem::replace(&mut held.refreshing, true) {
            let own = self.uncaused();
            let base = self.base();
            let work = async move { own.refresh().await };
            (base.background).fork("AgentCatalog.refresh", &base.scope, work);
        }
        View {
            revision: held.revision,
            items: held.items.clone(),
            connections: held.kept.iter().map(|kept| kept.saved.clone()).collect(),
            problem: held.problem.clone(),
            refreshing: held.refreshing,
        }
    }

    async fn refresh(&self) {
        let said = match self.fetched().await {
            Ok(items) => self.replace(items).await.map_err(|error| {
                tracing::warn!(%error, "Could not keep the agent registry");
                "The agent registry could not be kept.".to_owned()
            }),
            Err(said) => Err(said),
        };
        if let Err(said) = said {
            self.held().problem = Some(problem_of(&said));
        }
        let _one = self.0.changing.lock().await;
        self.held().refreshing = false;
        if let Err(error) = self.write(|_| Ok(())).await {
            tracing::warn!(%error, "Could not keep the ACP catalog revision");
        }
    }

    async fn replace(&self, items: Vec<Item>) -> Result<(), WriteError> {
        let _one = self.0.changing.lock().await;
        let key = format!("acp-registry:{}", self.device());
        let value = serde_json::to_string(&items).unwrap_or_default();
        self.write(move |writing| upsert(writing, &key, value))
            .await?;
        let mut held = self.held();
        held.items = items;
        held.problem = None;
        Ok(())
    }

    /// The registry's agents over the profiles; what went wrong, in words, where it couldn't be read.
    async fn fetched(&self) -> Result<Vec<Item>, String> {
        let parts = &self.0.parts;
        let asking = async {
            let headers = [("accept", "application/json")];
            let url = &parts.registry.catalog().url;
            let mut answer = parts.downloads.get(url, &headers).await?;
            if !answer.is_ok() {
                return Err(format!("The agent registry returned {}.", answer.status));
            }
            let too_large = || "The agent registry is too large.".to_owned();
            if answer.length.is_some_and(|length| length > MOST as u64) {
                return Err(too_large());
            }
            let mut all = Vec::new();
            while let Some(piece) = answer.body.next().await {
                all.extend(piece?);
                if all.len() > MOST {
                    return Err(too_large());
                }
            }
            Ok(all)
        };
        let answered = within(parts.base.clock(), WITHIN, asking).await;
        let all = answered.ok_or("The agent registry took too long to answer.")??;
        let read: Value = serde_json::from_slice(&all).map_err(|error| error.to_string())?;
        let agents = Manifest::read(read).map_err(|error| error.to_string())?;
        self.merged(&agents).map_err(|error| error.to_string())
    }

    fn merged(
        &self,
        agents: &[Manifest],
    ) -> Result<Vec<Item>, althar_agents::registry::NotRegistry> {
        let Shared { parts, .. } = &*self.0;
        let catalog = parts.registry.catalog();
        let mut items: Vec<Item> = catalog.profiles.iter().map(item_of).collect();
        for agent in agents {
            let launch = agent.command(&parts.base.computer)?;
            let profile = catalog.profile(Some(&agent.id));
            let problem = catalog.blocked.get(&agent.id).cloned();
            let env = profile.map(|profile| profile.env.clone());
            let (command, args, own) = match launch {
                Some(launch) => (Some(launch.command), launch.args, launch.env),
                None => (None, Vec::new(), Variables::none()),
            };
            let otherwise = || Some("default".to_owned());
            let item = Item {
                id: agent.id.clone(),
                name: agent.name.clone(),
                description: agent.description.clone().unwrap_or_default(),
                version: Some(agent.version.clone()),
                guide: agent.website.clone().or_else(|| agent.repository.clone()),
                command: command.filter(|_| problem.is_none()),
                args,
                env: Some(env.unwrap_or_default().with(&own)),
                mode_option: profile
                    .and_then(|profile| profile.mode_option.clone())
                    .or_else(|| Some("mode".to_owned())),
                mode: profile.map_or_else(otherwise, |profile| profile.mode.clone()),
                reader_mode: profile.map_or_else(otherwise, |profile| profile.reader_mode.clone()),
                source: From::Registry,
                problem,
            };
            match items.iter_mut().find(|one| one.id == item.id) {
                Some(there) => *there = item,
                None => items.push(item),
            }
        }
        Ok(items)
    }

    /// Refuses a change of a connection a conversation is open on.
    async fn inactive(&self, id: &str) -> Result<(), ConnectionRefused> {
        let agent = id.to_owned();
        let read = self.base().reads.run(Lane::Interactive, move |conn| {
            first(
                conn,
                "SELECT id FROM provider_sessions WHERE agent_id = ?1 AND ended_at IS NULL LIMIT 1",
                [agent],
                |row| row.get::<_, String>(0),
            )
        });
        match read.await {
            Ok(None) => Ok(()),
            Ok(Some(_)) => Err(refused(Why::Active)),
            Err(error) => Err(unsaved(&error)),
        }
    }

    /// Saves a connection, to be checked before it is among the agents: the revision it is in.
    pub async fn save(&self, connection: AcpConnection) -> Result<i64, ConnectionRefused> {
        let _one = self.0.changing.lock().await;
        let connection = connection.read().ok_or_else(|| refused(Why::Invalid))?;
        let command = connection.command.as_str();
        if command.contains('\0') || trim(command) != command {
            return Err(refused(Why::Shell));
        }
        let modes = [&connection.mode, &connection.reader_mode];
        if modes
            .into_iter()
            .flatten()
            .any(|mode| UNSAFE_MODE.test(mode))
        {
            return Err(refused(Why::Modes));
        }
        let id = connection.id.clone();
        let state = self.held().find(&id).map(|kept| kept.saved.state);
        if state == Some(State::Checking) {
            return Err(refused(Why::Checking));
        }
        self.inactive(&id).await?;
        let saved = Saved {
            connection,
            state: State::Unchecked,
            reason: None,
            version: None,
        };
        let changed = self
            .persist(&saved)
            .await
            .map_err(|error| unsaved(&error))?;
        self.held().put(saved, None);
        self.base().agents.remove(&id);
        Ok(changed)
    }

    /// Starts a check of a connection, which goes on by itself: the revision it is said in.
    pub async fn check(&self, id: &str) -> Result<i64, ConnectionRefused> {
        let _one = self.0.changing.lock().await;
        let found = {
            let mut held = self.held();
            let revision = held.revision;
            held.find(id).map(|kept| (kept.saved.clone(), revision))
        };
        let (saved, revision) = found.ok_or_else(|| refused(Why::NotSaved))?;
        let blocked = self.0.parts.registry.catalog().blocker(&saved.connection);
        if let Some(why) = blocked {
            return Err(ConnectionRefused {
                why: Why::Blocked,
                said: Some(why.to_owned()),
            });
        }
        if saved.state == State::Checking {
            return Ok(revision);
        }
        self.inactive(id).await?;
        let checking = Saved {
            state: State::Checking,
            reason: None,
            version: None,
            ..saved
        };
        let changed = self
            .persist(&checking)
            .await
            .map_err(|error| unsaved(&error))?;
        self.base().agents.remove(id);
        let agent = Arc::new(self.agent(&checking.connection));
        let (own, base) = (self.uncaused(), self.base());
        let mut held = self.held();
        held.marks += 1;
        let mark = held.marks;
        held.put(checking, Some(Check { mark, work: None }));
        // Its result waits for this change to be done, so for its work to be held.
        let work = async move { own.checked(agent, mark).await };
        let work = (base.background).fork("AgentCatalog.check", &base.scope, work);
        if let Some(Kept {
            check: Some(check), ..
        }) = held.find(id)
        {
            check.work = Some(work);
        }
        Ok(changed)
    }

    async fn checked(&self, agent: Arc<Agent>, mark: u64) {
        let checked = self.qualified(&agent).await;
        let _one = self.0.changing.lock().await;
        let result = {
            let mut held = self.held();
            let kept = held.find(&agent.id);
            let mine = |kept: &&mut Kept| matches!(&kept.check, Some(check) if check.mark == mark);
            let Some(kept) = kept.filter(mine) else {
                return;
            };
            let (state, reason, version) = match checked {
                Ok(version) => (State::Ready, None, Some(version)),
                Err(reason) => (State::Failed, Some(reason), None),
            };
            Saved {
                state,
                reason,
                version,
                ..kept.saved.clone()
            }
        };
        if let Err(error) = self.persist(&result).await {
            tracing::warn!(%error, "Could not keep an ACP compatibility result");
            // Never left checking: what the check found is gone, and the person may ask again.
            let why = "The result of the compatibility check could not be kept. Check again.";
            let unkept = Saved {
                state: State::Unchecked,
                reason: Some(why.to_owned()),
                version: None,
                ..result
            };
            self.held().put(unkept, None);
            return;
        }
        if let Some(version) = &result.version {
            self.base().agents.put(agent.expecting(version));
        }
        self.held().put(result, None);
    }

    /// Whether an agent can be trusted with a project: the version it passed at, or why it didn't.
    async fn qualified(&self, agent: &Arc<Agent>) -> Result<String, String> {
        let Shared { parts, .. } = &*self.0;
        let base = &parts.base;
        // Its folder is the check's, made once it is under way.
        let reached = parts
            .reaches
            .reach(agent.clone(), Start::of("", Variables::none()));
        let transport = reached.await.map_err(|error| redact(&error.to_string()))?;
        let launched = match &transport {
            Transport::Process { spec, .. } => {
                // Each by itself: a value read past its quote would leave no JSON for the store to take.
                let args: Vec<String> = spec.args.iter().map(|arg| redact(arg)).collect();
                let args = serde_json::to_string(&args).unwrap_or_default();
                (spec.command.clone(), args)
            }
            _ => (String::new(), "[]".to_owned()),
        };
        let unkept = |error: WriteError| redact(&error.to_string());
        let recorded = Recorded::of(base, launched).await.map_err(unkept)?;
        let started = recorded.on_start();
        let root = base.roots.probe.clone();
        let root = root.map_or_else(std::env::temp_dir, std::path::PathBuf::from);
        let at = move |folder: &std::path::Path| match transport {
            Transport::Process {
                spec,
                expected_version,
                capture,
                stderr,
                ..
            } => Transport::Process {
                spec,
                cwd: folder.to_owned(),
                expected_version,
                capture,
                stderr,
            },
            other => other,
        };
        let checked = qualify(&parts.processes, agent, at, &root, Some(started)).await;
        recorded.end(checked.is_ok()).await.map_err(unkept)?;
        checked.map_err(|failed| reason_of(&failed))
    }

    /// Removes a connection, and stops a check of it: the revision it is gone in.
    pub async fn remove(&self, id: &str) -> Result<i64, ConnectionRefused> {
        let _one = self.0.changing.lock().await;
        let revision = {
            let mut held = self.held();
            let revision = held.revision;
            held.find(id).is_none().then_some(revision)
        };
        if let Some(revision) = revision {
            return Ok(revision);
        }
        self.inactive(id).await?;
        let key = self.key(id);
        let removing = self.write(move |writing| {
            writing.run(sql!("DELETE FROM settings WHERE key = ?1"), [key])?;
            Ok(())
        });
        let next = removing.await.map_err(|error| unsaved(&error))?;
        self.base().agents.remove(id);
        let mut held = self.held();
        for gone in held
            .kept
            .extract_if(.., |kept| kept.saved.connection.id == id)
        {
            if let Some(work) = gone.check.and_then(|check| check.work) {
                work.interrupt();
            }
        }
        Ok(next)
    }
}

/// The store didn't take a change, which the log says why.
fn unsaved(error: &dyn std::error::Error) -> ConnectionRefused {
    tracing::warn!(%error, "Could not save an ACP connection");
    refused(Why::Unsaved)
}

/// A check's process as it is recorded: its end is, however the check ends.
struct Recorded {
    base: Base,
    id: Option<String>,
}

impl Recorded {
    /// Records it, about to be started. As work of its own, handed on whole: a check let go of just as the store takes it
    /// still has its end recorded, by whoever holds it last.
    async fn of(base: &Base, (executable, args): (String, String)) -> Result<Self, WriteError> {
        let (tell, told) = oneshot::channel();
        let its = base.clone();
        let recording = async move {
            let id = recorded(&its, executable, args).await;
            let _ = tell.send(id.map(|id| Self {
                base: its,
                id: Some(id),
            }));
        };
        (base.background).fork("AgentCatalog.checkRecorded", &base.scope, recording);
        told.await.unwrap_or(Err(StoreError::Closed.into()))
    }

    /// Records that it runs, once it does.
    fn on_start(&self) -> OnProcess {
        let (base, id) = (self.base.clone(), self.id.clone().unwrap_or_default());
        Box::new(move |process| {
            Box::pin(async move {
                let running = recorded_running(&base, &id, process).await;
                running.map_err(|error| error.to_string())
            })
        })
    }

    async fn end(mut self, exited: bool) -> Result<(), WriteError> {
        match self.id.take() {
            Some(id) => recorded_end(&self.base, id, exited).await,
            None => Ok(()),
        }
    }
}

impl Drop for Recorded {
    fn drop(&mut self) {
        // The check was let go of, as its connection was removed.
        if let Some(id) = self.id.take() {
            let base = self.base.clone();
            let end = async move {
                if let Err(error) = recorded_end(&base, id, false).await {
                    tracing::warn!(%error, "Could not keep the end of an ACP compatibility check");
                }
            };
            let Base {
                background, scope, ..
            } = &self.base;
            background.fork("AgentCatalog.checkEnded", scope, end);
        }
    }
}
