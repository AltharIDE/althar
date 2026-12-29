//! What sync does (`mcpSync.ts`): each step reads the record and the agents' files, writes through each agent's own command
//! or in its file's place, and keeps what it did. One step runs at a time, on work that finishes what it has begun
//! (`AgentTools::step`); a quit part-way loses nothing that is written, as each write is kept as it is done.

use std::collections::{BTreeMap, HashSet};
use std::io;

use althar_agents::programs::installs::quoted;
use althar_agents::servers::keepers::{Keeps, keeper_of};
use althar_agents::servers::{AgentServers, SyncedAgent, as_written};

use super::guarded::{gone_back, settled, taken_over, written};
use super::looking::{keep, keep_seen, path_of, readable, recorded, server_in};
use super::{Replaced, SinceEntry, SinceKind, SyncRecord, Way, plan, seen_now, sign_in_key};
use crate::agents::tools::Io;
use crate::agents::tools::records::with;

/// What a step left: the record, and what it couldn't do, in each agent's own words.
#[derive(Clone, Debug)]
pub struct Reconciled {
    pub record: SyncRecord,
    pub errors: Vec<String>,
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
        let now = found.servers.iter().map(|server| server.name.as_str());
        let now: HashSet<&str> = now.collect();
        let before = std::mem::take(&mut record.seen[agent]);
        if record.looked {
            for server in &found.servers {
                if !before.contains(&server.name) && !fresh.contains_key(&server.name) {
                    fresh.insert(server.name.clone(), agent);
                }
            }
        }
        // What isn't there now, but where Althar itself has it out.
        let gone: Vec<&str> = (was.iter().filter(|each| each.agent == agent))
            .map(|each| each.spec.name.as_str())
            .chain(before.iter().map(String::as_str))
            .filter(|name| !now.contains(name) && !record.under_way(agent, name))
            .collect();
        let of_althars = |name: &str| was.iter().find(|each| each.is(agent, name));
        // What Althar added there and the person took out: it stays out there, what it was written over kept, and said. What
        // was theirs there and they took out is kept out too, so it isn't copied back.
        for (at, name) in gone.iter().enumerate() {
            if gone.iter().take(at).any(|one| one == name) {
                continue;
            }
            with(&mut record.kept_out[agent], name);
            lines.push(since(io, name, agent, None));
            let before = of_althars(name).and_then(|each| each.before.clone());
            let replaced = before.map(|before| Replaced { agent, before });
            record.replaced.extend(replaced);
        }
        record
            .added
            .retain(|each| each.agent != agent || !gone.contains(&each.spec.name.as_str()));
        record
            .replaced
            .retain(|each| each.agent != agent || !now.contains(each.before.spec.name.as_str()));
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
    let (mut record, agents, mut errors) = settled(io).await?;
    if !record.on {
        record.seen = seen_now(&agents, &record.seen);
        record.looked = true;
        if !errors.is_empty() {
            record.errors.clone_from(&errors);
        }
        keep(io, &record).await?;
        return Ok(Reconciled { record, errors });
    }
    let fresh = took_in(io, &mut record, &agents);
    // Nothing is written where what is written couldn't be kept.
    keep(io, &record).await?;
    // One kept out of an agent that Althar couldn't take back yet, still as written there: taken back again now, or said
    // again.
    for each in record.added.clone() {
        let (agent, name) = (each.agent, &each.spec.name);
        let out = record.kept_out[agent].contains(name);
        if !out || server_in(&agents, agent, name).is_none() {
            continue;
        }
        let back = gone_back(io, &mut record, &agents, &each).await?;
        errors.extend(back.err());
    }
    let planned = plan(&record, agents);
    let replaces = planned.replaces.into_iter();
    let writes = replaces.map(|one| (one.agent, one.spec, Some(one.before)));
    let adds = planned.adds.into_iter();
    let adds = adds.map(|one| (one.agent, one.spec, None));
    let writes: Vec<_> = writes.chain(adds).collect();
    let mut copied: Vec<(String, Vec<SyncedAgent>)> = Vec::new();
    for (agent, spec, over) in writes {
        // Each write is whole, so Althar stopping leaves the rest for when it starts again.
        if (io.stopping)() {
            break;
        }
        let name = spec.name.clone();
        if record.under_way(agent, &name) {
            continue;
        }
        let path = path_of(&planned.agents, agent);
        let done = written(io, &mut record, agent, path, (spec, over)).await?;
        keep(io, &record).await?;
        if let Err(why) = done {
            errors.push(why);
            continue;
        }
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
    errors.extend(record.replaced.iter().map(taken_over));
    let errors = once_each(errors);
    record.since.truncate(20);
    record.looked = true;
    record.errors.clone_from(&errors);
    let record = keep_seen(io, record).await?;
    Ok(Reconciled { record, errors })
}

/// Each said once: a file that can't be read is, whatever Althar has in it.
fn once_each(errors: Vec<String>) -> Vec<String> {
    let mut said = Vec::new();
    for error in errors {
        with(&mut said, &error);
    }
    said
}

/// Turns the switch on, and brings the agents in step.
pub async fn turn_on(io: &Io) -> io::Result<Reconciled> {
    let mut record = recorded(io).await?;
    record.on = true;
    keep(io, &record).await?;
    reconcile(io).await
}

/// Turns the switch off: what it added stays in each agent, the person's now, or comes back out of each, where it is still
/// as Althar wrote it. What the person changed since stays as they left it. Gives what couldn't be taken back.
pub async fn turn_off(io: &Io, takes_back: bool) -> io::Result<Vec<String>> {
    let (mut record, agents, mut errors) = settled(io).await?;
    // Off first: Althar stopping part-way leaves the rest its own, and never writes back what was taken out.
    record.on = false;
    if takes_back {
        keep(io, &record).await?;
        let replaced = std::mem::take(&mut record.replaced);
        errors.extend(replaced.iter().map(taken_over));
        for each in record.added.clone() {
            if (io.stopping)() {
                errors.push(STOPPED.to_owned());
                break;
            }
            let back = gone_back(io, &mut record, &agents, &each).await?;
            keep(io, &record).await?;
            errors.extend(back.err());
        }
    } else {
        // The person's now.
        record.added = Vec::new();
    }
    let errors = once_each(errors);
    record.errors.clone_from(&errors);
    keep_seen(io, record).await?;
    Ok(errors)
}

const STOPPED: &str = "Althar was stopping, so not all of what it added was taken back. Turn this on and off again to take back the rest.";

/// Keeps a server out of one agent: taken back out where Althar added it and it is still as Althar wrote it; left as it is
/// where the person changed it since, which makes it theirs; left out of the plan where it isn't there.
pub async fn keep_out(io: &Io, agent: SyncedAgent, server: &str) -> io::Result<()> {
    keep_out_of(io, &[agent], server).await
}

async fn keep_out_of(io: &Io, among: &[SyncedAgent], server: &str) -> io::Result<()> {
    let (mut record, agents, mut errors) = settled(io).await?;
    for agent in among.iter().copied() {
        with(&mut record.kept_out[agent], server);
    }
    keep(io, &record).await?;
    for agent in among.iter().copied() {
        let mine = record.added.iter().find(|each| each.is(agent, server));
        if let Some(mine) = mine.cloned() {
            let back = gone_back(io, &mut record, &agents, &mine).await?;
            errors.extend(back.err());
        }
    }
    record.errors = errors;
    keep_seen(io, record).await?;
    Ok(())
}

/// Puts a server kept out of an agent back in the plan, and, while the switch is on, back in the agent.
pub async fn put_back(io: &Io, agent: SyncedAgent, server: &str) -> io::Result<Reconciled> {
    let mut record = recorded(io).await?;
    record.kept_out[agent].retain(|name| name != server);
    keep(io, &record).await?;
    reconcile(io).await
}

/// Picks whose way a server set up two ways runs everywhere, or leaves it out of syncing.
pub async fn pick_way(io: &Io, server: &str, way: Way) -> io::Result<Reconciled> {
    let mut record = recorded(io).await?;
    record.picks.insert(server.to_owned(), way);
    keep(io, &record).await?;
    reconcile(io).await
}

/// Undoes a line under Since: what it copied taken back out of each agent and kept out; what was taken out put back.
pub async fn undo_since(io: &Io, id: &str) -> io::Result<()> {
    let mut record = recorded(io).await?;
    let entry = record.since.iter_mut().find(|each| each.id == id);
    let Some(entry) = entry.filter(|entry| !entry.undone) else {
        return Ok(());
    };
    entry.undone = true;
    let entry = entry.clone();
    keep(io, &record).await?;
    match entry.kind {
        SinceKind::Copied => keep_out_of(io, &entry.to, &entry.server).await?,
        SinceKind::TookOut => drop(put_back(io, entry.from, &entry.server).await?),
    }
    Ok(())
}

/// A server's sign-in in one agent, as the line the person runs in a terminal: each agent keeps its own, so each signs in on
/// its own. It goes off To settle once started. OpenCode's is started from OpenCode itself.
pub async fn sign_in(io: &Io, agent: SyncedAgent, server: &str) -> io::Result<Option<String>> {
    let mut record = recorded(io).await?;
    with(&mut record.signed_in, &sign_in_key(server, agent));
    keep(io, &record).await?;
    let keeper = keeper_of(agent);
    Ok(match keeper.keeps {
        // One its command would take for an option of its own, it can't sign in to.
        Keeps::Command { .. } if server.starts_with('-') => None,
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
