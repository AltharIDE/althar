//! How each of the person's MCP servers stands in each of their agents, as the agents' own commands say it
//! (packages/runtime/src/agents/tools/mcpHealth.ts), kept in Althar's own folder beside the sync record
//! (`mcp-health.json`) so the tiles can say Failed to start and Not signed in without asking every agent each time. What a
//! session says of a server as it works is kept there too, so a failure Althar saw shows without a check. What isn't
//! recognised is unknown, never guessed; an agent that couldn't be asked keeps what it last said, for a day.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use althar_agents::servers::keepers::{Heard, HeardServers, HeardStatus, SignsIn, keeper_of};
use althar_agents::servers::{ServerSpec, ServerStatus, SyncedAgent};
use althar_kit::js;
use althar_wire::generated::ToolSignIn;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Io;
use super::records::{self, Each};
use crate::agents::off_thread;

const FILE: &str = "mcp-health.json";

/// How long what an agent last said is kept while it can't be asked, in milliseconds.
const KEPT_FOR: i64 = 24 * 60 * 60 * 1000;

/// What one agent's list said of one server, kept with when it was read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HealthEntry {
    #[serde(flatten)]
    pub heard: Heard,
    /// When it was read.
    pub at: String,
}

/// How a server stands in each agent.
pub type Standing = Each<Option<HealthEntry>>;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    /// When the agents were last asked; none before the first time.
    pub checked_at: Option<String>,
    /// By server name, then agent.
    pub servers: BTreeMap<String, Standing>,
}

impl Health {
    /// What an agent last said of a server.
    pub fn of(&self, server: &str, agent: SyncedAgent) -> Option<&HealthEntry> {
        self.servers.get(server)?[agent].as_ref()
    }
}

/// Whether an agent that runs a server is signed in to it, as its own check last said; unknown for one that doesn't run it.
pub fn sign_in_of(health: &Health, spec: Option<&ServerSpec>, agent: SyncedAgent) -> ToolSignIn {
    let found = spec.and_then(|spec| Some((spec, &health.of(&spec.name, agent)?.heard)));
    let Some((spec, heard)) = found else {
        return ToolSignIn::Unknown;
    };
    match (heard.status, heard.sign_in) {
        (HeardStatus::NeedsAuth, _) => ToolSignIn::No,
        (_, Some(SignsIn::Yes)) => ToolSignIn::Yes,
        (_, Some(SignsIn::None)) => ToolSignIn::None,
        (HeardStatus::Connected, None) if spec.url.is_none() => ToolSignIn::None,
        (HeardStatus::Connected, None) => ToolSignIn::Yes,
        _ => ToolSignIn::Unknown,
    }
}

fn entry(value: &Value) -> Option<HealthEntry> {
    let text = |name: &str| value.get(name)?.as_str().map(str::to_owned);
    Some(HealthEntry {
        heard: Heard {
            status: HeardStatus::deserialize(value.get("status")?).ok()?,
            why: text("why"),
            sign_in: (value.get("signIn")).and_then(|sign_in| SignsIn::deserialize(sign_in).ok()),
        },
        at: text("at")?,
    })
}

/// What was last kept; nothing where nothing was, or where the file is damaged. Never runs a command.
pub fn read(folder: &Path) -> Health {
    let kept = records::json_in(folder, FILE).unwrap_or_default();
    let servers = kept.get("servers").and_then(Value::as_object);
    let row = |(name, agents): (&String, &Value)| {
        let row = Standing::of(|agent| agents.get(agent.word()).and_then(entry));
        (row != Standing::default()).then(|| (name.clone(), row))
    };
    Health {
        checked_at: (kept.get("checkedAt").and_then(Value::as_str)).map(str::to_owned),
        servers: servers.into_iter().flatten().filter_map(row).collect(),
    }
}

/// Whether what was kept at `at` is still young enough to keep, at `now`.
fn fresh(at: &str, now: &str) -> bool {
    match (js::date_parse(at), js::date_parse(now)) {
        (Some(then), Some(now)) => now - then < KEPT_FOR,
        _ => false,
    }
}

/// What was kept, with what the agents asked now said: an agent asked has its entries replaced by what it said, one that
/// couldn't be asked keeps its own while they are younger than a day.
pub fn merge(before: Health, asked: &Each<Option<HeardServers>>, now: &str) -> Health {
    let mut servers: BTreeMap<String, Standing> = BTreeMap::new();
    for (name, mut row) in before.servers {
        for agent in SyncedAgent::ALL {
            let kept = row[agent].take();
            row[agent] = kept.filter(|kept| asked[agent].is_none() && fresh(&kept.at, now));
        }
        if row != Standing::default() {
            servers.insert(name, row);
        }
    }
    for agent in SyncedAgent::ALL {
        for (name, heard) in asked[agent].iter().flat_map(HeardServers::iter) {
            let heard = heard.clone();
            let at = now.to_owned();
            servers.entry(name.to_owned()).or_default()[agent] = Some(HealthEntry { heard, at });
        }
    }
    Health {
        checked_at: Some(now.to_owned()),
        servers,
    }
}

/// Asks one agent through its own command, as its keeper says: each ask in turn, the next only where an older version
/// refused the one before; none where it couldn't be asked or said nothing readable.
async fn ask(io: &Io, agent: SyncedAgent) -> Option<HeardServers> {
    let keeper = keeper_of(agent);
    for one in keeper.asks {
        let args = one.args.iter().map(|arg| (*arg).to_owned()).collect();
        let said = io.run.run(keeper.program, args).await;
        if said.code == 0 {
            return (one.read)(&said.output);
        }
        if !keeper.is_older(&said.output) {
            return None;
        }
    }
    None
}

/// Changes what is kept, one change at a time.
async fn change(io: &Io, change: impl FnOnce(Health) -> Health + Send + 'static) -> Health {
    let (folder, lock) = (io.folder.clone(), io.health.clone());
    off_thread(move || {
        let _held = lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let before = read(&folder);
        let next = change(before.clone());
        let written: io::Result<()> = records::write(&folder, FILE, &next);
        // A folder that can't be written to loses only this.
        if written.is_ok() { next } else { before }
    })
    .await
}

/// Asks each agent that is on this computer, through its own command (each at once, each within the time its command is
/// given), how its servers stand; keeps the answer and gives it. What couldn't be asked is left as it was.
pub async fn check(io: &Io) -> Health {
    let [claude, codex, opencode] = SyncedAgent::ALL.map(|agent| ask(io, agent));
    let (claude, codex, opencode) = tokio::join!(claude, codex, opencode);
    let asked = Each {
        claude,
        codex,
        opencode,
    };
    let now = io.now.clone();
    // Read again only now, so what a session said meanwhile is kept with it.
    change(io, move |before| merge(before, &asked, &now)).await
}

/// Keeps what a session said of a server as it worked: one that failed to start, with the notice's words, one that needs a
/// sign-in, or one that connected. One still starting or turned off says nothing new, and isn't kept.
pub async fn note(
    io: &Io,
    agent: SyncedAgent,
    server: &str,
    status: ServerStatus,
    why: Option<&str>,
) {
    let status = match status {
        ServerStatus::Connected => HeardStatus::Connected,
        ServerStatus::Failed => HeardStatus::Failed,
        ServerStatus::NeedsAuth => HeardStatus::NeedsAuth,
        ServerStatus::Pending | ServerStatus::Disabled => return,
    };
    if js::trim(server).is_empty() {
        return;
    }
    let heard = Heard::new(status, why.filter(|_| status == HeardStatus::Failed));
    let (server, at) = (server.to_owned(), io.now.to_string());
    change(io, move |mut kept| {
        kept.servers.entry(server).or_default()[agent] = Some(HealthEntry { heard, at });
        kept
    })
    .await;
}
