//! What sync does (`mcpSync.ts`): each step reads the record and the agents' files, writes through each agent's own command
//! or in its file's place, and keeps what it did. One step runs at a time, on work that finishes what it has begun
//! (`AgentTools::step`); a quit part-way loses nothing that is written, as each write is kept as it is done.

use std::collections::{BTreeMap, HashSet};
use std::io;

use althar_agents::programs::installs::quoted;
use althar_agents::servers::keepers::{Keeps, keeper_of};
use althar_agents::servers::{AgentServers, ServerSpec, SyncedAgent, as_written};

use super::writes::{Write, back_up, copied, write};
use super::{
    Added, Before, SinceEntry, SinceKind, SyncRecord, Way, plan, read, seen_now, sign_in_key,
};
use crate::agents::off_thread;
use crate::agents::tools::Io;
use crate::agents::tools::records::with;

/// What a step left: the record, and what it couldn't do, in each agent's own words.
#[derive(Clone, Debug)]
pub struct Reconciled {
    pub record: SyncRecord,
    pub errors: Vec<String>,
}

/// The record and each agent's servers, as they are now.
pub(in crate::agents::tools) async fn looked(io: &Io) -> (SyncRecord, Vec<AgentServers>) {
    let (folder, theirs) = (io.folder.clone(), io.theirs.clone());
    off_thread(move || (SyncRecord::read(&folder), read(&theirs))).await
}

pub(in crate::agents::tools) async fn recorded(io: &Io) -> SyncRecord {
    let folder = io.folder.clone();
    off_thread(move || SyncRecord::read(&folder)).await
}

/// Keeps the record, and gives it back.
pub(in crate::agents::tools) async fn keep(io: &Io, record: SyncRecord) -> io::Result<SyncRecord> {
    let folder = io.folder.clone();
    off_thread(move || record.write(&folder).map(|()| record)).await
}

/// Keeps the record with each agent's servers as last seen now.
pub(in crate::agents::tools) async fn keep_seen(
    io: &Io,
    mut record: SyncRecord,
) -> io::Result<SyncRecord> {
    let (folder, theirs) = (io.folder.clone(), io.theirs.clone());
    off_thread(move || {
        record.seen = seen_now(&read(&theirs), &record.seen);
        record.write(&folder).map(|()| record)
    })
    .await
}

/// What is said where one of the person's own can't be written back: where the copy is that has it.
fn has_a_copy(agent: SyncedAgent, before: &Before) -> String {
    format!(
        "{}: Althar can’t write your own {} back as it was. It is in the copy it kept of your settings, {}.",
        keeper_of(agent).name,
        before.spec.name,
        before.copy
    )
}

/// Puts one of the person's back through its agent's command, after what was to go in its place couldn't: whole, or as much
/// as the command takes.
async fn restored(io: &Io, agent: SyncedAgent, path: &str, before: &Before) -> Result<(), String> {
    let lost = has_a_copy(agent, before);
    let Some(entry) = &before.entry else {
        if keeper_of(agent).cant(&before.spec).is_none() {
            drop(write(io, agent, path, Write::Server(&before.spec)).await);
        }
        return Err(lost);
    };
    let back = write(io, agent, path, Write::Entry(&before.spec.name, entry)).await;
    back.map_err(|why| format!("{} {lost}", why.said(agent)))
}

/// Takes what Althar wrote back out of an agent, and gives back what it was written over. One that can't be given back stays
/// as Althar wrote it, and where the person's is, is said.
async fn take_back(io: &Io, added: &Added, path: &str) -> Result<(), String> {
    let (agent, name) = (added.agent, &added.spec.name);
    let Some(before) = &added.before else {
        let out = write(io, agent, path, Write::Out(name)).await;
        return out.map_err(|why| why.said(agent));
    };
    let Some(entry) = &before.entry else {
        return Err(has_a_copy(agent, before));
    };
    let out = write(io, agent, path, Write::Out(name)).await;
    out.map_err(|why| why.said(agent))?;
    let Err(why) = write(io, agent, path, Write::Entry(name, entry)).await else {
        return Ok(());
    };
    let why = why.said(agent);
    match write(io, agent, path, Write::Server(&added.spec)).await {
        Ok(()) => Err(why),
        Err(_) => Err(format!("{why} {}", has_a_copy(agent, before))),
    }
}

/// One of the person's own, kept to be given back, before a server they picked is written over it.
async fn kept_before(
    io: &Io,
    agent: SyncedAgent,
    path: &str,
    spec: &ServerSpec,
) -> Result<Before, String> {
    let (folder, now, path) = (io.folder.clone(), io.now.clone(), path.to_owned());
    let spec = spec.clone();
    let kept = off_thread(move || {
        let entry = keeper_of(agent).entry(&path, &spec.name);
        let copy = copied(&folder, &now, agent, &path)?.unwrap_or_default();
        Ok(Before { spec, entry, copy })
    });
    kept.await.map_err(|error: io::Error| error.to_string())
}

/// Writes a server into an agent, over another way of it where `over` is the one there, and keeps that it did.
async fn written(
    io: &Io,
    record: &mut SyncRecord,
    agent: SyncedAgent,
    path: &str,
    (spec, over): (ServerSpec, Option<ServerSpec>),
) -> Result<(), String> {
    back_up(io, record, agent, path).await?;
    let mine = record.added.iter().find(|each| each.is(agent, &spec.name));
    let mut before = mine.and_then(|mine| mine.before.clone());
    if let (Some(over), None) = (&over, mine) {
        before = Some(kept_before(io, agent, path, over).await?);
    }
    // In a file edited in place it is one write; through the agent's command the old one goes first.
    let first = over.is_some() && matches!(keeper_of(agent).keeps, Keeps::Command { .. });
    if first {
        let out = write(io, agent, path, Write::Out(&spec.name)).await;
        out.map_err(|why| why.said(agent))?;
    }
    if let Err(why) = write(io, agent, path, Write::Server(&spec)).await {
        let why = why.said(agent);
        // What was there is put back, Althar's own or the person's.
        let back = match (mine, &before) {
            _ if !first => Ok(()),
            (Some(mine), _) => {
                let back = write(io, agent, path, Write::Server(&mine.spec)).await;
                back.map_err(|why| why.said(agent))
            }
            (None, Some(before)) => restored(io, agent, path, before).await,
            (None, None) => Ok(()),
        };
        return Err(match back {
            Ok(()) => why,
            Err(more) => format!("{why} {more}"),
        });
    }
    record.added.retain(|each| !each.is(agent, &spec.name));
    with(&mut record.seen[agent], &spec.name);
    record.added.push(Added {
        agent,
        spec,
        at: io.now.to_string(),
        before,
    });
    Ok(())
}

/// A line under Since: something the person took out of an agent, or added to one and Althar copied.
fn since(io: &Io, server: &str, from: SyncedAgent, to: Option<Vec<SyncedAgent>>) -> SinceEntry {
    SinceEntry {
        id: format!("{}:{server}:{}", io.now, from.word()),
        at: io.now.to_string(),
        server: server.to_owned(),
        kind: match to {
            Some(_) => SinceKind::Copied,
            None => SinceKind::TookOut,
        },
        from,
        to: to.unwrap_or_default(),
        undone: false,
    }
}

/// The agents' servers that could be read.
fn readable(agents: &[AgentServers]) -> impl Iterator<Item = &AgentServers> {
    agents.iter().filter(|found| found.problem.is_none())
}

fn server_in<'a>(
    agents: &'a [AgentServers],
    agent: SyncedAgent,
    name: &str,
) -> Option<(&'a str, &'a ServerSpec)> {
    let found = readable(agents).find(|each| each.agent == agent)?;
    let server = found.servers.iter().find(|server| server.name == name)?;
    Some((&found.path, server))
}

/// Why an agent's file couldn't be read, so what Althar wrote there stays its own until it can.
fn unread(agents: &[AgentServers], agent: SyncedAgent) -> Option<String> {
    let found = agents.iter().find(|each| each.agent == agent)?;
    let problem = found.problem?;
    Some(format!(
        "{}: {}: {problem}.",
        keeper_of(agent).name,
        found.file
    ))
}

/// What the person changed in their agents since Althar last looked, taken into the record: what they took out is kept out
/// there, and one of Althar's that they changed is theirs. Gives the servers they added, by the agent they added it to.
fn took_in(
    io: &Io,
    record: &mut SyncRecord,
    agents: &[AgentServers],
) -> BTreeMap<String, SyncedAgent> {
    let mut fresh: BTreeMap<String, SyncedAgent> = BTreeMap::new();
    let was = record.added.clone();
    let mut lines: Vec<SinceEntry> = Vec::new();
    for found in readable(agents) {
        let agent = found.agent;
        let now: HashSet<&str> = found
            .servers
            .iter()
            .map(|server| server.name.as_str())
            .collect();
        let before = std::mem::take(&mut record.seen[agent]);
        if record.looked {
            for server in &found.servers {
                if !before.contains(&server.name) && !fresh.contains_key(&server.name) {
                    fresh.insert(server.name.clone(), agent);
                }
            }
        }
        // What Althar added there and the person took out: it stays out there.
        let gone = |each: &Added| each.agent == agent && !now.contains(each.spec.name.as_str());
        for each in was.iter().filter(|each| gone(each)) {
            with(&mut record.kept_out[agent], &each.spec.name);
            lines.push(since(io, &each.spec.name, agent, None));
        }
        record.added.retain(|each| !gone(each));
        // What the person took out of an agent that was theirs there: kept out too, so it isn't copied back.
        for (at, name) in before.iter().enumerate() {
            let twice = before.iter().take(at).any(|one| one == name);
            if twice || now.contains(name.as_str()) || was.iter().any(|each| each.is(agent, name)) {
                continue;
            }
            with(&mut record.kept_out[agent], name);
            lines.push(since(io, name, agent, None));
        }
        record.seen[agent] = before;
    }
    lines.reverse();
    lines.append(&mut record.since);
    record.since = lines;
    // One Althar wrote that the person changed since is theirs now: it is no longer Althar's to take back, and a pick that
    // made it so is asked again, under To settle, rather than written over their change.
    let SyncRecord { added, picks, .. } = record;
    added.retain(|each| {
        let now = server_in(agents, each.agent, &each.spec.name);
        let theirs = now.is_some_and(|(_, now)| !as_written(now, &each.spec));
        if theirs
            && picks
                .get(&each.spec.name)
                .is_some_and(|way| *way != Way::Apart)
        {
            picks.remove(&each.spec.name);
        }
        !theirs
    });
    fresh
}

/// Brings the agents in step, while the switch is on: what the person took out of an agent since is kept out there; what
/// they added to one is copied to the others; and what the plan adds is written, each through its agent's own command. A
/// write that fails is said, and the rest goes on.
pub async fn reconcile(io: &Io) -> io::Result<Reconciled> {
    let (mut record, agents) = looked(io).await;
    if !record.on {
        record.seen = seen_now(&agents, &record.seen);
        record.looked = true;
        let record = keep(io, record).await?;
        return Ok(Reconciled {
            record,
            errors: Vec::new(),
        });
    }
    let mut errors = Vec::new();
    let fresh = took_in(io, &mut record, &agents);
    // One kept out of an agent that Althar couldn't take back yet, still as written there: taken back again now, or said
    // again.
    let mut added = Vec::new();
    for each in std::mem::take(&mut record.added) {
        let out = record.kept_out[each.agent].contains(&each.spec.name);
        let there = server_in(&agents, each.agent, &each.spec.name).filter(|_| out);
        let Some((path, _)) = there else {
            added.push(each);
            continue;
        };
        if let Err(why) = take_back(io, &each, path).await {
            errors.push(why);
            added.push(each);
        }
    }
    record.added = added;
    let planned = plan(&record, agents);
    let replaces = planned.replaces.into_iter();
    let writes = replaces.map(|one| (one.agent, one.spec, Some(one.before)));
    let adds = planned
        .adds
        .into_iter()
        .map(|one| (one.agent, one.spec, None));
    let writes: Vec<_> = writes.chain(adds).collect();
    let mut copied: Vec<(String, Vec<SyncedAgent>)> = Vec::new();
    // Nothing is written where what is written couldn't be kept.
    record = keep(io, record).await?;
    for (agent, spec, over) in writes {
        let found = planned.agents.iter().find(|each| each.agent == agent);
        let path = found.map(|found| found.path.as_str()).unwrap_or_default();
        let name = spec.name.clone();
        if let Err(why) = written(io, &mut record, agent, path, (spec, over)).await {
            errors.push(why);
            continue;
        }
        record = keep(io, record).await?;
        if !fresh.contains_key(&name) {
            continue;
        }
        match copied.iter_mut().find(|(server, _)| *server == name) {
            Some((_, to)) => to.push(agent),
            None => copied.push((name, vec![agent])),
        }
    }
    // A server the person added to one agent, now copied to the others: said under Since, with Undo.
    for (server, to) in copied {
        if let Some(from) = fresh.get(&server) {
            record.since.insert(0, since(io, &server, *from, Some(to)));
        }
    }
    record.since.truncate(20);
    record.looked = true;
    record.errors.clone_from(&errors);
    let record = keep_seen(io, record).await?;
    Ok(Reconciled { record, errors })
}

/// Turns the switch on, and brings the agents in step.
pub async fn turn_on(io: &Io) -> io::Result<Reconciled> {
    let mut record = recorded(io).await;
    record.on = true;
    keep(io, record).await?;
    reconcile(io).await
}

/// Turns the switch off: what it added stays in each agent, the person's now, or comes back out of each, where it is still
/// as Althar wrote it. What the person changed since stays as they left it. Gives what couldn't be taken back.
pub async fn turn_off(io: &Io, takes_back: bool) -> io::Result<Vec<String>> {
    let (mut record, agents) = looked(io).await;
    let mut errors = Vec::new();
    // What it couldn't take back stays its own, to take back again; the rest is the person's now.
    let mut kept = Vec::new();
    if takes_back {
        for each in std::mem::take(&mut record.added) {
            if let Some(why) = unread(&agents, each.agent) {
                errors.push(why);
                kept.push(each);
                continue;
            }
            let there = server_in(&agents, each.agent, &each.spec.name);
            // Changed since, or gone: the person's now, and left as it is.
            let Some((path, _)) = there.filter(|(_, now)| as_written(now, &each.spec)) else {
                continue;
            };
            if let Err(why) = take_back(io, &each, path).await {
                errors.push(why);
                kept.push(each);
            }
        }
    }
    record.on = false;
    record.added = kept;
    record.errors.clone_from(&errors);
    keep_seen(io, record).await?;
    Ok(errors)
}

/// Keeps a server out of one agent: taken back out where Althar added it and it is still as Althar wrote it; left as it is
/// where the person changed it since, which makes it theirs; left out of the plan where it isn't there.
pub async fn keep_out(io: &Io, agent: SyncedAgent, server: &str) -> io::Result<()> {
    keep_out_of(io, &[agent], server).await
}

async fn keep_out_of(io: &Io, agents: &[SyncedAgent], server: &str) -> io::Result<()> {
    let (mut record, found) = looked(io).await;
    record.errors = Vec::new();
    for agent in agents.iter().copied() {
        with(&mut record.kept_out[agent], server);
        let Some(at) = record.added.iter().position(|each| each.is(agent, server)) else {
            continue;
        };
        let mine = record.added.remove(at);
        let there = server_in(&found, agent, server);
        let failed = match there.filter(|(_, now)| as_written(now, &mine.spec)) {
            Some((path, _)) => take_back(io, &mine, path).await.err(),
            None => unread(&found, agent),
        };
        if let Some(why) = failed {
            record.errors.push(why);
            record.added.insert(at, mine);
        }
    }
    keep_seen(io, record).await?;
    Ok(())
}

/// Puts a server kept out of an agent back in the plan, and, while the switch is on, back in the agent.
pub async fn put_back(io: &Io, agent: SyncedAgent, server: &str) -> io::Result<Reconciled> {
    let mut record = recorded(io).await;
    record.kept_out[agent].retain(|name| name != server);
    keep(io, record).await?;
    reconcile(io).await
}

/// Picks whose way a server set up two ways runs everywhere, or leaves it out of syncing.
pub async fn pick_way(io: &Io, server: &str, way: Way) -> io::Result<Reconciled> {
    let mut record = recorded(io).await;
    record.picks.insert(server.to_owned(), way);
    keep(io, record).await?;
    reconcile(io).await
}

/// Undoes a line under Since: what it copied taken back out of each agent and kept out; what was taken out put back.
pub async fn undo_since(io: &Io, id: &str) -> io::Result<()> {
    let mut record = recorded(io).await;
    let entry = record.since.iter_mut().find(|each| each.id == id);
    let Some(entry) = entry.filter(|entry| !entry.undone) else {
        return Ok(());
    };
    entry.undone = true;
    let entry = entry.clone();
    keep(io, record).await?;
    match entry.kind {
        SinceKind::Copied => keep_out_of(io, &entry.to, &entry.server).await?,
        SinceKind::TookOut => drop(put_back(io, entry.from, &entry.server).await?),
    }
    Ok(())
}

/// A server's sign-in in one agent, as the line the person runs in a terminal: each agent keeps its own, so each signs in on
/// its own. It goes off To settle once started. OpenCode's is started from OpenCode itself.
pub async fn sign_in(io: &Io, agent: SyncedAgent, server: &str) -> io::Result<Option<String>> {
    let mut record = recorded(io).await;
    with(&mut record.signed_in, &sign_in_key(server, agent));
    keep(io, record).await?;
    let keeper = keeper_of(agent);
    Ok(match keeper.keeps {
        Keeps::Command { login, .. } => {
            // Each a word of its own to the shell, whatever the server is called.
            let words = login(server).into_iter();
            let words = words.map(|word| quoted(&word, io.theirs.system));
            let line = std::iter::once(keeper.program.to_owned()).chain(words);
            Some(line.collect::<Vec<_>>().join(" "))
        }
        Keeps::File { .. } => None,
    })
}
