//! What sync reads before each step: its record, and each agent's servers, as they are now. A file says only what is in it:
//! one that has gone, or that another took the place of, says nothing of the servers that were seen there.

use std::io;
use std::path::Path;

use althar_agents::servers::keepers::keeper_of;
use althar_agents::servers::{AgentServers, ServerSpec, SyncedAgent, as_written};

use super::{Added, Elsewhere, SyncRecord, read, seen_now};
use crate::agents::off_thread;
use crate::agents::tools::Io;

const GONE: &str = "it’s gone, or empty, and it had servers when Althar last looked";

/// Those of an agent, taken out of a list.
fn taken<T>(all: &mut Vec<T>, its: impl Fn(&T) -> bool) -> Vec<T> {
    let (its, others) = std::mem::take(all).into_iter().partition(its);
    *all = others;
    its
}

/// The record as it is once an agent keeps its servers in another file: what was kept of the one before stays with that one.
fn moved_to(record: &mut SyncRecord, was: String, found: &AgentServers) {
    let agent = found.agent;
    let back = record.others.remove(&found.path);
    // A file that has gone was renamed, and what Althar wrote there is still its own where the new one has it.
    let carried = back.is_none() && !Path::new(&was).exists();
    let mut added = taken(&mut record.added, |each| each.agent == agent);
    let began = taken(&mut record.began, |each| each.agent == agent);
    let seen = std::mem::take(&mut record.seen[agent]);
    let back = back.unwrap_or_else(|| {
        let names = found.servers.iter().map(|server| server.name.clone());
        let written = |each: &Added| {
            let now = found.servers.iter().find(|one| one.name == each.spec.name);
            carried && now.is_some_and(|now| as_written(now, &each.spec))
        };
        Elsewhere {
            seen: names
                .filter(|name| !carried || seen.contains(name))
                .collect(),
            added: taken(&mut added, written),
            began: Vec::new(),
        }
    });
    record.seen[agent] = back.seen;
    record.added.extend(back.added);
    record.began.extend(back.began);
    let left = Elsewhere { seen, added, began };
    if left != Elsewhere::default() {
        record.others.insert(was, left);
    }
}

/// The record and each agent's servers, where the record is what was kept and they are what was found. A file that isn't
/// there, or has nothing in it, says nothing of the servers that were seen there: it is one that can't be read, until one
/// that can says what is in it.
pub(super) fn looked_at(
    mut record: SyncRecord,
    mut found: Vec<AgentServers>,
) -> (SyncRecord, Vec<AgentServers>) {
    for each in &mut found {
        let agent = each.agent;
        let was = record.files[agent].replace(each.path.clone());
        if let Some(was) = was.filter(|was| *was != each.path) {
            moved_to(&mut record, was, each);
        }
        let had = !record.seen[agent].is_empty()
            || record.added.iter().any(|one| one.agent == agent)
            || record.began.iter().any(|one| one.agent == agent);
        if each.nothing && had {
            each.problem = Some(GONE);
        }
    }
    (record, found)
}

/// The record and each agent's servers, as they are now.
pub(super) async fn looked(io: &Io) -> io::Result<(SyncRecord, Vec<AgentServers>)> {
    let (folder, theirs) = (io.folder.clone(), io.theirs.clone());
    off_thread(move || Ok(looked_at(SyncRecord::read(&folder)?, read(&theirs)))).await
}

pub(super) async fn recorded(io: &Io) -> io::Result<SyncRecord> {
    let folder = io.folder.clone();
    off_thread(move || SyncRecord::read(&folder)).await
}

/// Keeps the record.
pub(super) async fn keep(io: &Io, record: &SyncRecord) -> io::Result<()> {
    let (folder, record) = (io.folder.clone(), record.clone());
    off_thread(move || record.write(&folder)).await
}

/// Keeps the record with each agent's servers as last seen now, and gives it back.
pub(in crate::agents::tools) async fn keep_seen(
    io: &Io,
    record: SyncRecord,
) -> io::Result<SyncRecord> {
    let (folder, theirs) = (io.folder.clone(), io.theirs.clone());
    off_thread(move || {
        let (mut record, agents) = looked_at(record, read(&theirs));
        record.seen = seen_now(&agents, &record.seen);
        record.write(&folder).map(|()| record)
    })
    .await
}

/// The agents' servers that could be read.
pub(super) fn readable(agents: &[AgentServers]) -> impl Iterator<Item = &AgentServers> {
    agents.iter().filter(|found| found.problem.is_none())
}

/// What an agent's file has of a server, with the file's path; none where it can't be read, too.
pub(super) fn server_in<'a>(
    agents: &'a [AgentServers],
    agent: SyncedAgent,
    name: &str,
) -> Option<(&'a str, &'a ServerSpec)> {
    let found = readable(agents).find(|each| each.agent == agent)?;
    let server = found.servers.iter().find(|server| server.name == name)?;
    Some((&found.path, server))
}

pub(super) fn path_of(agents: &[AgentServers], agent: SyncedAgent) -> &str {
    let found = agents.iter().find(|each| each.agent == agent);
    found.map(|found| found.path.as_str()).unwrap_or_default()
}

/// Why an agent's file couldn't be read, so what Althar wrote there stays its own until it can.
pub(super) fn unread(agents: &[AgentServers], agent: SyncedAgent) -> Option<String> {
    let found = agents.iter().find(|each| each.agent == agent)?;
    let problem = found.problem?;
    Some(format!(
        "{}: {}: {problem}.",
        keeper_of(agent).name,
        found.file
    ))
}
