//! The writes that could lose something of the person's, had Althar stopped part-way through one: each is kept in the record
//! before it begins, with what stood there, and struck once it is over. One found there still is finished or given back at
//! the next look, and what Althar had taken out is never taken for something the person took out.

use std::io;

use althar_agents::servers::keepers::{Keeps, keeper_of};
use althar_agents::servers::{AgentServers, ServerSpec, SyncedAgent, as_written};

use super::looking::{keep, looked, path_of, server_in, unread};
use super::writes::{Write, back_up, copied, write};
use super::{Added, Before, Began, Replaced, SyncRecord};
use crate::agents::off_thread;
use crate::agents::tools::Io;
use crate::agents::tools::records::with;

/// Why one of the person's wasn't given back whole.
enum NotBack {
    /// Nothing of it stands there: tried again at the next look.
    Nothing(String),
    /// As much of it as the agent's own command takes does, and where the rest is, is said.
    Part(String),
}

/// What is said where one of the person's own can't be written back whole: where the copy is that has it.
fn has_a_copy(agent: SyncedAgent, before: &Before) -> String {
    format!(
        "{}: Althar can’t write your own {} back as it was. It is in the copy it kept of your settings, {}.",
        keeper_of(agent).name,
        before.spec.name,
        before.copy
    )
}

/// What is said where the person took out what was written over one of their own: where their own is.
pub(super) fn taken_over(Replaced { agent, before }: &Replaced) -> String {
    format!(
        "{}: {}, which you took out, was written over your own as you picked. Your own is in the copy Althar kept of your settings, {}.",
        keeper_of(*agent).name,
        before.spec.name,
        before.copy
    )
}

/// Puts one of the person's back where nothing stands: whole, or as much as the agent's command takes.
async fn restored(io: &Io, agent: SyncedAgent, path: &str, before: &Before) -> Result<(), NotBack> {
    let lost = has_a_copy(agent, before);
    let what = match &before.entry {
        Some(entry) => Write::Entry(&before.spec.name, entry),
        None if keeper_of(agent).cant(&before.spec).is_some() => return Err(NotBack::Part(lost)),
        None => Write::Server(&before.spec),
    };
    let back = write(io, agent, path, what).await;
    back.map_err(|why| NotBack::Nothing(format!("{} {lost}", why.said(agent))))?;
    match before.entry {
        Some(_) => Ok(()),
        None => Err(NotBack::Part(lost)),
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

impl SyncRecord {
    /// A write is over, whatever came of it.
    fn over(&mut self, agent: SyncedAgent, name: &str) {
        self.began.retain(|each| !each.is(agent, name));
    }

    /// Whether Althar itself has taken a server out of an agent, and not given it back yet.
    pub(super) fn under_way(&self, agent: SyncedAgent, name: &str) -> bool {
        self.began.iter().any(|each| each.is(agent, name))
    }
}

/// Writes a server into an agent, over another way of it where `instead` is the one there, and keeps that it did. In a file
/// edited in place that is one write; through the agent's command the old one goes first, and is put back where the new one
/// can't be written. The record is kept before it begins, and is the caller's to keep once it is over.
pub(super) async fn written(
    io: &Io,
    record: &mut SyncRecord,
    agent: SyncedAgent,
    path: &str,
    (spec, instead): (ServerSpec, Option<ServerSpec>),
) -> io::Result<Result<(), String>> {
    if let Err(why) = back_up(io, record, agent, path).await {
        return Ok(Err(why));
    }
    let mine = record.added.iter().find(|each| each.is(agent, &spec.name));
    let was = mine.cloned();
    let before = match (&was, &instead) {
        (Some(mine), _) => mine.before.clone(),
        (None, Some(instead)) => match kept_before(io, agent, path, instead).await {
            Ok(before) => Some(before),
            Err(why) => return Ok(Err(why)),
        },
        (None, None) => {
            let mut replaced = record.replaced.iter();
            let its = |each: &&Replaced| each.agent == agent && each.before.spec.name == spec.name;
            replaced.find(its).map(|each| each.before.clone())
        }
    };
    record.began.push(Began {
        agent,
        spec: spec.clone(),
        at: io.now.to_string(),
        before: before.clone(),
        was: was.clone(),
    });
    keep(io, record).await?;
    let first = instead.is_some() && matches!(keeper_of(agent).keeps, Keeps::Command { .. });
    if first && let Err(why) = write(io, agent, path, Write::Out(&spec.name)).await {
        record.over(agent, &spec.name);
        return Ok(Err(why.said(agent)));
    }
    if let Err(why) = write(io, agent, path, Write::Server(&spec)).await {
        let why = why.said(agent);
        // What was there is put back, Althar's own or the person's.
        let back = match (&was, &before) {
            _ if !first => Ok(()),
            (Some(was), _) => {
                let back = write(io, agent, path, Write::Server(&was.spec)).await;
                back.map_err(|why| NotBack::Nothing(why.said(agent)))
            }
            (None, Some(before)) => restored(io, agent, path, before).await,
            (None, None) => Ok(()),
        };
        return Ok(Err(match back {
            Err(NotBack::Nothing(more)) => format!("{why} {more}"),
            back => {
                record.over(agent, &spec.name);
                match back {
                    Err(NotBack::Part(more)) => format!("{why} {more}"),
                    _ => why,
                }
            }
        }));
    }
    record.over(agent, &spec.name);
    record.added.retain(|each| !each.is(agent, &spec.name));
    with(&mut record.seen[agent], &spec.name);
    let its = |each: &Replaced| each.agent == agent && each.before.spec.name == spec.name;
    record.replaced.retain(|each| !its(each));
    record.added.push(Added {
        agent,
        spec,
        at: io.now.to_string(),
        before,
    });
    Ok(Ok(()))
}

/// Takes what Althar wrote back out of an agent, and gives back what it was written over. One that can't be given back stays
/// as Althar wrote it, and where the person's is, is said. The record is the caller's to keep once it is over.
async fn took_back(
    io: &Io,
    record: &mut SyncRecord,
    added: &Added,
    path: &str,
) -> io::Result<Result<(), String>> {
    let (agent, name) = (added.agent, &added.spec.name);
    let Some(before) = &added.before else {
        let out = write(io, agent, path, Write::Out(name)).await;
        return Ok(out.map_err(|why| why.said(agent)).map(|()| {
            record.added.retain(|each| each != added);
            record.seen[agent].retain(|each| each != name);
        }));
    };
    let Some(entry) = &before.entry else {
        return Ok(Err(has_a_copy(agent, before)));
    };
    record.began.push(Began {
        agent,
        spec: added.spec.clone(),
        at: io.now.to_string(),
        before: Some(before.clone()),
        was: None,
    });
    keep(io, record).await?;
    // In a file edited in place it is written over in one.
    let first = matches!(keeper_of(agent).keeps, Keeps::Command { .. });
    if first && let Err(why) = write(io, agent, path, Write::Out(name)).await {
        record.over(agent, name);
        return Ok(Err(why.said(agent)));
    }
    let Err(why) = write(io, agent, path, Write::Entry(name, entry)).await else {
        record.over(agent, name);
        record.added.retain(|each| each != added);
        return Ok(Ok(()));
    };
    let why = why.said(agent);
    if !first
        || write(io, agent, path, Write::Server(&added.spec))
            .await
            .is_ok()
    {
        record.over(agent, name);
        return Ok(Err(why));
    }
    Ok(Err(format!("{why} {}", has_a_copy(agent, before))))
}

/// Takes one Althar wrote back where it is still as it wrote it. One changed since, or gone, is the person's now and left as
/// it is, with what it was written over said where it is gone; one in a file that can't be read stays Althar's.
pub(super) async fn gone_back(
    io: &Io,
    record: &mut SyncRecord,
    agents: &[AgentServers],
    each: &Added,
) -> io::Result<Result<(), String>> {
    let (agent, name) = (each.agent, &each.spec.name);
    if let Some(problem) = unread(agents, agent) {
        return Ok(Err(problem));
    }
    let now = server_in(agents, agent, name);
    if let Some((path, _)) = now.filter(|(_, now)| as_written(now, &each.spec)) {
        return took_back(io, record, each, path).await;
    }
    // Taken out by Althar itself, and not given back yet: said as that was tried.
    if record.under_way(agent, name) {
        return Ok(Ok(()));
    }
    record.added.retain(|one| one != each);
    Ok(match each.before.clone().filter(|_| now.is_none()) {
        Some(before) => Err(taken_over(&Replaced { agent, before })),
        None => Ok(()),
    })
}

/// The record and the agents' servers, once what a stop left part-way is over: what was written is Althar's; and where it
/// had taken a server out and written nothing in its place, that one is given back. With what still couldn't be.
pub(in crate::agents::tools) async fn settled(
    io: &Io,
) -> io::Result<(SyncRecord, Vec<AgentServers>, Vec<String>)> {
    let (mut record, agents) = looked(io).await?;
    let mut errors = Vec::new();
    if record.began.is_empty() {
        return Ok((record, agents, errors));
    }
    for each in record.began.clone() {
        let (agent, name) = (each.agent, each.spec.name.clone());
        if unread(&agents, agent).is_some() {
            continue;
        }
        let its = match server_in(&agents, agent, &name) {
            Some((_, now)) if as_written(now, &each.spec) => Some(Added {
                agent,
                spec: each.spec,
                at: each.at,
                before: each.before,
            }),
            Some((_, now)) => each.was.filter(|was| as_written(now, &was.spec)),
            None => {
                let path = path_of(&agents, agent);
                let back = match (&each.was, &each.before) {
                    (Some(was), _) => {
                        let back = write(io, agent, path, Write::Server(&was.spec)).await;
                        back.map_err(|why| NotBack::Nothing(why.said(agent)))
                    }
                    (None, Some(before)) => restored(io, agent, path, before).await,
                    (None, None) => Ok(()),
                };
                match back {
                    Err(NotBack::Nothing(why)) => {
                        errors.push(why);
                        continue;
                    }
                    Err(NotBack::Part(why)) => errors.push(why),
                    Ok(()) => {}
                }
                each.was
            }
        };
        record.over(agent, &name);
        record.added.retain(|one| !one.is(agent, &name));
        record.added.extend(its);
        // Seen there: what Althar gives back is none the person added.
        with(&mut record.seen[agent], &name);
    }
    keep(io, &record).await?;
    let (record, agents) = looked(io).await?;
    Ok((record, agents, errors))
}
