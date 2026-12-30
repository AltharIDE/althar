//! What the person does to Althar's own skills, recorded as their act (packages/runtime/src/api/skills.ts, `skillAct`;
//! packages/runtime/src/agents/tools/agentTools.ts, `setSkillRoles`): the store's `installs.json` says what is installed
//! now, the record who changed it and to what.

use althar_domain::AggregateType;
use althar_record::json::Json;
use althar_record::{Cause, Fact, WriteError, Writing};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};
use althar_skills::github::Approval;
use althar_skills::store::{Install, Listed, SkillStore};
use althar_skills::{SkillError, StoreFailed};
use althar_wire::generated::{InstalledSkill, ToolRole};

use super::{AgentTools, off_thread, skills};
use crate::tool_roles::{self, ToolRoles};

/// Why something of the skills wasn't done.
#[derive(Debug, thiserror::Error)]
pub enum SkillActError {
    /// The store's, or GitHub's.
    #[error(transparent)]
    Skill(#[from] SkillError),
    /// The record's.
    #[error(transparent)]
    Act(#[from] ActError),
}

impl From<StoreFailed> for SkillActError {
    fn from(failed: StoreFailed) -> Self {
        Self::Skill(failed.into())
    }
}

type Done<T> = Result<T, SkillActError>;

/// What the record keeps of a version: where it is from and which files, by their tree hash.
fn version_said(install: &Install) -> Vec<(String, Json)> {
    let text = |name: &str, value: &str| (name.to_owned(), Json::Text(value.to_owned()));
    let mut said = vec![
        text("source", install.source.name()),
        text("treeHash", &install.tree_hash),
    ];
    let from = [
        ("repo", &install.repo),
        ("subpath", &install.subpath),
        ("ref", &install.r#ref),
        ("sha", &install.sha),
    ];
    said.extend(
        from.iter()
            .filter_map(|(name, value)| Some(text(name, value.as_deref()?))),
    );
    said
}

/// Records it as the person's, under the window's own command id, which tells the window's feed that the skill changed.
fn record(
    writing: &Writing<'_>,
    cause: &Cause,
    (id, kind): (&str, &'static str),
    payload: Vec<(String, Json)>,
) -> Result<(), ActError> {
    let last: Option<Option<i64>> = writing.read::<_, ActError>(|connection| {
        let sql = "SELECT max(aggregate_revision) FROM record_events WHERE aggregate_type = 'skill' AND aggregate_id = ?1";
        Ok(first(connection, sql, [id], |row| row.get(0))?)
    })?;
    let recorded: Result<(), WriteError> = writing.record(&Fact {
        project_id: None,
        aggregate_type: AggregateType::Skill,
        aggregate_id: id,
        revision: last.flatten().unwrap_or(0) + 1,
        kind,
        payload: Json::Fields(payload),
        actor_id: &cause.actor_id,
        command_id: cause.command_id.as_deref(),
    });
    Ok(recorded?)
}

/// Records that a skill was turned on or off through Althar's settings, by an agent or as the person answered it: the store
/// has it so already, or has it so once this is kept.
pub fn turned_skill(
    writing: &Writing<'_>,
    actor_id: &str,
    (id, tree_hash): (&str, &str),
    on: bool,
) -> Result<(), ActError> {
    let kind = match on {
        true => "skill.turned_on",
        false => "skill.turned_off",
    };
    let text = |name: &str, value: &str| (name.to_owned(), Json::Text(value.to_owned()));
    let by = Cause {
        actor_id: actor_id.to_owned(),
        command_id: None,
    };
    let said = vec![text("id", id), text("treeHash", tree_hash)];
    record(writing, &by, (id, kind), said)
}

impl AgentTools {
    /// Does work of the store's, off the threads that answer.
    pub async fn in_store<T: Send + 'static>(
        &self,
        work: impl FnOnce(&SkillStore) -> Result<T, SkillError> + Send + 'static,
    ) -> Result<T, SkillError> {
        let store = self.store().clone();
        off_thread(move || work(&store)).await
    }

    async fn writes(
        &self,
        cause: &Cause,
        write: impl FnOnce(&Writing<'_>, &Cause) -> Result<(), ActError> + Send + 'static,
    ) -> Result<(), ActError> {
        let by = cause.clone();
        let ledger = &self.0.base.ledger;
        let written = ledger.write(Some(cause.clone()), move |writing| write(writing, &by));
        written.await
    }

    async fn described(&self, install: Install) -> Done<InstalledSkill> {
        let described = self.in_store(move |store| Ok(skills::describe(store, &install)?));
        Ok(described.await?)
    }

    /// Installs the version the person approved, from the files they read and not another fetch.
    pub async fn approve_skill(&self, cause: Cause, approval: Approval) -> Done<InstalledSkill> {
        let replaced = approval.replace;
        let installed = self.in_store(move |store| store.approve(approval)).await?;
        let mut said = version_said(&installed);
        said.push(("active".to_owned(), Json::Bool(installed.active)));
        if replaced {
            said.push(("replaced".to_owned(), Json::Bool(true)));
        }
        let id = installed.id.clone();
        let written = self.writes(&cause, move |writing, by| {
            record(writing, by, (&id, "skill.approved"), said)
        });
        written.await?;
        self.described(installed).await
    }

    /// Puts a skill back to the version before its last update.
    pub async fn roll_back_skill(&self, cause: Cause, id: String) -> Done<InstalledSkill> {
        let of = id.clone();
        let restored = self.in_store(move |store| store.roll_back(&of)).await?;
        let said = version_said(&restored);
        let written = self.writes(&cause, move |writing, by| {
            record(writing, by, (&id, "skill.rolled_back"), said)
        });
        written.await?;
        self.described(restored).await
    }

    /// Takes a skill out of the store, and what was kept of who gets it; one that isn't there is no failure.
    pub async fn uninstall_skill(&self, cause: Cause, id: String) -> Done<()> {
        let of = id.clone();
        let Some(removed) = self.in_store(move |store| store.uninstall(&of)).await? else {
            return Ok(());
        };
        let said = version_said(&removed);
        let written = self.writes(&cause, move |writing, by| {
            tool_roles::forget_skill(writing, &id)?;
            record(writing, by, (&id, "skill.removed"), said)
        });
        Ok(written.await?)
    }

    /// Which roles get one of the person's skills. One in Althar's store is on while any role gets it: the roles chosen for
    /// every project turn it on or off there too, refused in words for one never reviewed. Any other is only its roles, a
    /// repository's own by its project.
    pub async fn set_skill_roles(
        &self,
        cause: Cause,
        name: String,
        chosen: Vec<ToolRole>,
        (project_id, repository): (Option<String>, Option<String>),
    ) -> Done<()> {
        self.reads(|connection| ToolRoles::read(connection)?.readable())
            .await?;
        let active = !chosen.is_empty();
        let in_store = match repository {
            Some(_) => None,
            None => {
                let (of, everywhere) = (name.clone(), project_id.is_none());
                let turned = self.in_store(move |store| {
                    let its = store.listed()?.into_iter().find_map(|one| match one {
                        Listed::Install(install) if install.id == of => Some(install),
                        _ => None,
                    });
                    let Some(install) = its.filter(|_| everywhere) else {
                        return Ok(None);
                    };
                    Ok(Some(match install.active == active {
                        true => None,
                        false => Some(store.set_active(&of, active)?),
                    }))
                });
                turned.await?
            }
        };
        let written = self.writes(&cause, move |writing, by| {
            let its = in_store.is_some();
            if let Some(turned) = in_store.flatten() {
                let kind = match turned.active {
                    true => "skill.turned_on",
                    false => "skill.turned_off",
                };
                let said = vec![("treeHash".to_owned(), Json::Text(turned.tree_hash))];
                record(writing, by, (&turned.id, kind), said)?;
            }
            // Off, it goes back to every role for when it is turned on again; on, with the roles chosen.
            if its && !active {
                return tool_roles::every_role(writing, &name);
            }
            let key = tool_roles::key(&name, repository.as_deref());
            tool_roles::set_roles(writing, ("skill", &key), &chosen, project_id.as_deref())
        });
        Ok(written.await?)
    }
}

impl From<ReadError> for SkillActError {
    fn from(error: ReadError) -> Self {
        Self::Act(error.into())
    }
}
