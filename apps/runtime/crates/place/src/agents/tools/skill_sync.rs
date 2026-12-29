//! One switch that keeps the person's skills the same in each of their agents (packages/runtime/src/agents/tools/
//! skillSync.ts; docs/decisions/097, "Skills: a switch of their own"). A skill is a folder with a `SKILL.md`, so there is
//! nothing to translate and no secret to carry: Althar links each skill into the other agents' folders, and the skill stays
//! where it is, so a change to it reaches every agent. It never moves or copies one, and takes out only the links it made;
//! a link of the person's own that it pointed elsewhere, as they picked, is pointed back.
//!
//! It leaves alone what isn't the person's own folder: a plugin's skills, a repository's `.claude/skills`, and Althar's own,
//! which every role gets in Althar already; none of them is in the folders it reads.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use althar_agents::json::Fields;
use althar_agents::paths::real;
use althar_agents::servers::SyncedAgent;
use althar_agents::servers::keepers::keeper_of;
use althar_agents::system::Computer;
use serde::{Deserialize, Serialize};

use super::Io;
use super::records::{self, Each, with};
use super::sync::{Way, named};

const FILE: &str = "skill-sync.json";

/// A link Althar made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillLink {
    pub agent: SyncedAgent,
    pub name: String,
    pub link: String,
    pub target: String,
    pub at: String,
    /// Where the person's own link pointed that this one is in the place of.
    #[serde(default)]
    pub before: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SkillRecord {
    pub on: bool,
    pub linked: Vec<SkillLink>,
    pub kept_out: Each<Vec<String>>,
    /// For one name with two versions: whose is linked into the others, or both kept as they are.
    pub picks: BTreeMap<String, Way>,
    /// What its last links couldn't do: said in Settings until they can.
    pub errors: Vec<String>,
    /// What another version keeps in it.
    #[serde(flatten)]
    pub other: Fields,
}

impl SkillRecord {
    pub fn read(folder: &Path) -> Self {
        records::read(folder, FILE)
    }

    fn write(&self, folder: &Path) -> io::Result<()> {
        records::write(folder, FILE, self)
    }

    pub(super) fn link(&self, agent: SyncedAgent, name: &str) -> Option<&SkillLink> {
        self.linked
            .iter()
            .find(|each| each.agent == agent && each.name == name)
    }
}

/// Each agent's own folder of the person's skills, where a link to one goes, as its keeper says.
pub fn folders(theirs: &Computer) -> Each<PathBuf> {
    Each::of(|agent| keeper_of(agent).skills.at(theirs).into())
}

/// A plain file's text: a pipe or a device in its place would hold the read up.
pub(super) fn text_of(path: &Path) -> Option<String> {
    std::fs::metadata(path).ok().filter(|at| at.is_file())?;
    let read = std::fs::read(path).ok()?;
    Some(String::from_utf8_lossy(&read).into_owned())
}

/// A skill in one agent's folder: where it really is, and what its `SKILL.md` says, to tell two versions apart.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Found {
    agent: SyncedAgent,
    name: String,
    link: bool,
    real: String,
    text: String,
}

fn is_link(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|at| at.is_symlink())
}

fn skills_in(agent: SyncedAgent, folder: &Path) -> Vec<Found> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let found = entries.filter_map(|entry| {
        let real = real(&entry.path())?;
        Some(Found {
            agent,
            name: entry.file_name().into_string().ok()?,
            link: is_link(&entry.path()),
            text: text_of(&real.join("SKILL.md"))?,
            real: real.into_os_string().into_string().ok()?,
        })
    });
    found.collect()
}

/// How a skill stands in one agent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SkillHere {
    In,
    Linked,
    #[default]
    Missing,
    Out,
    Differs,
}

/// One of two versions of a skill: whose, where it really is, and whether that is through a link of the person's own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Version {
    pub agent: SyncedAgent,
    pub real: String,
    pub link: bool,
}

/// A skill with two versions, for the person to pick between.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename = "differs")]
pub struct Differs {
    pub skill: String,
    pub versions: Vec<Version>,
}

/// A link to make.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Linking {
    pub agent: SyncedAgent,
    pub name: String,
    pub target: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SkillPlan {
    pub links: Vec<Linking>,
    /// A link of the person's own, to the version not picked, that becomes a link to the one picked.
    pub relinks: Vec<Linking>,
    pub settle: Vec<Differs>,
    pub here: Vec<(String, Each<SkillHere>)>,
}

/// Plans what the switch would link now, from each agent's folder and what the person decided.
pub fn plan(theirs: &Computer, record: &SkillRecord) -> SkillPlan {
    let folders = folders(theirs);
    let mut found: Vec<Found> = Vec::new();
    for agent in SyncedAgent::ALL {
        found.extend(skills_in(agent, &folders[agent]));
    }
    let mut plan = SkillPlan::default();
    for name in named(found.iter().map(|each| each.name.as_str())) {
        let copies: Vec<&Found> = found.iter().filter(|each| each.name == name).collect();
        let row = plan.skill(record, name, &copies);
        plan.here.push((name.to_owned(), row));
    }
    plan
}

impl SkillPlan {
    /// Plans one skill, and gives how it stands in each agent.
    fn skill(&mut self, record: &SkillRecord, name: &str, copies: &[&Found]) -> Each<SkillHere> {
        let mut versions: Vec<&Found> = Vec::new();
        for one in copies {
            let same = |other: &&Found| other.real == one.real || other.text == one.text;
            if !versions.iter().any(same) {
                versions.push(one);
            }
        }
        let out = |agent| record.kept_out[agent].iter().any(|out| out == name);
        let mut row = Each::of(|agent| {
            // An agent reads its own folder, and the others' it reads too (OpenCode both).
            let also = keeper_of(agent).skills.also_reads;
            let reads = |each: &&Found| each.agent == agent || also.contains(&each.agent);
            if copies.iter().any(reads) {
                match record.link(agent, name) {
                    Some(_) => SkillHere::Linked,
                    None => SkillHere::In,
                }
            } else if out(agent) {
                SkillHere::Out
            } else {
                SkillHere::Missing
            }
        });
        let pick = record.picks.get(name).copied();
        let Some(&(mut source)) = versions.first() else {
            return row;
        };
        if pick == Some(Way::Apart) {
            return row;
        }
        if versions.len() > 1 {
            let picked = pick.and_then(Way::of);
            let picked = picked.and_then(|agent| versions.iter().find(|each| each.agent == agent));
            let Some(&picked) = picked else {
                for each in &versions {
                    row[each.agent] = SkillHere::Differs;
                }
                let versions = versions.iter().map(|each| Version {
                    agent: each.agent,
                    real: each.real.clone(),
                    link: each.link,
                });
                self.settle.push(Differs {
                    skill: name.to_owned(),
                    versions: versions.collect(),
                });
                return row;
            };
            source = picked;
            // Only a link of the person's own can point elsewhere: a folder of theirs is never moved.
            for other in copies {
                if other.real != picked.real && other.link && !out(other.agent) {
                    self.relinks.push(Linking {
                        agent: other.agent,
                        name: name.to_owned(),
                        target: picked.real.clone(),
                    });
                }
            }
        }
        for agent in SyncedAgent::ALL {
            if row[agent] == SkillHere::Missing {
                self.links.push(Linking {
                    agent,
                    name: name.to_owned(),
                    target: source.real.clone(),
                });
            }
        }
        row
    }
}

#[cfg(windows)]
fn make_link(target: &str, link: &Path) -> io::Result<()> {
    std::os::windows::fs::symlink_dir(target, link)
}

#[cfg(not(windows))]
fn make_link(target: &str, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

/// A link to a folder is taken out as a folder is on Windows, which never goes into it.
fn take_out(link: &Path) -> io::Result<()> {
    if cfg!(windows) {
        std::fs::remove_dir(link)
    } else {
        std::fs::remove_file(link)
    }
}

/// Where a link points, as it says.
fn points_at(link: &Path) -> Option<String> {
    let to = std::fs::read_link(link).ok()?;
    to.into_os_string().into_string().ok()
}

/// Points a link elsewhere: where that fails, it is as it was.
fn point(link: &Path, was: Option<&str>, target: &str) -> io::Result<()> {
    if was.is_some() || is_link(link) {
        take_out(link)?;
    }
    make_link(target, link).inspect_err(|_| {
        if let Some(was) = was {
            // Said by the failure itself: nothing more can be done here.
            let _ = make_link(was, link);
        }
    })
}

/// Makes one link, and what is kept of it; none where something of the person's is in its place.
fn linked(
    record: &SkillRecord,
    folder: &Path,
    one: Linking,
    now: &str,
) -> io::Result<Option<SkillLink>> {
    let link = folder.join(&one.name);
    std::fs::create_dir_all(folder)?;
    let was = points_at(&link);
    if !is_link(&link) && link.exists() {
        return Ok(None);
    }
    let mine = record.link(one.agent, &one.name);
    let before = match mine {
        Some(mine) => mine.before.clone(),
        None => was.clone(),
    };
    point(&link, was.as_deref(), &one.target)?;
    Ok(Some(SkillLink {
        agent: one.agent,
        name: one.name,
        link: link.to_string_lossy().into_owned(),
        target: one.target,
        at: now.to_owned(),
        before,
    }))
}

/// Makes what the plan says, while the switch is on: each link in the agent's own folder; nothing else is touched. Each of
/// these is done off the threads that answer.
pub fn reconcile(io: &Io) -> io::Result<()> {
    let mut record = SkillRecord::read(&io.folder);
    // A link Althar made that the person took out: kept out there.
    let (there, gone) =
        (record.linked.into_iter()).partition(|each| is_link(Path::new(&each.link)));
    record.linked = there;
    for SkillLink { agent, name, .. } in &gone as &Vec<SkillLink> {
        with(&mut record.kept_out[*agent], name);
    }
    if !record.on {
        return record.write(&io.folder);
    }
    let plan = plan(&io.theirs, &record);
    let folders = folders(&io.theirs);
    record.errors = Vec::new();
    // Nothing is linked where what is linked couldn't be kept.
    record.write(&io.folder)?;
    for one in plan.relinks.into_iter().chain(plan.links) {
        let folder = &folders[one.agent];
        match linked(&record, folder, one, &io.now) {
            Ok(Some(link)) => {
                record
                    .linked
                    .retain(|each| !(each.agent == link.agent && each.name == link.name));
                record.linked.push(link);
                record.write(&io.folder)?;
            }
            Ok(None) => {}
            Err(error) => record.errors.push(error.to_string()),
        }
    }
    record.write(&io.folder)
}

/// Takes one link out, where it is still the one Althar made, and points one of the person's own back.
fn unlink(each: &SkillLink) {
    let link = Path::new(&each.link);
    let was = points_at(link).filter(|to| *to == each.target);
    let Some(was) = was.filter(|_| is_link(link)) else {
        return;
    };
    let done = match &each.before {
        Some(before) => point(link, Some(&was), before),
        None => take_out(link),
    };
    if let Err(error) = done {
        tracing::warn!(%error, "A link Althar made to a skill couldn't be taken out");
    }
}

pub fn turn_on(io: &Io) -> io::Result<()> {
    let mut record = SkillRecord::read(&io.folder);
    record.on = true;
    record.write(&io.folder)?;
    reconcile(io)
}

/// Off: the links stay, the person's now, or come out; the skills themselves never move.
pub fn turn_off(io: &Io, takes_back: bool) -> io::Result<()> {
    let mut record = SkillRecord::read(&io.folder);
    let linked = std::mem::take(&mut record.linked);
    if takes_back {
        linked.iter().for_each(unlink);
    }
    record.on = false;
    record.write(&io.folder)
}

pub fn keep_out(io: &Io, agent: SyncedAgent, name: &str) -> io::Result<()> {
    let mut record = SkillRecord::read(&io.folder);
    if let Some(mine) = record.link(agent, name) {
        unlink(mine);
    }
    record
        .linked
        .retain(|each| !(each.agent == agent && each.name == name));
    with(&mut record.kept_out[agent], name);
    record.write(&io.folder)
}

pub fn put_back(io: &Io, agent: SyncedAgent, name: &str) -> io::Result<()> {
    let mut record = SkillRecord::read(&io.folder);
    record.kept_out[agent].retain(|each| each != name);
    record.write(&io.folder)?;
    reconcile(io)
}

pub fn pick(io: &Io, name: &str, way: Way) -> io::Result<()> {
    let mut record = SkillRecord::read(&io.folder);
    record.picks.insert(name.to_owned(), way);
    record.write(&io.folder)?;
    reconcile(io)
}
