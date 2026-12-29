//! What Settings shows of the person's servers and skills (packages/runtime/src/agents/tools/agentTools.ts, `agentTools`):
//! each server found in Claude Code's, Codex's or OpenCode's settings, whichever found it, with the roles that get it, for
//! every project or one; each skill; and how the two switches that keep their agents the same stand.

use std::path::Path;

use althar_agents::json::Fields;
use althar_agents::paths::real;
use althar_agents::servers::keepers::{HeardStatus, ServerCant, keeper_of};
use althar_agents::servers::{ServerSpec, SyncedAgent};
use althar_agents::system::Computer;
use althar_rt_store::ActError;
use althar_wire::generated::{
    self as wire, AgentToolsPlace, SetupPart, SetupPartKind, SyncSettle, SyncSettleCant,
    SyncSettleCantWhy, SyncSettleDiffers, SyncSettleDiffersWay, SyncSettleSignIn,
    SyncSettleUnreadable, SyncSince, SyncSinceKind, SyncTarget, SyncView, ToolFailure, ToolHere,
    ToolRow, ToolRowSignIn, ToolRowWay, ToolSourceFrom,
};

use super::AgentTools;
use super::found::{SkillFound, from_agent, here, no_sign_in, source};
use super::health::{self, Health, sign_in_of};
use super::lines::mask;
use super::records::Each;
use super::repositories::{self, Kept};
use super::setup::{self, Part};
use super::skill_sync::{self, SkillRecord};
use super::sync::{self, Cant, Here, Settle, SinceKind};
use crate::agents::off_thread;
use crate::tool_roles::{self, EVERY};

/// An agent, as the wire names it.
pub(super) fn wire_of(agent: SyncedAgent) -> wire::SyncedAgent {
    match agent {
        SyncedAgent::Claude => wire::SyncedAgent::Claude,
        SyncedAgent::Codex => wire::SyncedAgent::Codex,
        SyncedAgent::OpenCode => wire::SyncedAgent::Opencode,
    }
}

fn server_here(here: Here) -> ToolHere {
    match here {
        Here::In => ToolHere::In,
        Here::Added => ToolHere::Added,
        Here::Missing => ToolHere::Missing,
        Here::Out => ToolHere::Out,
        Here::Differs => ToolHere::Differs,
        Here::Cant => ToolHere::Cant,
    }
}

fn settle_of(settle: Settle) -> SyncSettle {
    match settle {
        Settle::Unreadable {
            agent,
            file,
            problem,
        } => SyncSettle::Unreadable(SyncSettleUnreadable {
            agent: wire_of(agent),
            file,
            kind: Default::default(),
            problem: problem.to_owned(),
            extra: Fields::default(),
        }),
        Settle::Differs { server, ways } => {
            differs(server, ways.into_iter().map(|way| (way.agent, way.runs)))
        }
        Settle::Cant { server, agent, why } => SyncSettle::Cant(SyncSettleCant {
            agent: wire_of(agent),
            kind: Default::default(),
            name: server,
            why: match why {
                Cant::Secret => SyncSettleCantWhy::Secret,
                Cant::Agent(ServerCant::Sse) => SyncSettleCantWhy::Sse,
                Cant::Agent(ServerCant::Headers) => SyncSettleCantWhy::Headers,
                Cant::Agent(ServerCant::Reference) => SyncSettleCantWhy::Reference,
            },
            extra: Fields::default(),
        }),
        Settle::SignIn { server, agents } => SyncSettle::SignIn(SyncSettleSignIn {
            agents: agents.into_iter().map(wire_of).collect(),
            kind: Default::default(),
            name: server,
            extra: Fields::default(),
        }),
    }
}

fn differs(name: String, ways: impl Iterator<Item = (SyncedAgent, String)>) -> SyncSettle {
    let ways = ways.map(|(agent, runs)| SyncSettleDiffersWay {
        agent: wire_of(agent),
        runs,
        extra: Fields::default(),
    });
    SyncSettle::Differs(SyncSettleDiffers {
        kind: Default::default(),
        name,
        ways: ways.collect(),
        extra: Fields::default(),
    })
}

fn target(agent: SyncedAgent, at: &str, adds: Vec<String>, out: &[String]) -> SyncTarget {
    SyncTarget {
        agent: wire_of(agent),
        r#where: at.to_owned(),
        adds,
        out: out.to_vec(),
        extra: Fields::default(),
    }
}

/// The latest failed start among the agents that run a server, in their words.
fn failed_of(health: &Health, name: &str, agents: &[SyncedAgent]) -> Option<ToolFailure> {
    let mut latest: Option<ToolFailure> = None;
    for agent in agents {
        let entry = health.of(name, *agent);
        let Some(entry) = entry.filter(|entry| entry.heard.status == HeardStatus::Failed) else {
            continue;
        };
        if latest.as_ref().is_none_or(|latest| entry.at > latest.at) {
            let why = entry.heard.why.as_deref().unwrap_or("It didn’t start.");
            latest = Some(ToolFailure {
                agent: Some(wire_of(*agent)),
                why: why.to_owned(),
                at: entry.at.clone(),
                loads: None,
                extra: Fields::default(),
            });
        }
    }
    latest
}

fn way_of(spec: Option<&ServerSpec>) -> ToolRowWay {
    match spec.and_then(|spec| spec.url.as_ref()) {
        Some(_) => ToolRowWay::Address,
        None => ToolRowWay::Command,
    }
}

/// The person's own servers, one row each, and how their sync stands.
fn servers(
    theirs: &Computer,
    folder: &Path,
    kept: &Kept,
    project_id: Option<&str>,
    health: &Health,
) -> (Vec<ToolRow>, SyncView, Vec<AgentToolsPlace>) {
    let (record, plan) = sync::state(theirs, folder);
    let row = |(name, row): &(String, Each<Here>)| {
        let found = plan.agents.iter().filter_map(|agent| {
            let spec = agent.servers.iter().find(|server| server.name == *name)?;
            Some((agent.agent, spec))
        });
        let found: Vec<(SyncedAgent, &ServerSpec)> = found.collect();
        let spec_in = |agent| {
            found
                .iter()
                .find(|(of, _)| *of == agent)
                .map(|(_, spec)| *spec)
        };
        let sign_in = |agent| sign_in_of(health, spec_in(agent), agent);
        let sources = found.iter();
        let sources = sources.map(|(agent, _)| source(from_agent(*agent), keeper_of(*agent).file));
        let agents: Vec<SyncedAgent> = found.iter().map(|(agent, _)| *agent).collect();
        let first = found.first().map(|(_, spec)| *spec);
        ToolRow {
            name: name.clone(),
            about: first.map(|spec| mask(spec).runs()).unwrap_or_default(),
            sources: sources.collect(),
            roles: kept.roles.of("server", name, project_id, EVERY),
            here: here(Each::of(|agent| Some(server_here(row[agent])))),
            off_in: kept.roles.off_in("server", name),
            repository: None,
            way: way_of(first),
            sign_in: ToolRowSignIn {
                claude: sign_in(SyncedAgent::Claude),
                codex: sign_in(SyncedAgent::Codex),
                opencode: sign_in(SyncedAgent::OpenCode),
                extra: Fields::default(),
            },
            failed: failed_of(health, name, &agents),
            home: None,
            from: None,
            extra: Fields::default(),
        }
    };
    let rows = plan.here.iter().map(row).collect();
    let file_of = |agent| {
        let found = plan.agents.iter().find(|each| each.agent == agent);
        found.map_or(keeper_of(agent).file, |found| &found.file)
    };
    let adds = |agent| {
        let named = |of: SyncedAgent, spec: &ServerSpec| (of == agent).then(|| spec.name.clone());
        if record.on {
            let added = record.added.iter();
            added
                .filter_map(|each| named(each.agent, &each.spec))
                .collect()
        } else {
            let adds = plan.adds.iter();
            adds.filter_map(|each| named(each.agent, &each.spec))
                .collect()
        }
    };
    let target = |agent| target(agent, file_of(agent), adds(agent), &record.kept_out[agent]);
    let targets = SyncedAgent::ALL.map(target).into();
    let place = |agent| AgentToolsPlace {
        agent: wire_of(agent),
        file: file_of(agent).to_owned(),
        folder: keeper_of(agent).skills.named.to_owned(),
        extra: Fields::default(),
    };
    let places = SyncedAgent::ALL.map(place).into();
    let since = record.since.into_iter().map(|each| SyncSince {
        id: each.id,
        at: each.at,
        name: each.server,
        kind: match each.kind {
            SinceKind::Copied => SyncSinceKind::Copied,
            SinceKind::TookOut => SyncSinceKind::TookOut,
        },
        from: wire_of(each.from),
        to: each.to.into_iter().map(wire_of).collect(),
        undone: each.undone,
        extra: Fields::default(),
    });
    let view = SyncView {
        on: record.on,
        since: since.collect(),
        targets,
        errors: record.errors,
        settle: plan.settle.into_iter().map(settle_of).collect(),
        extra: Fields::default(),
    };
    (rows, view, places)
}

/// Each project's repositories' own servers: in no role until the person turns them on, there only.
fn repositories_servers(kept: &Kept, project_id: Option<&str>) -> Vec<ToolRow> {
    let rows = kept.projects.iter().flat_map(|(project, roots)| {
        let servers = repositories::servers(roots).into_iter();
        servers.map(move |spec| {
            let key = tool_roles::key(&spec.name, Some(project));
            ToolRow {
                about: mask(&spec).runs(),
                sources: vec![source(ToolSourceFrom::Repository, ".mcp.json")],
                roles: kept.roles.of("server", &key, project_id, &[]),
                // Sync never carries a repository's own: it is in none of the person's agents' files.
                here: here(Each::default()),
                off_in: Vec::new(),
                repository: Some(project.clone()),
                way: way_of(Some(&spec)),
                sign_in: no_sign_in(),
                failed: None,
                home: None,
                from: None,
                name: spec.name,
                extra: Fields::default(),
            }
        })
    });
    rows.collect()
}

/// How the skills' sync stands.
fn skill_view(theirs: &Computer, folder: &Path) -> SyncView {
    let record = SkillRecord::read(folder);
    let plan = skill_sync::plan(theirs, &record);
    let settle = plan.settle.into_iter().map(|each| {
        let versions = each.versions.into_iter();
        let ways = versions.map(|one| (one.agent, one.real.replacen(&theirs.home, "~", 1)));
        differs(each.skill, ways)
    });
    let adds = |agent| -> Vec<String> {
        if record.on {
            let linked = record.linked.iter().filter(|each| each.agent == agent);
            linked.map(|each| each.name.clone()).collect()
        } else {
            let links = plan.links.iter().filter(|each| each.agent == agent);
            links.map(|each| each.name.clone()).collect()
        }
    };
    // An agent that reads the others' folders too is never linked into: its skills come through theirs.
    let linked_into = SyncedAgent::ALL.into_iter();
    let linked_into = linked_into.filter(|agent| keeper_of(*agent).skills.also_reads.is_empty());
    let targets = linked_into.map(|agent| {
        let named = keeper_of(agent).skills.named;
        target(agent, named, adds(agent), &record.kept_out[agent])
    });
    SyncView {
        on: record.on,
        settle: settle.collect(),
        since: Vec::new(),
        targets: targets.collect(),
        errors: record.errors.clone(),
        extra: Fields::default(),
    }
}

/// Puts why an agent doesn't load it on each of the person's own skill tiles, and gives which of the parts no tile shows.
/// A tile is of the one file it shows (its `home`, in an agent's own folder): a failure of another file of the same name, a
/// copy in Codex's home or one under a tile of Althar's store, keeps its own row in the rest of the setup, as does a second
/// failure of the file beside the one its tile shows.
fn mark_failures(theirs: &Computer, rows: &mut [ToolRow], parts: &[Part]) -> Vec<bool> {
    let real_of = |path: &Path| real(path).unwrap_or_else(|| path.to_owned());
    let failing = parts.iter().enumerate();
    let failing = failing.filter(|(_, part)| part.kind == SetupPartKind::Skill);
    let failing = failing.map(|(at, part)| (at, part, real_of(Path::new(&part.file))));
    let failing: Vec<_> = failing.collect();
    let mut listed = vec![true; parts.len()];
    if failing.is_empty() {
        return listed;
    }
    let folders = skill_sync::folders(theirs);
    for row in rows.iter_mut().filter(|row| row.repository.is_none()) {
        let mut agents = SyncedAgent::ALL.into_iter();
        let own = |agent: &SyncedAgent| {
            let own = format!("{}/{}", keeper_of(*agent).skills.named, row.name);
            row.home.as_deref() == Some(&*own)
        };
        let Some(agent) = agents.find(own) else {
            continue;
        };
        let file = real_of(&folders[agent].join(&row.name).join("SKILL.md"));
        let its: Vec<_> = failing.iter().filter(|(_, _, of)| *of == file).collect();
        // One that leaves it out first, then one that loads it without what its frontmatter sets.
        let shown = its.iter().find(|(_, part, _)| !part.loads).or(its.first());
        let Some((at, part, _)) = shown else {
            continue;
        };
        if let Some(listed) = listed.get_mut(*at) {
            *listed = false;
        }
        row.failed = Some(ToolFailure {
            agent: part.by.map(wire_of),
            why: part.why.clone(),
            at: part.at.clone(),
            loads: part.loads.then_some(true),
            extra: Fields::default(),
        });
    }
    listed
}

/// What Settings shows, from what is kept and the person's own files: never on a thread that answers.
fn shown(
    theirs: &Computer,
    folder: &Path,
    kept: &Kept,
    project_id: Option<&str>,
    skills: Vec<SkillFound>,
) -> wire::AgentTools {
    let health = health::read(folder);
    let (mut rows, server_sync, places) = servers(theirs, folder, kept, project_id, &health);
    rows.extend(repositories_servers(kept, project_id));
    // What the last setup check found, as it kept it: nothing is walked or parsed here.
    let parts = setup::read(folder).parts.unwrap_or_default();
    let mut skills: Vec<ToolRow> = skills.into_iter().map(|one| one.row).collect();
    let listed = mark_failures(theirs, &mut skills, &parts);
    // A skill's is on its own tile, where the person looks for it; one of a file no tile is of is listed with the rest.
    let rest = parts.into_iter().zip(listed).filter(|(_, listed)| *listed);
    let setup = rest.map(|(part, _)| SetupPart {
        agent: wire_of(part.agent),
        by: part.by.map(wire_of),
        kind: part.kind,
        loads: part.loads,
        name: part.name,
        r#where: part.r#where,
        why: part.why,
        extra: Fields::default(),
    });
    wire::AgentTools {
        enabled: true,
        servers: rows,
        skills,
        server_sync,
        skill_sync: skill_view(theirs, folder),
        places,
        checked_at: health.checked_at,
        setup: Some(setup.collect()),
        extra: Fields::default(),
    }
}

impl AgentTools {
    /// What Settings shows: the person's servers and skills, with the roles each gets here, and how sync stands. While a
    /// switch is on, what the person changed in their agents since is brought in step first.
    pub async fn shown(&self, project_id: Option<&str>) -> Result<wire::AgentTools, ActError> {
        self.refresh().await;
        let (kept, skills) = self.found(project_id).await?;
        let (theirs, folder) = (self.theirs().clone(), self.folder().clone());
        let project_id = project_id.map(str::to_owned);
        let shown =
            off_thread(move || shown(&theirs, &folder, &kept, project_id.as_deref(), skills));
        Ok(shown.await)
    }
}
