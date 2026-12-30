//! What the composer's `/` lists of an agent on a thread (`agentCommands` and `listedCommands`,
//! packages/runtime/src/read/queries/thread.ts).

use std::collections::{BTreeMap, BTreeSet};

use althar_agents::registry::{Agent, Commands, StartingAt};
use althar_agents::servers::{AgentCommand, skills_found_in};
use althar_rt_place::agents::services::AgentServices;
use althar_rt_place::worktrees::on_disk;
use althar_rt_store::reads::first;
use althar_rt_store::{Lane, ReadError};
use althar_wire::generated::{AgentCommand as Listed, AgentCommands, ToolRole};
use rusqlite::Connection;

use crate::{Queries, Reading};

/// The session of the agent asked about, where it holds the thread.
#[derive(Clone, Debug)]
pub struct Started {
    /// What it said it has; none until it has.
    pub commands: Option<Vec<AgentCommand>>,
    /// Where it reads the repository's skills; none where it loads none of them, as a review.
    pub cwd: Option<String>,
    pub role: ToolRole,
}

/// Where a thread stands, for an agent that hasn't started on it.
struct Standing {
    project_id: String,
    coordinators: bool,
    /// Its task's worktree, else its project's folder, here.
    folder: Option<String>,
}

fn standing(
    connection: &Connection,
    reading: &Reading,
    thread_id: &str,
) -> Result<Option<Standing>, ReadError> {
    first(
        connection,
        "SELECT t.project_id, t.kind = 'coordinator', coalesce(
            (SELECT w.path FROM folders w WHERE w.task_id = t.task_id AND w.device_id = ?2 AND w.state = 'ready'
              ORDER BY w.rowid LIMIT 1),
            (SELECT f.path FROM project_folders f WHERE f.project_id = t.project_id AND f.device_id = ?2
              ORDER BY f.rowid LIMIT 1))
          FROM threads t WHERE t.id = ?1",
        [thread_id, &reading.instance.device_id],
        |row| {
            Ok(Standing {
                project_id: row.get(0)?,
                coordinators: row.get(1)?,
                folder: row.get(2)?,
            })
        },
    )
}

/// What an agent has for a message on a thread: what its session there said, else the skills in the folders it reads. One
/// that never says which of its commands are skills has its folders read beside what it says. Never a skill turned off for
/// the thread's role (ADR-097), and none of the agent's own commands where Althar passes a message's `/` on as words.
pub async fn agent_commands(
    queries: &Queries,
    lane: Lane,
    agents: &AgentServices,
    (thread_id, agent_id): (String, &str),
    started: Option<Started>,
) -> Result<AgentCommands, ReadError> {
    let agent = agents.base.agents.find(agent_id);
    let read = queries.read(lane, move |connection, reading| {
        standing(connection, reading, &thread_id)
    });
    let thread = read.await?;
    let computer = &agents.base.computer;
    let coordinators = thread.as_ref().is_some_and(|thread| thread.coordinators);
    // Where it reads the repository's: where it works; before it starts, a task's worktree, else the project's folder; a
    // coordinator's own folder holds none of them, nor does a review's lead load them.
    let cwd = match (&started, &thread) {
        (Some(started), _) => started.cwd.clone(),
        (None, Some(thread)) if !coordinators => thread.folder.clone(),
        _ => None,
    };
    let at = StartingAt {
        env: computer.env.clone(),
        home: computer.home.clone(),
        cwd: cwd.unwrap_or_else(|| computer.home.clone()),
        in_sandbox: false,
    };
    let said = started.as_ref().map(|started| started.commands.clone());
    let (is_started, said) = (said.is_some(), said.flatten());
    let (of, unsaid) = (agent.clone(), said.is_none());
    let found = on_disk(move || found_for(of.as_deref(), &at, unsaid)).await;
    let role = match started {
        Some(started) => started.role,
        None if coordinators => ToolRole::Coordinator,
        None => ToolRole::Lead,
    };
    let mut turned_off = BTreeSet::new();
    if let Some(thread) = &thread {
        let held = agents.tools.held_skills_for(role, &thread.project_id).await;
        // By its folder's name and by what its SKILL.md calls it, which the list and Codex name it by.
        turned_off = held.names;
        turned_off.extend(held.agent.into_iter().filter_map(|one| one.called));
    }
    let its = Its {
        reads_folders: agent.as_ref().is_some_and(|one| one.has_skill_folders()),
        passes_on: (agent.as_ref()).is_some_and(|one| one.commands == Some(Commands::Althar)),
        turned_off,
    };
    let is_said = said.is_some();
    let listed = listed_commands(said, found.unwrap_or_default(), &its);
    Ok(AgentCommands {
        commands: listed.into_iter().map(shown).collect(),
        said: is_said,
        started: is_started,
        ..Default::default()
    })
}

/// The skills in the folders an agent reads: those of one that never says what it has, or, until its session has said,
/// where the person keeps them.
fn found_for(agent: Option<&Agent>, at: &StartingAt, unsaid: bool) -> Vec<AgentCommand> {
    let Some(agent) = agent else {
        return Vec::new();
    };
    let folders = match agent.has_skill_folders() {
        true => agent.skill_folders(at),
        false if unsaid => agent.skills_kept_in(at),
        false => return Vec::new(),
    };
    let said_by = agent.strategy.skills_said_by.as_deref();
    let said_by = said_by.and_then(|said| said.chars().next());
    skills_found_in(&folders, said_by.unwrap_or('/'))
}

/// What the list goes by of an agent.
struct Its {
    /// It never says which of its commands are skills.
    reads_folders: bool,
    /// Althar passes a message's `/` on to it as words.
    passes_on: bool,
    /// Skills held from the thread's role.
    turned_off: BTreeSet<String>,
}

/// What it said, else the skills found in its folders; for one that never says which of its commands are skills, what it
/// said beside its folders' skills, one it said that a folder holds a skill, and one only a folder holds listed too.
fn listed_commands(
    said: Option<Vec<AgentCommand>>,
    found: Vec<AgentCommand>,
    its: &Its,
) -> Vec<AgentCommand> {
    let mut all = match said {
        None => found,
        Some(said) if !its.reads_folders => said,
        Some(mut said) => {
            let named: BTreeSet<String> = said.iter().map(|one| one.name.clone()).collect();
            let skills: BTreeMap<&str, &AgentCommand> =
                found.iter().map(|one| (one.name.as_str(), one)).collect();
            for one in &mut said {
                if let Some(skill) = skills.get(one.name.as_str()) {
                    one.skill = true;
                    let description = one.description.take();
                    one.description = description.or_else(|| skill.description.clone());
                }
            }
            said.extend(found.into_iter().filter(|one| !named.contains(&one.name)));
            said
        }
    };
    all.retain(|one| match one.skill {
        true => !its.turned_off.contains(&one.name),
        false => !its.passes_on,
    });
    all
}

fn shown(one: AgentCommand) -> Listed {
    Listed {
        description: one.description,
        name: one.name,
        said: one.said,
        skill: one.skill,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(name: &str, description: Option<&str>, skill: bool) -> AgentCommand {
        AgentCommand {
            name: name.to_owned(),
            said: format!("/{name}"),
            description: description.map(str::to_owned),
            skill,
        }
    }

    fn its(reads_folders: bool, passes_on: bool, turned_off: &[&str]) -> Its {
        Its {
            reads_folders,
            passes_on,
            turned_off: turned_off.iter().map(|one| (*one).to_owned()).collect(),
        }
    }

    /// packages/runtime/tests/agents/tools/skills.test.ts, "lists an agent’s folder skills beside what it says…".
    #[test]
    fn lists_folder_skills_beside_what_it_says_where_it_never_says_which_are_skills() {
        let review = one("review", Some("Review the change"), true);
        let mine = one("mine", None, true);
        let found = || vec![review.clone(), mine.clone(), one("off", None, true)];
        let said = || vec![one("init", None, false), one("review", None, false)];
        // OpenCode 2.x says its own commands and none of its skills, 1.x its skills as commands: its folders say which are.
        assert_eq!(
            listed_commands(Some(said()), found(), &its(true, false, &["off"])),
            [one("init", None, false), review.clone(), mine.clone()]
        );
        assert_eq!(
            listed_commands(Some(vec![]), found(), &its(true, false, &["off"])),
            [review.clone(), mine.clone()]
        );
        // An agent that says which are is taken at its word, its folders unread.
        assert_eq!(
            listed_commands(Some(said()), found(), &its(false, false, &["off"])),
            said()
        );
        // Before it says, its folders.
        assert_eq!(
            listed_commands(None, found(), &its(false, false, &["off"])),
            [review.clone(), mine.clone()]
        );
        // Where a message's `/` goes to it as words, its own commands would run nothing: only its skills are listed.
        let words = its(false, true, &[]);
        assert!(listed_commands(Some(said()), found(), &words).is_empty());
    }
}
