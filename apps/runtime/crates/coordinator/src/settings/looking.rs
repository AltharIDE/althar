//! What agents read of the settings, and what Settings says of theirs: a section with all a change to it needs looked at, the
//! words `read_settings` gives, and the settings an agent changed that stay as it left them.

use althar_record::json::Json;
use althar_rt_place::connections::State;
use althar_rt_place::policy::worked_out::places;
use althar_rt_place::worktrees::on_disk;
use althar_rt_read::workers::workspace_workers;
use althar_rt_store::{ActError, Lane, ReadError};
use althar_rules::system::Machine;
use althar_skills::store::Listed;
use althar_wire::generated::{
    SettingChanged, SettingChanger, SettingChangerKind, ToolRow, WorkspaceWorker,
    WorkspaceWorkerTask,
};

use super::making::refused;
use super::reading::{self, Ready, Skill};
use super::sections::{Section, all_ids, section_of, shown};
use super::values::{holds, stable};
use super::{Settings, rows};

/// A section in words: each setting with its key, its words, its value, what it takes and when it waits for the person.
fn described(section: &Section, values: &Json) -> String {
    let note = section.note.map(|note| format!(". {note}"));
    let mut lines = vec![format!(
        "{} — {}{}",
        section.id,
        section.title,
        note.unwrap_or_default()
    )];
    for field in &section.fields {
        let waits = field
            .asks
            .map(|asks| format!(" Waits for the person's yes on a card when {asks}."));
        let value = values.get(field.key).unwrap_or(&Json::Null);
        lines.push(format!(
            "- {} ({}): {}. Takes {}.{}",
            field.key,
            field.label,
            stable(value),
            field.words,
            waits.unwrap_or_default()
        ));
    }
    let values = values.fields().unwrap_or_default();
    let only_read = values
        .iter()
        .filter(|(key, _)| section.field(key).is_none());
    lines.extend(
        only_read.map(|(key, value)| format!("- {key}: {} (read only here)", stable(value))),
    );
    if section.fields.is_empty() && values.is_empty() && section.note.is_none() {
        lines.push("- Nothing to set.".to_owned());
    }
    lines.join("\n")
}

/// A worker of the workspace's in words: how busy it is, against its own number where it runs tasks side by side, and where it may work.
fn at_worker(worker: &WorkspaceWorker) -> String {
    let projects: Vec<&str> = (worker.projects.iter())
        .map(|one| one.name.as_str())
        .collect();
    let projects = match projects.is_empty() {
        true => "no projects".to_owned(),
        false => projects.join(", "),
    };
    let stands = match worker.connected {
        true => at_work(worker),
        false => "offline".to_owned(),
    };
    format!("{}: {stands}; may work on {projects}", worker.worker_id)
}

fn at_work(worker: &WorkspaceWorker) -> String {
    let tasks: Vec<String> = match &worker.tasks {
        Some(tasks) => tasks.iter().map(titled).collect(),
        None => worker.task.iter().map(titled).collect(),
    };
    let how = match (tasks.len(), worker.busy) {
        (0, _) => "free",
        (_, true) => "full",
        _ => "at work",
    };
    let of = match &worker.at_once {
        None => "one at a time".to_owned(),
        Some(at_once) => format!("{} of {} at once", tasks.len(), at_once.count),
    };
    let named = match tasks.is_empty() {
        true => String::new(),
        false => format!(": {}", tasks.join(", ")),
    };
    format!("{how}, {of}{named}")
}

fn titled(task: &WorkspaceWorkerTask) -> String {
    format!("{} ({})", task.title, task.project)
}

/// A section there is none of, the person's Althar account among those there are where `accounts` says so.
pub(super) fn unknown(id: &str, accounts: bool) -> ActError {
    refused(format!(
        "There is no section {id}. The sections: {}.",
        all_ids(accounts)
    ))
}

impl Settings {
    /// What a section's reads need that the store doesn't have.
    async fn ready(&self, section: &str, project_id: &str) -> Result<Ready, ActError> {
        let parts = &self.0.parts;
        let mut ready = Ready::default();
        match section {
            "project/code" | "project/running" => {
                ready.repositories = parts.projects.repositories(project_id).await?;
            }
            "project/tasks" => {
                // Its first rules are made as they are looked at.
                parts.policies.current(project_id).await?;
                ready.repositories = parts.projects.repositories(project_id).await?;
            }
            "project/rules" => {
                parts.policies.current(project_id).await?;
                let of = project_id.to_owned();
                let places = parts
                    .queries
                    .read(Lane::Interactive, move |connection, reading| {
                        places(connection, &reading.instance, &of, None)
                    });
                let places = places.await?;
                let reach = on_disk(move || places.reach(&Machine::local())).await;
                ready.reach = reach.unwrap_or_default();
            }
            "althar/agents" => {
                let named = |id: &str| {
                    let agent = parts.agents.base.agents.get(id);
                    agent.map_or_else(|_| id.to_owned(), |agent| agent.name.to_owned())
                };
                let catalog = parts.agents.models.catalog().await?.into_iter();
                ready.agents = catalog
                    .map(|agent| (named(&agent.agent_id), agent))
                    .collect();
            }
            "althar/skills" => {
                let listed = parts
                    .agents
                    .tools
                    .in_store(|store| Ok(store.listed()?))
                    .await;
                let listed = listed.map_err(|error| ReadError::unreadable("the skills", error))?;
                let skill = |one: Listed| match one {
                    Listed::Install(install) => Skill {
                        id: install.id,
                        on: install.active,
                        tree_hash: install.tree_hash,
                    },
                    Listed::Broken { id, .. } => Skill {
                        id,
                        on: false,
                        tree_hash: String::new(),
                    },
                };
                ready.skills = Some(listed.into_iter().map(skill).collect());
            }
            "althar/mcp-servers" => {
                let shown = parts.agents.tools.shown(None).await?;
                let server = |server: ToolRow| {
                    let roles: Vec<&str> = server.roles.iter().map(|role| role.as_str()).collect();
                    let roles = match roles.is_empty() {
                        true => "no role".to_owned(),
                        false => roles.join(", "),
                    };
                    format!("{} ({}), for {roles}", server.name, server.about)
                };
                let servers = shown.servers.into_iter().map(server).collect();
                ready.servers = (servers, shown.server_sync.on);
            }
            "althar/code-hosts" => {
                let connections = parts.connections.list().await?.into_iter();
                ready.connections = connections
                    .map(|one| {
                        let out = match one.state {
                            State::Ready => "",
                            _ => ", signed out",
                        };
                        format!("{} as {} ({}){out}", one.name, one.login, one.id)
                    })
                    .collect();
            }
            "althar/computers" => {
                let workers = parts
                    .queries
                    .read(Lane::Interactive, |connection, reading| {
                        let enrolled = reading.minding.workers().enrolled().unwrap_or_default();
                        let known = enrolled.into_iter().map(|one| one.worker_id);
                        Ok((known.collect(), workspace_workers(connection, reading)?))
                    });
                let (known, listed) = workers.await?;
                ready.workers = known;
                ready.at_workers =
                    (listed.enabled).then(|| listed.workers.iter().map(at_worker).collect());
            }
            "althar/this-mac" => {
                let machine = parts
                    .queries
                    .read(Lane::Interactive, |_, reading| Ok(reading.config.machine));
                ready.machine = Some(machine.await?);
            }
            _ => {}
        }
        Ok(ready)
    }

    /// A section's settings now, with what a change to it needs looked at.
    pub(super) async fn look(
        &self,
        section: &'static Section,
        project_id: &str,
    ) -> Result<(Ready, Json), ActError> {
        let ready = self.ready(section.id, project_id).await?;
        let project_id = project_id.to_owned();
        let read = move |connection: &_| {
            let values = reading::read(section.id, connection, &ready, &project_id)?;
            Ok((ready, values))
        };
        Ok(self.read(read).await?)
    }

    /// One section by its name, or every one, as `read_settings` says it.
    pub async fn describe(
        &self,
        project_id: &str,
        section: Option<&str>,
    ) -> Result<String, ActError> {
        let accounts = self.0.parts.cloud.is_on();
        if let Some(asked) = section {
            let found = section_of(asked);
            let is_shown = |found: &&Section| shown(accounts).any(|one| one.id == found.id);
            let section = (found.filter(is_shown)).ok_or_else(|| unknown(asked, accounts))?;
            let (_, values) = self.look(section, project_id).await?;
            return Ok(described(section, &values));
        }
        let mut all = vec![
            "Settings, as the Settings screens show them: project/… are this project’s, althar/… Althar’s own. change_settings changes one section at a time, in the shape each takes.".to_owned(),
        ];
        for section in shown(accounts) {
            all.push(match self.look(section, project_id).await {
                Ok((_, values)) => described(section, &values),
                Err(error) => {
                    tracing::warn!(section = section.id, "Could not read settings: {error}");
                    format!(
                        "{} — {}: Althar couldn't read it now.",
                        section.id, section.title
                    )
                }
            });
        }
        Ok(all.join("\n\n"))
    }

    /// The settings an agent changed that stay as it left them, a project's or, with none, Althar's own: each by who changed
    /// it last.
    pub async fn changed(
        &self,
        project_id: Option<String>,
    ) -> Result<Vec<SettingChanged>, ActError> {
        let of = project_id.clone();
        let rows = self
            .read(move |connection| {
                let rows = rows::made(connection, of.as_deref())?;
                let each = rows.into_iter().map(|row| {
                    let project = rows::project_of(connection, &row.thread_id)?;
                    Ok((row.by.title(connection)?, project, row))
                });
                each.collect::<Result<Vec<_>, ReadError>>()
            })
            .await?;
        let mut seen: Vec<(String, String)> = Vec::new();
        let mut held: Vec<(&'static str, Json)> = Vec::new();
        let mut found = Vec::new();
        for (title, project, row) in rows {
            let Some(section) = section_of(&row.section) else {
                continue;
            };
            for (key, value) in row.after.fields().unwrap_or_default() {
                let at = (section.id.to_owned(), key.clone());
                if seen.contains(&at) {
                    continue;
                }
                seen.push(at);
                let now = match held.iter().find(|(id, _)| *id == section.id) {
                    Some((_, now)) => now.clone(),
                    None => {
                        let of = project_id.as_deref().unwrap_or(&project);
                        // One that can't be read now says nothing of itself; the others are said all the same.
                        let now = match self.look(section, of).await {
                            Ok((_, now)) => now,
                            Err(error) => {
                                tracing::warn!(
                                    section = section.id,
                                    "Could not read settings: {error}"
                                );
                                Json::Fields(Vec::new())
                            }
                        };
                        held.push((section.id, now.clone()));
                        now
                    }
                };
                // Changed since, by anyone, it is theirs now.
                let field = section.field(key);
                if !holds(
                    field.map(|field| field.map).unwrap_or_default(),
                    now.get(key),
                    value,
                ) {
                    continue;
                }
                let (of, named) = (row.clone(), key.clone());
                let lines = self.read(move |connection| rows::lines_of(connection, &of, &named));
                found.push(SettingChanged {
                    at: row.updated_at.clone(),
                    by: SettingChanger {
                        kind: match row.by.is_lead {
                            true => SettingChangerKind::Lead,
                            false => SettingChangerKind::Coordinator,
                        },
                        task_id: row.by.task.clone(),
                        title: title.clone(),
                        extra: Default::default(),
                    },
                    changes: Some(lines.await?),
                    key: key.clone(),
                    label: field.map_or(key.as_str(), |field| field.label).to_owned(),
                    // Where the setting is now, not where it was when the change was kept.
                    section: section.id.to_owned(),
                    thread_id: Some(row.thread_id.clone()),
                    extra: Default::default(),
                });
            }
        }
        Ok(found)
    }
}
