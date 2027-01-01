//! What each section holds now, as its screen shows it (each section's `read`, packages/runtime/src/coordinator/tools/
//! settingsTools.ts). What the store doesn't have, as what git, the disk or an agent says, is looked at first ([`Ready`]), so
//! a section can be read again and again within the one transaction that changes it.

use althar_domain::ChangeTarget;
use althar_kit::machine::size::Size;
use althar_record::fields;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_place::agents::models::offered::AgentModels;
use althar_rt_place::agents::models::preferences::{agents_off, blocked_models, default_efforts};
use althar_rt_place::instructions;
use althar_rt_place::policy::permissions::Reach;
use althar_rt_place::policy::revisions::latest;
use althar_rt_place::policy::rules::{Edits, NamedCommand, ProjectRules, kind_word};
use althar_rt_place::projects::repositories::ProjectRepository;
use althar_rt_place::projects::setup::recorded_of;
use althar_rt_place::settings::{new_project_defaults, plans_and_reviews, switches};
use althar_rt_read::project::tracker;
use althar_rt_store::notes::notes_of;
use althar_rt_store::reads::{ReadError, first};
use althar_rt_workflow::folders::wait_kept;
use althar_rt_workflow::places;
use althar_rules::context::{Decision, Match, Mode, RuleId};
use althar_rules::reach::with_edits;
use althar_wire::generated::WorkspaceWorker;

use super::words::Names;
use crate::canvases;

/// A skill of Althar's store: whether it is on, and its version, which a record of turning it names.
#[derive(Clone, Debug)]
pub struct Skill {
    pub id: String,
    pub on: bool,
    pub tree_hash: String,
}

/// What a section's reads need that the store doesn't have, as it was a moment before.
#[derive(Clone, Debug, Default)]
pub struct Ready {
    /// The project's repositories, with what git says of each.
    pub repositories: Vec<ProjectRepository>,
    /// What leads' sandboxes let through as worked out from the project here, before the person's edits.
    pub reach: Reach,
    /// The agents there are, by id and name, with the models each offers.
    pub agents: Vec<(String, AgentModels)>,
    /// The accounts there are, by their ids, of each agent a change to which of them work runs on names.
    pub accounts: Vec<(String, Vec<String>)>,
    /// None where skills are off in this Althar.
    pub skills: Option<Vec<Skill>>,
    /// The person's own servers in words, and whether their agents are kept the same.
    pub servers: (Vec<String>, bool),
    pub connections: Vec<String>,
    /// The workspace's workers, by what each is doing in words: none where it takes none.
    pub workers: Option<Vec<String>>,
    /// Every worker it enrolled, connected or not, by its id.
    pub enrolled: Vec<String>,
    /// This computer, which says how many agents work at once where the person doesn't.
    pub machine: Option<Size>,
}

/// The agents by their names on screen, and their models by theirs.
impl Names for Ready {
    fn agent(&self, agent_id: &str) -> String {
        let found = self.agents.iter().find(|(_, one)| one.agent_id == agent_id);
        found.map_or(agent_id, |(name, _)| name).to_owned()
    }

    fn model(&self, agent_id: &str, model: &str) -> String {
        let of = self.agents.iter().find(|(_, one)| one.agent_id == agent_id);
        let offered = of.and_then(|(_, of)| of.models.iter().find(|one| one.id == model));
        offered.map_or(model, |one| &one.name).to_owned()
    }

    fn accounts(&self, agent_id: &str) -> &[String] {
        let found = self.accounts.iter().find(|(id, _)| id == agent_id);
        found.map_or(&[], |(_, there)| there)
    }
}

impl Ready {
    /// How many agents work at once here where the person set no number.
    pub fn at_once(&self, connection: &Connection) -> Result<i64, ReadError> {
        match self.machine {
            Some(machine) => Ok(places::at_once(connection, machine)?.machine.count),
            None => Ok(0),
        }
    }
}

/// A section's settings now, each by its key, with what else it shows.
pub fn read(
    section: &str,
    connection: &Connection,
    ready: &Ready,
    project_id: &str,
) -> Result<Json, ReadError> {
    match section {
        "project/general" => general(connection, project_id),
        "project/code" => code(connection, ready, project_id),
        "project/tasks" => tasks(connection, ready, project_id),
        "project/rules" => rules(connection, ready, project_id),
        "project/running" => running(connection, ready),
        "project/instructions" => {
            let sets = instructions::sets(connection, project_id)?;
            Ok(fields! { "instructions" => sets.project })
        }
        "project/notes" => {
            let notes = notes_of(connection, project_id)?.into_iter();
            Ok(fields! { "notes" => notes.map(|note| note.body).collect::<Vec<_>>() })
        }
        "althar/agents" => agents(connection, ready),
        "althar/mcp-servers" => {
            let (servers, same) = ready.servers.clone();
            Ok(fields! { "servers" => servers, "keepTheSame" => same })
        }
        "althar/skills" => {
            let skills = ready.skills.iter().flatten();
            let on = skills.map(|skill| (skill.id.clone(), Json::Bool(skill.on)));
            Ok(fields! { "skills" => Json::Fields(on.collect()) })
        }
        "althar/instructions" => {
            let sets = instructions::sets(connection, project_id)?;
            Ok(fields! { "instructions" => sets.everywhere })
        }
        "althar/code-hosts" => Ok(fields! { "connections" => ready.connections.clone() }),
        "althar/computers" => computers(connection, ready),
        "althar/this-mac" => {
            let own = match ready.machine {
                Some(machine) => places::at_once(connection, machine)?.own,
                None => None,
            };
            Ok(fields! {
                "agentsAtOnce" => own,
                "folderWait" => wait_kept(connection)?.as_str(),
                "automationsPaused" => switches(connection)?.automations_paused,
            })
        }
        "althar/tasks" => every_task(connection),
        "althar/pull-requests" => pull_requests(connection),
        _ => Ok(Json::Fields(Vec::new())),
    }
}

/// Every worker the workspace enrolled, connected or not, with its own number as kept, or null at its default: what a change takes,
/// so its Undo puts back what it was, across a worker going offline and back too.
fn computers(connection: &Connection, ready: &Ready) -> Result<Json, ReadError> {
    let mut at_once = Vec::new();
    for worker_id in &ready.enrolled {
        at_once.push((
            worker_id.clone(),
            places::worker_own(connection, worker_id)?.into(),
        ));
    }
    Ok(fields! {
        "workersAtOnce" => Json::Fields(at_once),
        "workers" => match &ready.workers {
            Some(workers) => Json::from(workers.clone()),
            None => "This workspace takes no workers.".into(),
        },
    })
}

/// A worker as an agent reads it: what it is doing, and the projects it may work on.
pub fn worker_said(worker: &WorkspaceWorker) -> String {
    let only = worker.task.as_ref().map(std::slice::from_ref);
    let tasks = (worker.tasks.as_deref()).unwrap_or(only.unwrap_or_default());
    let state = match (worker.connected, tasks.is_empty(), worker.busy) {
        (false, ..) => "offline".to_owned(),
        (true, is_free, busy) => {
            let now = match (is_free, busy) {
                (true, _) => "free",
                (false, true) => "full",
                (false, false) => "at work",
            };
            // One that runs tasks side by side, against its own number; an older release, one at a time.
            let of = match &worker.at_once {
                None => "one at a time".to_owned(),
                Some(at_once) => format!("{} of {} at once", tasks.len(), at_once.count),
            };
            let named = tasks.iter();
            let named = named.map(|task| format!("{} ({})", task.title, task.project));
            let named = named.collect::<Vec<_>>().join(", ");
            let colon = if is_free { "" } else { ": " };
            format!("{now}, {of}{colon}{named}")
        }
    };
    let projects: Vec<&str> = worker
        .projects
        .iter()
        .map(|one| one.name.as_str())
        .collect();
    let projects = match projects.is_empty() {
        true => "no projects".to_owned(),
        false => projects.join(", "),
    };
    format!("{}: {state}; may work on {projects}", worker.worker_id)
}

fn general(connection: &Connection, project_id: &str) -> Result<Json, ReadError> {
    let project = "SELECT name, ink FROM projects WHERE id = ?1";
    let found: Option<(String, Option<String>)> =
        first(connection, project, [project_id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
    let (name, ink) = found.unwrap_or_default();
    Ok(fields! { "name" => name, "ink" => ink })
}

/// A repository's row, which only the store has as it is now.
#[derive(Default)]
struct Bound {
    role: String,
    change_target: Option<String>,
    setup: Option<String>,
    work_toward: Option<String>,
}

/// The project's repositories by name, each with its value of a setting.
fn by_name(
    connection: &Connection,
    ready: &Ready,
    value: impl Fn(&ProjectRepository, Bound) -> Json,
) -> Result<Json, ReadError> {
    let mut named: Vec<(String, Json)> = Vec::new();
    for repository in &ready.repositories {
        let row = "SELECT role, change_target, recorded_setup, work_toward FROM repository_bindings WHERE id = ?1";
        let bound = first(connection, row, [&repository.id], |row| {
            Ok(Bound {
                role: row.get(0)?,
                change_target: row.get(1)?,
                setup: row.get(2)?,
                work_toward: row.get(3)?,
            })
        })?;
        let value = value(repository, bound.unwrap_or_default());
        // Two of one name are one here: the last, and a change to it is refused.
        match named.iter_mut().find(|(name, _)| *name == repository.name) {
            Some((_, kept)) => *kept = value,
            None => named.push((repository.name.clone(), value)),
        }
    }
    Ok(Json::Fields(named))
}

fn code(connection: &Connection, ready: &Ready, project_id: &str) -> Result<Json, ReadError> {
    let repositories = by_name(connection, ready, |repository, bound| {
        let target = bound.change_target.as_deref();
        let target = target.and_then(ChangeTarget::from_word);
        let target = target.unwrap_or(ChangeTarget::Fork).as_str();
        fields! {
            "role" => bound.role,
            "changeTarget" => repository.fork.is_some().then_some(target),
        }
    })?;
    let tracker = tracker(connection, project_id)?.map(|bound| {
        let container = bound.container.map(|container| {
            fields! { "id" => container.id, "name" => container.name }
        });
        fields! { "connectionId" => bound.connection_id, "container" => container }
    });
    let artifacts = canvases::home(connection, project_id)?.map(|home| {
        fields! {
            "repository" => home.repository,
            "folder" => home.folder,
            "how" => home.how,
            "follow" => home.follow,
        }
    });
    Ok(fields! {
        "repositories" => repositories,
        "tracker" => tracker,
        "artifacts" => artifacts,
    })
}

fn rules_of(connection: &Connection, project_id: &str) -> Result<ProjectRules, ReadError> {
    let kept = latest(connection, project_id)?;
    // The first are made as a section is looked at.
    Ok(kept.map_or_else(ProjectRules::first, |kept| kept.rules))
}

fn tasks(connection: &Connection, ready: &Ready, project_id: &str) -> Result<Json, ReadError> {
    let rules = rules_of(connection, project_id)?;
    let accounts = rules.accounts();
    let only = accounts.only.map(|only| {
        let each = only.0.into_iter().map(|(agent, ids)| (agent, ids.into()));
        Json::Fields(each.collect())
    });
    let files = rules.repository_files();
    let toward = by_name(connection, ready, |_, bound| bound.work_toward.into())?;
    Ok(fields! {
        "worksIn" => rules.works_in().as_str(),
        "usageLimit" => rules.usage_limit().as_str(),
        "rotateAccounts" => accounts.rotate,
        "accountStrategy" => rules.account_strategy().as_str(),
        "onlyAccounts" => only,
        "branchPattern" => rules.branch_pattern.clone(),
        "titlePattern" => rules.title_pattern.clone(),
        "end" => rules.end.map(|end| end.as_str()),
        "pushCommits" => rules.pushes_commits(),
        "postScreenshots" => rules.posts_screenshots(),
        "resolveConflicts" => rules.resolves_conflicts(),
        "moveIssues" => rules.moves_issues(),
        "linkIssues" => rules.links_issues(),
        "afterMergeReview" => rules.after_merge_review().as_str(),
        "repositoryFiles" => fields! {
            "writeSkills" => files.write_skills,
            "writeOpenSpec" => files.write_open_spec,
            "pushProtected" => files.push_protected,
        },
        "workToward" => toward,
    })
}

/// A command the person named, as a rule of theirs is given.
fn command(rule: &NamedCommand) -> Json {
    fields! {
        "pattern" => rule.pattern.as_str(),
        "decision" => match rule.decision {
            Decision::Never => "never",
            Decision::Allow => "allow",
            _ => "ask",
        },
        "match" if rule.matches.map(|matches| match matches {
            Match::Prefix => "prefix",
            Match::Exact => "exact",
        }),
    }
}

/// What is let through: what Althar works out, with the person's edits over it.
fn let_through(worked_out: &[String], edits: Option<&Edits>) -> Vec<String> {
    match edits {
        Some(edits) => with_edits(worked_out, &edits.added, &edits.removed),
        None => with_edits(worked_out, &[], &[]),
    }
}

fn rules(connection: &Connection, ready: &Ready, project_id: &str) -> Result<Json, ReadError> {
    let rules = rules_of(connection, project_id)?;
    let set = rules.rule_set();
    let edits = rules.sandbox.clone().unwrap_or_default();
    let commands: Vec<Json> = rules.commands.iter().flatten().map(command).collect();
    let kinds = |all: Vec<RuleId>| {
        let words = all.into_iter().map(|kind| Json::from(kind_word(kind)));
        Json::List(words.collect())
    };
    Ok(fields! {
        "permissions" => match rules.mode() {
            Mode::Coordinator => "coordinator",
            Mode::Ask => "ask",
            _ => "rules",
        },
        "allowEverything" => rules.allows_everything(),
        "alwaysAsk" => kinds(set.ask),
        "never" => kinds(set.never),
        "alwaysAllow" => kinds(set.allow),
        "commands" => commands,
        "sandboxCommands" => let_through(&ready.reach.commands, edits.commands.as_ref()),
        "sandboxHosts" => let_through(&ready.reach.hosts, edits.hosts.as_ref()),
        "leadsReachWeb" => rules.leads_reach_web.unwrap_or(true),
    })
}

fn running(connection: &Connection, ready: &Ready) -> Result<Json, ReadError> {
    let setup = by_name(connection, ready, |_, bound| {
        let recorded = recorded_of(bound.setup.as_deref());
        Json::from(recorded.map(|recorded| {
            fields! {
                "copy" => recorded.copy,
                "commands" => recorded.commands,
                "teardown" => recorded.teardown.unwrap_or_default(),
            }
        }))
    })?;
    Ok(fields! { "setup" => setup })
}

fn agents(connection: &Connection, ready: &Ready) -> Result<Json, ReadError> {
    let off = agents_off(connection)?;
    let (mut efforts, mut blocked, mut turned) = (Vec::new(), Vec::new(), Vec::new());
    for (_, agent) in &ready.agents {
        let id = &agent.agent_id;
        if off.contains(id) {
            turned.push(id.clone());
        }
        for (model, effort) in default_efforts(connection, id)? {
            efforts.push((format!("{id}/{model}"), Json::Text(effort)));
        }
        blocked.push((id.clone(), Json::from(blocked_models(connection, id)?)));
    }
    Ok(fields! {
        "agentsOff" => turned,
        "efforts" => Json::Fields(efforts),
        "turnedOff" => Json::Fields(blocked),
    })
}

fn every_task(connection: &Connection) -> Result<Json, ReadError> {
    let plans = plans_and_reviews(connection)?;
    let starts = new_project_defaults(connection)?;
    Ok(fields! {
        "countdown" => i64::from(plans.countdown),
        "rounds" => i64::from(plans.rounds),
        "roundsOut" => plans.rounds_out.as_str(),
        "sendMidTurn" => switches(connection)?.send_mid_turn.as_str(),
        "end" => starts.end.as_str(),
        "pushCommits" => starts.push_commits,
        "postScreenshots" => starts.post_screenshots,
        "resolveConflicts" => starts.resolve_conflicts,
        "moveIssues" => starts.move_issues,
        "afterMergeReview" => starts.after_merge_review.as_str(),
        "usageLimit" => starts.usage_limit.as_str(),
        "rotateAccounts" => starts.rotate_accounts,
        "accountStrategy" => starts.account_strategy.as_str(),
    })
}

fn pull_requests(connection: &Connection) -> Result<Json, ReadError> {
    let switches = switches(connection)?;
    let route = switches.ship_route.map(|route| {
        fields! { "review" => route.review, "far" => route.far.as_str() }
    });
    Ok(fields! {
        "postTeamReviews" => switches.post_team_reviews,
        "coAuthor" => switches.co_author.on,
        "reviewSeal" => switches.review_seal.on,
        "reviewSealStyle" => switches.review_seal.style.as_str(),
        "shipRoute" => route,
    })
}
