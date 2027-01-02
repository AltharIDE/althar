//! The person's own MCP servers, added, taken out and shown in their agents' own files (packages/runtime/src/coordinator/
//! tools/mcpAdd.ts), as Settings' tiles do it. Adding and taking out are the person's own acts: what is added is theirs in
//! each agent, not "Added by Althar", and taking one out takes it out of every agent, whoever put it there. Both write as
//! sync does. An agent that can't be written doesn't stop the others; the call fails afterwards, naming each one not
//! changed.

use std::collections::BTreeMap;

use althar_agents::json::Texts;
use althar_agents::servers::keepers::{ServerCant, keeper_of};
use althar_agents::servers::{
    AgentServers, ServerSpec, ServerTransport, SyncedAgent, agent_servers, same_server,
};
use althar_kit::errors::{ErrorCode, ServerRefusedWhy};
use althar_kit::js::{self, patterns};
use althar_rt_store::{ActError, ReadError};
use althar_wire::generated::{
    NewServer, ServerDetail, ToolFile, ToolFileAgent, ToolFileState, ToolSignIn,
};
use reqwest::Url;

use super::given::expanded_spec;
use super::health::{self, sign_in_of};
use super::lines::mask;
use super::probe::Probed;
use super::records::with;
use super::repositories::{self, server_on};
use super::sync::guarded::settled;
use super::sync::looking::keep_seen;
use super::sync::writes::{Write, back_up, write};
use super::sync::{self, Cant, cant_go};
use super::{AgentTools, Io};
use crate::agents::off_thread;

patterns! {
    NAME = new(r"^[A-Za-z0-9_-]+$");
    VARIABLE = new(r"^[A-Za-z_][A-Za-z0-9_]*$");
    HEADER = new(r"^[!#$%&'*+.^_`|~0-9A-Za-z-]+$");
}

/// Why a server couldn't be added, taken out or shown.
fn refused(why: ServerRefusedWhy, name: Option<&str>, agents: Option<Vec<String>>) -> ActError {
    let name = name.map(str::to_owned);
    ErrorCode::ServerRefused { why, name, agents }.into()
}

pub(super) fn kept(error: std::io::Error) -> ActError {
    // What it keeps can't be read, which it says itself (`records`).
    if error.kind() == std::io::ErrorKind::InvalidData {
        let words = error.to_string();
        return ActError::Read(ReadError::Refused { by: "Error", words });
    }
    ActError::Read(ReadError::unreadable(
        "what Althar keeps of the agents' settings",
        error,
    ))
}

/// Why a server can't go to an agent, in words that follow "it", for that agent.
fn cant_words(why: Cant, agent: SyncedAgent) -> String {
    let name = keeper_of(agent).name;
    match why {
        Cant::Agent(ServerCant::Sse) => format!("it runs over SSE, which {name} doesn’t take"),
        Cant::Secret => format!(
            "it has a token written out in its settings, so it isn’t copied to {name}. Give it as a variable to copy it"
        ),
        Cant::Agent(ServerCant::Headers) => format!("it sends headers {name} can’t be given"),
        Cant::Agent(ServerCant::Reference) => {
            format!("it reads a variable {name} takes only as a value")
        }
    }
}

fn sentence(words: &str) -> String {
    let mut chars = words.chars();
    let first = chars.next().map(char::to_uppercase);
    format!(
        "{}{}.",
        first.into_iter().flatten().collect::<String>(),
        chars.as_str()
    )
}

/// A server's entry, as one agent keeps it, its secrets masked.
fn lines_in(agent: SyncedAgent, spec: &ServerSpec) -> Vec<String> {
    keeper_of(agent).lines(&mask(spec))
}

fn detail(name: &str, runs: String, files: Vec<ToolFile>, probed: Probed) -> ServerDetail {
    ServerDetail {
        name: name.to_owned(),
        runs,
        files,
        tools: probed.as_ref().ok().copied(),
        tools_why: probed.err(),
        extra: Default::default(),
    }
}

/// One server in each agent's own file, as it keeps it, or would where it isn't there: with the server as it is shown.
fn files_of(io: &Io, name: &str) -> Option<(ServerSpec, Vec<ToolFile>)> {
    let health = health::read(&io.folder);
    let (record, plan) = sync::state(&io.theirs, &io.folder);
    let own = |agent: SyncedAgent| {
        let found = plan.agents.iter().find(|each| each.agent == agent)?;
        let found = Some(found).filter(|found| found.problem.is_none())?;
        found.servers.iter().find(|one| one.name == name)
    };
    let shown = SyncedAgent::ALL.into_iter().find_map(own)?;
    let would = ServerSpec {
        off: None,
        ..shown.clone()
    };
    let file = |agent: SyncedAgent| {
        let found = plan.agents.iter().find(|each| each.agent == agent);
        let r#where = found.map_or(keeper_of(agent).file, |found| &found.file);
        let made = |spec: &ServerSpec, state, why, sign_in| ToolFile {
            agent: match agent {
                SyncedAgent::Claude => ToolFileAgent::Claude,
                SyncedAgent::Codex => ToolFileAgent::Codex,
                SyncedAgent::OpenCode => ToolFileAgent::Opencode,
            },
            r#where: r#where.to_owned(),
            state,
            lines: lines_in(agent, spec),
            runs: mask(spec).runs(),
            why,
            sign_in,
            extra: Default::default(),
        };
        if let Some(own) = own(agent) {
            let mine = |each: &sync::Added| each.agent == agent && each.spec.name == name;
            let state = if !same_server(own, shown) {
                ToolFileState::Differs
            } else if record.added.iter().any(mine) {
                ToolFileState::Copied
            } else {
                ToolFileState::Yours
            };
            return made(own, state, None, sign_in_of(&health, Some(own), agent));
        }
        // Not there: the lines Althar would write there, for the person to see what would go.
        let (state, why) = if let Some(problem) = found.and_then(|found| found.problem) {
            let why = format!(
                "Its settings can’t be read: {problem}. Nothing is written there until they can."
            );
            (ToolFileState::Cant, Some(why))
        } else if record.kept_out[agent].iter().any(|out| out == name) {
            (ToolFileState::Out, None)
        } else if let Some(cant) = cant_go(shown, agent) {
            (
                ToolFileState::Cant,
                Some(sentence(&cant_words(cant, agent))),
            )
        } else {
            (ToolFileState::Missing, None)
        };
        let writes = keeper_of(agent).writes(&would);
        let written = made(
            writes.as_ref().unwrap_or(&would),
            state,
            why,
            ToolSignIn::Unknown,
        );
        ToolFile {
            runs: mask(shown).runs(),
            ..written
        }
    };
    let files = SyncedAgent::ALL.map(file).into();
    Some((shown.clone(), files))
}

impl AgentTools {
    /// The person's own servers here, each once by its name as the first of their agents keeps it, in the shape a server is
    /// added in: what a window on another computer's workspace offers to add there. One the person turned off isn't offered,
    /// nor one over SSE, which a server is never added as.
    pub async fn own_servers(&self) -> Vec<NewServer> {
        let io = self.io();
        off_thread(move || {
            let mut found: Vec<NewServer> = Vec::new();
            for agent in SyncedAgent::ALL {
                for spec in agent_servers(agent, &io.theirs).servers {
                    let offered = spec.off != Some(true) && spec.transport != ServerTransport::Sse;
                    if offered && !found.iter().any(|one| one.name == spec.name) {
                        found.push(new_server_of(&spec));
                    }
                }
            }
            found
        })
        .await
    }

    /// One server opened out: for one of the person's, each agent's own file as it keeps it, or would where it isn't there;
    /// for a repository's own, its `.mcp.json`. With the count of its tools, where Althar's own check could read it. A
    /// repository's own is only asked once the person has turned it on: reading it never runs a command nobody chose.
    pub async fn server_detail(
        &self,
        name: &str,
        repository: Option<&str>,
    ) -> Result<ServerDetail, ActError> {
        let Some(project) = repository else {
            let (io, of) = (self.io(), name.to_owned());
            let found = off_thread(move || files_of(&io, &of)).await;
            let not_had = || refused(ServerRefusedWhy::NotHad, Some(name), None);
            let (shown, files) = found.ok_or_else(not_had)?;
            let probed = self.probed(&shown).await;
            return Ok(detail(name, mask(&shown).runs(), files, probed));
        };
        let of = project.to_owned();
        let roots = self.reads(move |connection| repositories::roots(connection, &of));
        let roots = roots.await?;
        let servers = off_thread(move || repositories::servers(&roots)).await;
        let spec = servers.into_iter().find(|one| one.name == name);
        let not_there = || refused(ServerRefusedWhy::NotInRepository, Some(name), None);
        let spec = spec.ok_or_else(not_there)?;
        let shown = mask(&spec);
        let file = ToolFile {
            agent: ToolFileAgent::Repository,
            r#where: ".mcp.json".to_owned(),
            state: ToolFileState::Yours,
            lines: keeper_of(SyncedAgent::Claude).lines(&shown),
            runs: shown.runs(),
            why: None,
            sign_in: ToolSignIn::Unknown,
            extra: Default::default(),
        };
        let (of, project) = (name.to_owned(), project.to_owned());
        let on = self.reads(move |connection| server_on(connection, &of, &project));
        let probed = if on.await? {
            self.probed(&spec).await
        } else {
            Err("It isn’t turned on here, so Althar hasn’t run it.".to_owned())
        };
        Ok(detail(name, shown.runs(), vec![file], probed))
    }

    /// Althar's own check of a server, with the variables its references name filled in.
    async fn probed(&self, spec: &ServerSpec) -> Probed {
        self.probes().ask(expanded_spec(spec, self.env())).await
    }

    /// Adds a server to each agent listed, in its own file, as the person's own: never over one of the same name there.
    pub async fn add_server(
        &self,
        server: NewServer,
        agents: Vec<SyncedAgent>,
    ) -> Result<(), ActError> {
        self.step(move |io| async move { add(&io, &server, &agents).await })
            .await?
    }

    /// Takes a server out of every agent whose file has it, and out of what sync keeps for it.
    pub async fn remove_server(&self, name: &str) -> Result<(), ActError> {
        let name = name.to_owned();
        self.step(move |io| async move { remove(&io, &name).await })
            .await?
    }
}

/// What is wrong with a server the person adds: why it is refused, and what of it.
fn problem_of(server: &NewServer, agents: &[SyncedAgent]) -> Option<ActError> {
    let of = |why| Some(refused(why, None, None));
    let trimmed = |text: &Option<String>| js::trim(text.as_deref().unwrap_or_default()).to_owned();
    let (url, command) = (trimmed(&server.url), trimmed(&server.command));
    let env = server.env.iter().flatten().map(|(name, _)| name);
    let headers = server.headers.iter().flatten().map(|(name, _)| name);
    if agents.is_empty() {
        return of(ServerRefusedWhy::NoAgent);
    }
    // One that begins with a hyphen, an agent's command takes for an option.
    if !NAME.test(&server.name) || server.name.starts_with('-') {
        return of(ServerRefusedWhy::BadName);
    }
    if server.name.eq_ignore_ascii_case("althar") {
        return of(ServerRefusedWhy::Althar);
    }
    match (url.is_empty(), command.is_empty()) {
        (true, true) => return of(ServerRefusedWhy::Nowhere),
        (false, false) => return of(ServerRefusedWhy::Both),
        (false, true) => {
            let web = Url::parse(&url).is_ok_and(|url| matches!(url.scheme(), "https" | "http"));
            if !web {
                return of(ServerRefusedWhy::Scheme);
            }
            if server.args.as_ref().is_some_and(|args| !args.is_empty()) {
                return of(ServerRefusedWhy::Arguments);
            }
            if env.clone().next().is_some() {
                return of(ServerRefusedWhy::Variables);
            }
        }
        (true, false) if headers.clone().next().is_some() => {
            return of(ServerRefusedWhy::Headers);
        }
        (true, false) => {}
    }
    if let Some(name) = env.clone().find(|name| !VARIABLE.test(name)) {
        return Some(refused(ServerRefusedWhy::BadVariable, Some(name), None));
    }
    let name = headers.clone().find(|name| !HEADER.test(name))?;
    Some(refused(ServerRefusedWhy::BadHeader, Some(name), None))
}

/// The server as the agents' files keep it.
fn spec_of(server: &NewServer) -> ServerSpec {
    let texts = |values: &Option<std::collections::BTreeMap<String, String>>| {
        let values = values.clone().filter(|values| !values.is_empty());
        values.map(Texts::from_iter)
    };
    let trimmed = |text: &Option<String>| js::trim(text.as_deref().unwrap_or_default()).to_owned();
    let url = trimmed(&server.url);
    if url.is_empty() {
        ServerSpec {
            command: Some(trimmed(&server.command)),
            args: server.args.clone().filter(|args| !args.is_empty()),
            env: texts(&server.env),
            ..ServerSpec::new(&server.name, ServerTransport::Stdio)
        }
    } else {
        ServerSpec {
            url: Some(url),
            headers: texts(&server.headers),
            ..ServerSpec::new(&server.name, ServerTransport::Http)
        }
    }
}

/// A server as it is added, from how a file keeps it: the token it reads from a variable goes as the header it makes of it.
fn new_server_of(spec: &ServerSpec) -> NewServer {
    let texts = |texts: &Texts| {
        let each = texts
            .iter()
            .map(|(name, text)| (name.to_owned(), text.to_owned()));
        Some(each.collect()).filter(|texts: &BTreeMap<_, _>| !texts.is_empty())
    };
    let mut server = NewServer {
        name: spec.name.clone(),
        command: None,
        args: None,
        env: None,
        url: spec.url.clone(),
        headers: None,
        extra: Default::default(),
    };
    if spec.url.is_some() {
        let mut headers = spec.headers.clone().unwrap_or_default();
        if let Some(variable) = &spec.token_variable {
            headers.set("Authorization", format!("Bearer ${{{variable}}}"));
        }
        server.headers = texts(&headers);
    } else {
        server.command = Some(spec.command.clone().unwrap_or_default());
        server.args = spec.args.clone().filter(|args| !args.is_empty());
        server.env = spec.env.as_ref().and_then(texts);
    }
    server
}

/// The agents not changed, each with why, as the call's one failure; none where each was.
fn not_changed(failures: Vec<(SyncedAgent, String)>) -> Result<(), ActError> {
    if failures.is_empty() {
        return Ok(());
    }
    let said = failures.iter().map(|(agent, why)| {
        let why = why.strip_suffix('.').unwrap_or(why);
        format!("{} wasn’t changed: {why}.", keeper_of(*agent).name)
    });
    Err(ActError::Said {
        words: said.collect::<Vec<_>>().join(" "),
        code: Box::new(ErrorCode::ServerRefused {
            why: ServerRefusedWhy::Unchanged,
            name: None,
            agents: None,
        }),
    })
}

fn has(found: &AgentServers, name: &str) -> bool {
    found.servers.iter().any(|one| one.name == name)
}

/// Sync's record sees it as already seen, so a switch that is on doesn't take it for one the person added by hand.
pub async fn add(io: &Io, server: &NewServer, agents: &[SyncedAgent]) -> Result<(), ActError> {
    let listed = SyncedAgent::ALL.into_iter();
    let listed: Vec<SyncedAgent> = listed.filter(|agent| agents.contains(agent)).collect();
    if let Some(problem) = problem_of(server, &listed) {
        return Err(problem);
    }
    let (mut record, before, _) = settled(io).await.map_err(kept)?;
    let mut listed: Vec<&AgentServers> = before.iter().collect();
    listed.retain(|found| agents.contains(&found.agent));
    let taken = listed.iter().filter(|found| has(found, &server.name));
    let taken: Vec<String> = taken
        .map(|found| keeper_of(found.agent).name.to_owned())
        .collect();
    if !taken.is_empty() {
        return Err(refused(
            ServerRefusedWhy::Taken,
            Some(&server.name),
            Some(taken),
        ));
    }
    let spec = spec_of(server);
    let mut failures = Vec::new();
    for found in listed {
        let agent = found.agent;
        let failed = if let Some(problem) = found.problem {
            Some(format!("its settings can’t be read: {problem}"))
        } else if let Some(cant) = keeper_of(agent).cant(&spec) {
            Some(cant_words(Cant::Agent(cant), agent))
        } else if let Err(why) = back_up(io, &mut record, agent, &found.path).await {
            Some(why)
        } else {
            let written = write(io, agent, &found.path, Write::Server(&spec)).await;
            written.err().map(|why| why.why(agent))
        };
        match failed {
            Some(why) => failures.push((agent, why)),
            None => record.kept_out[agent].retain(|name| *name != spec.name),
        }
    }
    keep_seen(io, record).await.map_err(kept)?;
    not_changed(failures)
}

/// Where one agent couldn't be changed, or its file read, the others keep it out, so sync doesn't copy it back from that
/// one.
pub async fn remove(io: &Io, name: &str) -> Result<(), ActError> {
    let (mut record, agents, _) = settled(io).await.map_err(kept)?;
    let having = agents
        .iter()
        .filter(|found| found.problem.is_none() && has(found, name));
    let having: Vec<&AgentServers> = having.collect();
    // A file that can't be read has it still, for all Althar knows, where it had it.
    let unread = agents.iter().filter_map(|found| {
        let agent = found.agent;
        let its = |each: &sync::Added| each.agent == agent && each.spec.name == name;
        let had =
            record.seen[agent].iter().any(|seen| seen == name) || record.added.iter().any(its);
        let problem = found.problem.filter(|_| had)?;
        Some((agent, format!("its settings can’t be read: {problem}")))
    });
    let unread: Vec<(SyncedAgent, String)> = unread.collect();
    let known = record.added.iter().any(|each| each.spec.name == name)
        || SyncedAgent::ALL
            .iter()
            .any(|agent| record.kept_out[*agent].iter().any(|out| out == name))
        || record.picks.contains_key(name);
    if having.is_empty() && unread.is_empty() && !known {
        return Err(refused(ServerRefusedWhy::NotHad, Some(name), None));
    }
    let mut failures = Vec::new();
    for found in having {
        let agent = found.agent;
        let failed = match back_up(io, &mut record, agent, &found.path).await {
            Err(why) => Some(why),
            Ok(()) => {
                let written = write(io, agent, &found.path, Write::Out(name)).await;
                written.err().map(|why| why.why(agent))
            }
        };
        match failed {
            Some(why) => failures.push((agent, why)),
            // Taken out by Althar itself: a file left with nothing in it says no more than that.
            None => record.seen[agent].retain(|seen| seen != name),
        }
    }
    let still_in = |agent| failures.iter().any(|(each, _)| *each == agent);
    let not_read = |agent| unread.iter().any(|(each, _)| *each == agent);
    // What Althar wrote in a file it can't read stays its own, to be taken out once it can be.
    record
        .added
        .retain(|each| each.spec.name != name || still_in(each.agent) || not_read(each.agent));
    record.replaced.retain(|each| each.before.spec.name != name);
    let partly = !failures.is_empty() || !unread.is_empty();
    for agent in SyncedAgent::ALL {
        record.kept_out[agent].retain(|out| out != name);
        if partly && !still_in(agent) {
            with(&mut record.kept_out[agent], name);
        }
    }
    record.picks.remove(name);
    let signed_in = format!("{name}:");
    record
        .signed_in
        .retain(|each| !each.starts_with(&signed_in));
    keep_seen(io, record).await.map_err(kept)?;
    failures.extend(unread);
    not_changed(failures)
}
