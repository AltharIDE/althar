//! One switch that keeps the person's agents' MCP servers the same (packages/runtime/src/agents/tools/mcpSync.ts;
//! docs/decisions/097, "MCP servers and skills"): what one of Claude Code, Codex and OpenCode has, the others get, written
//! into each agent's own settings so each has them when the person uses it on its own. Here is what it keeps and what it
//! would do; `steps` does it.
//!
//! It writes into files that are the person's, so it keeps to a few rules:
//! - Writes go through each agent's own command, never into `~/.claude.json` by hand, which Claude Code rewrites all the
//!   time. OpenCode has no command for it, so its JSON is edited in place, comments kept.
//! - A copy of each file is kept before Althar first writes to it, and a record of each server it added, so taking them
//!   back out removes only what Althar added, and only while it is still as Althar wrote it. Where it wrote over one of the
//!   person's, as they picked, that one is given back.
//! - The person's decisions hold: a server already in an agent is left as they set it, on or off; one they take out of an
//!   agent is kept out there; one set up two ways waits for them to pick; nothing is removed on its own.
//! - A secret written out in a file isn't copied: a token goes across as the name of its variable, never its value, or not
//!   at all.

pub(super) mod guarded;
pub(super) mod looking;
pub(super) mod steps;
pub(super) mod writes;

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use althar_agents::json::{Fields, Texts};
use althar_agents::servers::keepers::{ServerCant, keeper_of};
use althar_agents::servers::{
    AgentServers, ServerSpec, ServerTransport, SyncedAgent, agent_servers, is_reference,
    same_server,
};
use althar_agents::system::Computer;
use althar_kit::js::{self, patterns};
use serde::{Deserialize, Serialize};

pub use steps::{
    Reconciled, keep_out, pick_way, put_back, reconcile, sign_in, turn_off, turn_on, undo_since,
};

use super::lines::mask;
use super::records::{self, Each};

const FILE: &str = "mcp-sync.json";

/// Whether the person added it to an agent and Althar copied it to others, or they took it out of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SinceKind {
    Copied,
    TookOut,
}

/// Something the person took out of an agent, a server Althar copied since, or one it added: a line under Since.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SinceEntry {
    pub id: String,
    pub at: String,
    pub server: String,
    /// The person added it to `from`, and Althar copied it to `to`.
    pub kind: SinceKind,
    pub from: SyncedAgent,
    pub to: Vec<SyncedAgent>,
    /// Undone since: what it copied taken back out, or what was taken out put back.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub undone: bool,
}

/// One of the person's own that a server they picked was written over: what giving it back needs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Before {
    pub spec: ServerSpec,
    /// Its entry as it stood in the agent's file; none where the agent's own command can't write all of it back.
    #[serde(default)]
    pub entry: Option<String>,
    /// The copy of the file it stands in.
    pub copy: String,
}

/// What Althar wrote, so it can take exactly that back out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Added {
    pub agent: SyncedAgent,
    pub spec: ServerSpec,
    pub at: String,
    /// What it was written over, given back when it is taken out.
    #[serde(default)]
    pub before: Option<Before>,
}

impl Added {
    fn is(&self, agent: SyncedAgent, server: &str) -> bool {
        self.agent == agent && self.spec.name == server
    }
}

/// A write begun, kept before it is: found there still, Althar stopped part-way through it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Began {
    pub agent: SyncedAgent,
    /// What Althar was writing there, or taking back.
    pub spec: ServerSpec,
    pub at: String,
    /// What of the person's stood there first.
    #[serde(default)]
    pub before: Option<Before>,
    /// What of Althar's own stood there.
    #[serde(default)]
    pub was: Option<Added>,
}

impl Began {
    fn is(&self, agent: SyncedAgent, server: &str) -> bool {
        self.agent == agent && self.spec.name == server
    }
}

/// What was kept of one file of an agent's, while the agent keeps its servers in another.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Elsewhere {
    pub seen: Vec<String>,
    pub added: Vec<Added>,
    pub began: Vec<Began>,
}

/// One of the person's own that was written over by what they have taken out since.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Replaced {
    pub agent: SyncedAgent,
    pub before: Before,
}

/// Whose way a server set up two ways, or a skill in two versions, runs everywhere; or each left as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Way {
    Claude,
    Codex,
    OpenCode,
    Apart,
}

impl Way {
    /// Whose it is; none for each as it is.
    pub(super) fn of(self) -> Option<SyncedAgent> {
        match self {
            Way::Claude => Some(SyncedAgent::Claude),
            Way::Codex => Some(SyncedAgent::Codex),
            Way::OpenCode => Some(SyncedAgent::OpenCode),
            Way::Apart => None,
        }
    }
}

/// The record of the switch, kept in Althar's own folder.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SyncRecord {
    pub on: bool,
    pub added: Vec<Added>,
    /// Servers kept out of an agent: taken back, left out before it started, or taken out of the agent by the person.
    pub kept_out: Each<Vec<String>>,
    /// For a server set up two ways: whose way it runs everywhere, or left out of syncing.
    pub picks: BTreeMap<String, Way>,
    /// Each agent's servers by name, as last seen: what tells the person's own changes since.
    pub seen: Each<Vec<String>>,
    /// The file each agent's servers were seen in: another one, as `CODEX_HOME` names, says nothing of what was in this
    /// one.
    pub files: Each<Option<String>>,
    /// What was kept of the files the agents don't read now, by their path.
    pub others: BTreeMap<String, Elsewhere>,
    /// The writes begun and not known to be over.
    pub began: Vec<Began>,
    /// The person's own that were written over by what they have taken out since: said until one is back.
    pub replaced: Vec<Replaced>,
    pub since: Vec<SinceEntry>,
    /// The copy of each file kept before Althar first wrote to it.
    pub backups: Each<Option<String>>,
    /// Sign-ins the person started, by server and agent: off To settle once started.
    pub signed_in: Vec<String>,
    /// Whether `seen` was read once already, so a server not in it is one the person added since.
    pub looked: bool,
    /// What its last writes couldn't do, in each agent's own words: said in Settings until a write goes through.
    pub errors: Vec<String>,
    /// What another version keeps in it.
    #[serde(flatten)]
    pub other: Fields,
}

impl SyncRecord {
    /// An empty one where there is none yet; one that can't be read is an error, and nothing is written over it.
    pub fn read(folder: &Path) -> io::Result<Self> {
        records::read(folder, FILE)
    }

    pub(super) fn write(&self, folder: &Path) -> io::Result<()> {
        records::write(folder, FILE, self)
    }
}

/// Why a server can't go to an agent as it is set up: it wouldn't run there, or it holds a secret in plain words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Cant {
    #[serde(serialize_with = "secret")]
    Secret,
    Agent(ServerCant),
}

fn secret<S: serde::Serializer>(to: S) -> Result<S::Ok, S::Error> {
    to.serialize_str("secret")
}

/// One of the ways a server is set up: what it runs in the first agent that has it so.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WayRun {
    pub agent: SyncedAgent,
    pub runs: String,
}

/// Something sync can't do alone: a file it can't read, a server set up two ways, a server it can't carry, a sign-in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Settle {
    Unreadable {
        agent: SyncedAgent,
        file: String,
        problem: &'static str,
    },
    Differs {
        server: String,
        ways: Vec<WayRun>,
    },
    Cant {
        server: String,
        agent: SyncedAgent,
        why: Cant,
    },
    SignIn {
        server: String,
        agents: Vec<SyncedAgent>,
    },
}

/// How a server stands in one agent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Here {
    In,
    Added,
    #[default]
    Missing,
    Out,
    Differs,
    Cant,
}

/// A server sync would write into an agent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Add {
    pub agent: SyncedAgent,
    pub spec: ServerSpec,
}

/// A server whose picked way replaces how another agent ran it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Replace {
    pub agent: SyncedAgent,
    pub spec: ServerSpec,
    pub before: ServerSpec,
}

/// What sync would do, or has: what it adds to each agent, what it can't, and how each server stands in each.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SyncPlan {
    pub agents: Vec<AgentServers>,
    pub adds: Vec<Add>,
    pub replaces: Vec<Replace>,
    pub settle: Vec<Settle>,
    pub here: Vec<(String, Each<Here>)>,
}

patterns! {
    SECRET_KEY = any_case(r"token|secret|password|passwd|api[_-]?key|auth|credential|private");
    BEARER = any_case(r"^Bearer\s+");
}

/// A value written out in a file that looks like a secret: under a key that says so, and not a reference to a variable.
fn holds_secret(spec: &ServerSpec) -> bool {
    let values = [&spec.env, &spec.headers].into_iter().flatten();
    let mut values = values.flat_map(Texts::iter);
    values.any(|(key, value)| {
        SECRET_KEY.test(key) && !is_reference(value) && !is_reference(&BEARER.without_first(value))
    })
}

/// Why a server can't go to an agent as it is, if it can't.
pub fn cant_go(spec: &ServerSpec, agent: SyncedAgent) -> Option<Cant> {
    if holds_secret(spec) {
        return Some(Cant::Secret);
    }
    keeper_of(agent).cant(spec).map(Cant::Agent)
}

/// What a server runs or calls, in a line, as the person is shown it: its secrets masked.
fn runs_line(spec: &ServerSpec) -> String {
    mask(spec).runs()
}

/// A server as it goes to another agent: on, however it stands where it comes from.
fn carried(spec: &ServerSpec) -> ServerSpec {
    ServerSpec {
        off: None,
        ..spec.clone()
    }
}

/// Names once each, in the order `toSorted()` gives them.
pub(super) fn named<'a>(names: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut names: Vec<&str> = names.collect();
    names.sort_by(|one, other| js::by_units(one, other));
    names.dedup();
    names
}

/// Plans what the switch would do now, from each agent's servers and what the person decided.
pub fn plan(record: &SyncRecord, agents: Vec<AgentServers>) -> SyncPlan {
    let mut plan = SyncPlan::default();
    let mut readable: Vec<&AgentServers> = Vec::new();
    for each in &agents {
        match each.problem {
            Some(problem) => plan.settle.push(Settle::Unreadable {
                agent: each.agent,
                file: each.file.clone(),
                problem,
            }),
            None => readable.push(each),
        }
    }
    let servers = readable.iter().flat_map(|each| &each.servers);
    for name in named(servers.map(|server| server.name.as_str())) {
        let row = plan.server(record, &readable, name);
        plan.here.push((name.to_owned(), row));
    }
    // A remote server signs in on its own in each agent: one Althar copied waits on a sign-in there, until the person
    // starts it.
    let mut remote: Vec<(&str, Vec<SyncedAgent>)> = Vec::new();
    for Added { agent, spec, .. } in &record.added {
        let signs_in = spec.transport != ServerTransport::Stdio
            && spec.headers.is_none()
            && spec.token_variable.is_none();
        if !signs_in || record.signed_in.contains(&sign_in_key(&spec.name, *agent)) {
            continue;
        }
        match remote.iter_mut().find(|(name, _)| *name == spec.name) {
            Some((_, waiting)) => waiting.push(*agent),
            None => remote.push((&spec.name, vec![*agent])),
        }
    }
    let waiting = remote.into_iter().map(|(server, agents)| Settle::SignIn {
        server: server.to_owned(),
        agents,
    });
    plan.settle.extend(waiting);
    plan.agents = agents;
    plan
}

/// What a sign-in the person started is kept by.
fn sign_in_key(server: &str, agent: SyncedAgent) -> String {
    format!("{server}:{}", agent.word())
}

impl SyncPlan {
    /// Plans one server, and gives how it stands in each agent.
    fn server(
        &mut self,
        record: &SyncRecord,
        readable: &[&AgentServers],
        name: &str,
    ) -> Each<Here> {
        let having: Vec<(SyncedAgent, &ServerSpec)> = readable
            .iter()
            .filter_map(|each| {
                let spec = each.servers.iter().find(|server| server.name == name)?;
                Some((each.agent, spec))
            })
            .collect();
        let mut ways: Vec<(SyncedAgent, &ServerSpec)> = Vec::new();
        for one in &having {
            if !ways.iter().any(|way| same_server(way.1, one.1)) {
                ways.push(*one);
            }
        }
        let mut row: Each<Here> = Each::of(|agent| {
            if having.iter().any(|one| one.0 == agent) {
                if record.added.iter().any(|each| each.is(agent, name)) {
                    Here::Added
                } else {
                    Here::In
                }
            } else if record.kept_out[agent].iter().any(|out| out == name) {
                Here::Out
            } else {
                Here::Missing
            }
        });
        let pick = record.picks.get(name).copied();
        if pick == Some(Way::Apart) {
            return row;
        }
        let Some(&(_, mut source)) = ways.first() else {
            return row;
        };
        if ways.len() > 1 {
            let picked = pick.and_then(Way::of);
            let picked = picked.and_then(|agent| having.iter().find(|one| one.0 == agent));
            let Some(&(_, picked)) = picked else {
                let ways = ways.iter().map(|(agent, spec)| WayRun {
                    agent: *agent,
                    runs: runs_line(spec),
                });
                self.settle.push(Settle::Differs {
                    server: name.to_owned(),
                    ways: ways.collect(),
                });
                for (agent, _) in having {
                    row[agent] = Here::Differs;
                }
                return row;
            };
            source = picked;
            self.replace(record, &having, picked);
        }
        for agent in SyncedAgent::ALL {
            let there = readable.iter().any(|each| each.agent == agent);
            if row[agent] != Here::Missing || !there {
                continue;
            }
            match cant_go(source, agent) {
                Some(why) => {
                    self.settle.push(Settle::Cant {
                        server: name.to_owned(),
                        agent,
                        why,
                    });
                    row[agent] = Here::Cant;
                }
                None => self.adds.push(Add {
                    agent,
                    spec: carried(source),
                }),
            }
        }
        row
    }

    /// Each other agent's way is replaced by the one picked, where it can go there as it is: a secret written out, or a way
    /// the agent doesn't take, stays under To settle, and its own way is left. One the person turned off there stays as
    /// they left it.
    fn replace(
        &mut self,
        record: &SyncRecord,
        having: &[(SyncedAgent, &ServerSpec)],
        picked: &ServerSpec,
    ) {
        for (agent, spec) in having.iter().copied() {
            let out = record.kept_out[agent].contains(&picked.name);
            if same_server(spec, picked) || out || spec.off == Some(true) {
                continue;
            }
            if let Some(why) = cant_go(picked, agent) {
                self.settle.push(Settle::Cant {
                    server: picked.name.clone(),
                    agent,
                    why,
                });
                continue;
            }
            self.replaces.push(Replace {
                agent,
                spec: carried(picked),
                before: spec.clone(),
            });
        }
    }
}

/// Each agent's servers, as its file has them now.
pub fn read(theirs: &Computer) -> Vec<AgentServers> {
    let each = SyncedAgent::ALL.map(|agent| agent_servers(agent, theirs));
    each.into()
}

/// Each agent's servers by name. A file it can't read says nothing of what is in it now: what was seen stays.
pub fn seen_now(agents: &[AgentServers], before: &Each<Vec<String>>) -> Each<Vec<String>> {
    Each::of(|agent| {
        let found = agents.iter().find(|each| each.agent == agent);
        match found.filter(|found| found.problem.is_none()) {
            Some(found) => (found.servers.iter())
                .map(|server| server.name.clone())
                .collect(),
            None => before[agent].clone(),
        }
    })
}

/// How the switch stands, and what turning it on would do: for Settings, which says a record that can't be read.
pub fn state(theirs: &Computer, folder: &Path) -> (SyncRecord, SyncPlan) {
    let found = read(theirs);
    let (record, agents) = match SyncRecord::read(folder) {
        Ok(record) => looking::looked_at(record, found),
        Err(error) => {
            let errors = vec![error.to_string()];
            let record = SyncRecord {
                errors,
                ..SyncRecord::default()
            };
            (record, found)
        }
    };
    let plan = plan(&record, agents);
    (record, plan)
}
