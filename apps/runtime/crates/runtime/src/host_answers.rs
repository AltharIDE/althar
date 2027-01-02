//! What the app asks the runtime for itself, rather than for a window (`atWork`, `reportFacts`, `storeNames`, `ownServers`,
//! `ownSkills`, packages/runtime/src/read/host/hostReads.ts): what Quit would stop, what a report needs, the person's own
//! servers and skills here, and which tasks and projects are over.

use std::time::Duration;

use althar_agents::registry::Agent;
use althar_kit::background::{Background, Scope};
use althar_protocol::pipe::Control;
use althar_rt_place::agents::accounts::sign_ins::{How, SignedIn};
use althar_rt_place::agents::tools::skills;
use althar_rt_read::usage_data::{self, Observation};
use althar_rt_read::{Connection, host};
use althar_rt_sessions::sessions::left_running::LeftRunning;
use althar_rt_store::{ActError, Lane, ReadError};
use althar_rt_workers::execution::Told;
use althar_wire::generated::InstalledSkill;
use futures_util::future::join_all;
use serde_json::{Value, json};

use crate::runtime::Runtime;

/// How long what is recorded at once is gathered before usage data reads it.
const GATHER: Duration = Duration::from_millis(500);

/// What was asked, or why it can't be said.
type Answer = Result<Value, ActError>;

/// The app's asks this answers, each by its message's type.
pub const ASKS: [&str; 6] = [
    "facts",
    "names",
    "work",
    "own-servers",
    "own-skills",
    "settled-among",
];

/// Whether nothing is told, and no failure, where it can't be: what is over, and the person's own while the store isn't open.
pub fn is_told_empty(kind: &str, is_open: bool) -> bool {
    kind == "settled-among" || (!is_open && matches!(kind, "own-servers" | "own-skills"))
}

impl Runtime {
    /// Answers one of [`ASKS`].
    pub(crate) async fn answer(&self, kind: &str, asked: &Value) -> Answer {
        match kind {
            "facts" => self.facts(asked["threadId"].as_str()).await,
            "names" => Ok(self.queried(host::names).await?),
            "work" => self.work().await,
            "own-servers" => {
                let servers = self.services().agents.tools.own_servers().await;
                let told = serde_json::to_value(servers);
                Ok(told.map_err(|error| ReadError::unreadable("the person's servers", error))?)
            }
            "own-skills" => Ok(self.own_skills().await),
            _ => {
                let owners = asked["owners"].as_array().into_iter().flatten();
                let owners: Vec<String> = owners
                    .filter_map(|owner| owner.as_str().map(str::to_owned))
                    .collect();
                let over = self.queried(move |connection| host::settled_among(connection, &owners));
                Ok(over.await?.into())
            }
        }
    }

    /// What Quit would stop (DEV-118): the leads and reviewers at work, as the places count them, the project's runs still
    /// going, what agents left running in the background, and the terminals running something in front of their shell. The
    /// coordinator and the permission judge aren't counted: they hold no work of a task's to lose.
    async fn work(&self) -> Answer {
        let services = self.services();
        let busy = services.busy.clone();
        let at_work = self
            .queried(move |connection| busy.at_work(connection))
            .await?;
        let going = |left: &Vec<_>| {
            left.iter()
                .filter(|one: &&LeftRunning| one.ended.is_none())
                .count()
        };
        let on = services.sessions.on_tasks();
        let left: usize = on
            .iter()
            .map(|(_, running)| going(&running.now().background))
            .sum();
        Ok(json!({
            "leads": at_work.leads,
            "reviews": at_work.reviews,
            "runs": services.launches.running().len(),
            "left": left,
            "terminals": services.terminals.busy(),
        }))
    }

    /// What a report needs of the runtime, about a thread or none (DEV-61): each agent's version and whether it is signed in,
    /// with what the store says.
    async fn facts(&self, thread_id: Option<&str>) -> Answer {
        let agents = self.services().agents.base.agents.all();
        let agents = join_all(agents.iter().map(|agent| self.fact_of(agent))).await;
        let thread_id = thread_id.map(str::to_owned);
        let names = self.queried(host::names).await?;
        let facts = self
            .queried(move |connection| host::facts(connection, thread_id.as_deref()))
            .await?;
        Ok(json!({
            "agents": agents,
            "migrations": facts.migrations,
            "thread": facts.thread,
            "turns": facts.turns,
            "projects": names["projects"],
            "repositories": names["repositories"],
        }))
    }

    /// An agent as a report has it: its CLI's version, as it says it, and whether any of its accounts is signed in.
    async fn fact_of(&self, agent: &Agent) -> Value {
        let services = &self.services().agents;
        let (installs, of) = (services.installs.clone(), agent.clone());
        let looked =
            tokio::task::spawn_blocking(move || (installs.is_installed(&of), of.adapter_version()));
        let (is_installed, adapter) = looked.await.unwrap_or_default();
        let (version, sign_in) = if is_installed {
            let version = services.installs.version(agent).await;
            (version, json!(services.sign_ins.of(&agent.id, false).await))
        } else {
            (None, json!("not_installed"))
        };
        json!({ "id": agent.id, "name": agent.name, "version": version, "adapter": adapter, "signIn": sign_in })
    }

    /// The skills the person added here from GitHub and keeps on, each as they approved it: what a window on another
    /// computer's workspace offers to add there. None where the store can't be read; one whose files can't be isn't offered.
    async fn own_skills(&self) -> Value {
        let tools = &self.services().agents.tools;
        let listed = tools.in_store(|store| Ok(skills::list(store)?)).await;
        let offered = |skill: InstalledSkill| {
            if !skill.active || skill.problem.is_some() {
                return None;
            }
            // One added from where it can be fetched again is the one with where it came from and its commit.
            let (repo, subpath, sha) = (skill.repo?, skill.subpath?, skill.sha?);
            Some(json!({
                "name": skill.id,
                "repo": repo,
                "subpath": subpath,
                "sha": sha,
                "treeHash": skill.tree_hash,
            }))
        };
        let skills = listed.map(|listed| listed.skills).unwrap_or_default();
        skills.into_iter().filter_map(offered).collect()
    }

    /// Tells the app of each task as it comes to be over, and each project as it is removed, from now on, for what it keeps
    /// beside them (ADR-100). Something over already isn't said.
    pub(crate) fn tells_settled(&self, control: Control, background: &Background, scope: &Scope) {
        let (reads, grown) = (self.reads(), self.settles().clone());
        background.run("Host.settled", scope, |looping| async move {
            looping.claim(&grown);
            // A record that can't be read starts at its beginning.
            let mut cursor = reads.run(Lane::Background, host::latest).await.unwrap_or(0);
            while looping.listen(&grown).await.is_ok() {
                let settled = looping.round(reads.run(Lane::Background, move |connection| {
                    host::settled_since(connection, cursor)
                }));
                let Ok((owners, at)) = settled.await else {
                    continue;
                };
                cursor = at;
                if !owners.is_empty() {
                    control.post(&json!({ "type": "settled", "owners": owners }));
                }
            }
        });
    }

    /// Tells the app of the workspace's workers, as they come and go, and once their port opens.
    pub(crate) fn tells_workers(&self, control: Control, background: &Background, scope: &Scope) {
        let (told, clock) = (
            self.services().workers.told().clone(),
            background.clock().clone(),
        );
        background.run("Host.workers", scope, |looping| async move {
            while let Ok(happened) = looping.take(&told).await {
                looping
                    .round(async {
                        let said = match happened {
                            Told::Opened(port) => json!({ "type": "listening", "ports": [port] }),
                            Told::Connection(connected) => {
                                let outcome = if connected { "connected" } else { "disconnected" };
                                let properties = json!({ "outcome": outcome });
                                let event = json!({ "name": "worker_connection", "properties": properties });
                                json!({ "type": "usage", "usage": event, "usageAt": clock.now_millis() })
                            }
                        };
                        control.post(&said);
                    })
                    .await;
            }
        });
    }

    /// Tells the app what anonymous usage data says happened, as it does (ADR-036): it checks the fields, and the person's
    /// switch, before it sends any. An agent signing in isn't recorded: its sign-in says it.
    pub(crate) fn tells_usage(&self, control: Control, background: &Background, scope: &Scope) {
        let (reads, grown) = (self.reads(), self.used().clone());
        let (instance, told) = (self.instance().clone(), control.clone());
        background.run("UsageData.record", scope, |looping| async move {
            looping.claim(&grown);
            // Where it can't tell where the record stood, it says nothing: what an earlier launch recorded is never said.
            let mut cursor = match reads.run(Lane::Background, usage_data::latest).await {
                Ok(latest) => latest,
                Err(error) => {
                    tracing::warn!(%error, "Could not read where the record stands for usage data");
                    return;
                }
            };
            while looping.listen(&grown).await.is_ok() {
                // Gathered for a moment, so a burst is read once: from the change that woke it, its round.
                let round = looping.round(async {
                    looping.sleep(GATHER).await;
                    let instance = instance.clone();
                    let since = move |connection: &Connection| {
                        usage_data::happened(connection, &instance, cursor)
                    };
                    reads.run(Lane::Background, since).await
                });
                match round.await {
                    Ok((observed, at)) => {
                        cursor = at;
                        for Observation { event, at } in observed {
                            told.post(&json!({ "type": "usage", "usage": event, "usageAt": at }));
                        }
                    }
                    Err(error) => {
                        tracing::warn!(%error, "Could not read the record for usage data");
                    }
                }
            }
        });
        let signed_in = self.services().agents.sign_ins.signed_in();
        let clock = background.clock().clone();
        background.run("UsageData.signedIn", scope, |looping| async move {
            let hear = |SignedIn { agent_id, how, .. }| {
                let how = match how {
                    How::Found => "found",
                    How::SignedIn => "signed_in",
                };
                let properties = json!({ "agent": agent_id, "how": how });
                let event = json!({ "name": "agent_signed_in", "properties": properties });
                let at = clock.now_millis();
                control.post(&json!({ "type": "usage", "usage": event, "usageAt": at }));
                std::future::ready(())
            };
            looping.stream(&signed_in, hear).await
        });
    }
}
