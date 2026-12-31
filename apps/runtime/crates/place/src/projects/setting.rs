//! What the person sets of a project's repository: its role, where a fork's work goes, its setup, and the branch its
//! tasks work toward (`setRepository`, packages/runtime/src/workspace/projects/projects.ts).

use std::path::Path;

use althar_domain::{ChangeTarget, RepositoryRole};
use althar_kit::errors::{ErrorCode, ProjectRefusal};
use althar_record::json::Json;
use althar_record::{Cause, Writing, fields, sql};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Instance, ReadError};
use rusqlite::Connection;

use super::repositories::{Binding, binding_of, is_fork};
use super::setup::{Tidy, recorded_of, setup_of};
use super::{By, Projects, refused};
use crate::starts_from::start_of;
use crate::worktrees::making::{Binding as Towards, has_branch, toward_in};

/// A setup as the person changed it in the project's settings (ADR-080).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupChange {
    pub copy: Vec<String>,
    pub commands: Vec<String>,
    /// None from a window that doesn't show it: the teardown kept stays.
    pub teardown: Option<Vec<String>>,
}

/// What of a repository is set; what is left out stays.
#[derive(Clone, Debug, Default)]
pub struct SetRepository {
    pub role: Option<RepositoryRole>,
    pub change_target: Option<ChangeTarget>,
    /// The offer to push to the repository it was forked from is answered: not now.
    pub not_now: bool,
    /// Its setup, or none to clear it, so the next task's lead works it out and records it again.
    pub setup: Option<Option<SetupChange>>,
    /// The branch its tasks work toward, or none for its default.
    pub work_toward: Option<Option<String>>,
}

/// What a repository's row has that setting it reads.
struct Bound {
    base: Option<String>,
    change_target: Option<ChangeTarget>,
    work_toward: Option<String>,
}

/// A part of a change to a repository, looked at and ready to be written: what git was asked is answered.
#[derive(Clone, Debug)]
pub struct SettingStep {
    binding_id: String,
    write: StepWrite,
    said: Json,
}

#[derive(Clone, Debug)]
enum StepWrite {
    WorkToward(Option<String>),
    /// None to clear it.
    Setup(Option<Tidy>),
    /// Its role, where a fork's work goes, and whether that answers the offer to push upstream.
    Bound {
        role: Option<String>,
        target: Option<String>,
        answered: bool,
    },
}

impl By<'_> {
    /// Writes a part of a change to a repository, said as a change to its project.
    pub fn set_repository(
        &self,
        writing: &Writing<'_>,
        project_id: &str,
        step: SettingStep,
    ) -> Result<(), ActError> {
        let SettingStep {
            binding_id,
            write,
            mut said,
        } = step;
        let kind = match write {
            StepWrite::WorkToward(toward) => {
                writing.run(
                    sql!("UPDATE repository_bindings SET work_toward = ?2 WHERE id = ?1"),
                    (&binding_id, toward),
                )?;
                "project.work_toward_set"
            }
            StepWrite::Setup(setup) => {
                let at = writing.timestamp()?;
                let recorded = setup.as_ref().map(|setup| setup.recorded_by_person(&at));
                writing.run(
                    sql!("UPDATE repository_bindings SET recorded_setup = ?2 WHERE id = ?1"),
                    (&binding_id, &recorded),
                )?;
                match recorded {
                    None => "project.setup_cleared",
                    Some(_) => "project.setup_changed",
                }
            }
            StepWrite::Bound {
                role,
                target,
                answered,
            } => {
                let at = answered.then(|| writing.timestamp()).transpose()?;
                writing.run(
                    sql!(
                        "UPDATE repository_bindings SET role = coalesce(?2, role),
                          change_target = coalesce(?3, change_target), upstream_offer_at = coalesce(?4, upstream_offer_at)
                        WHERE id = ?1"
                    ),
                    (&binding_id, &role, &target, &at),
                )?;
                if let (Json::Fields(said), Some(at)) = (&mut said, at) {
                    said.push(("upstreamOfferAt".to_owned(), Json::Text(at)));
                }
                "project.repository_changed"
            }
        };
        self.changed(writing, project_id, kind, said)
    }
}

impl Projects {
    /// Sets what is said of a repository, each part on its own, in the order the TypeScript has them: one refused leaves
    /// those before it set. `said_by` is the command its events name: a setup brought in names none, as it does there.
    pub async fn set_repository(
        &self,
        cause: &Cause,
        said_by: Option<&str>,
        project_id: &str,
        repository_id: &str,
        change: SetRepository,
    ) -> Result<(), ActError> {
        let SetRepository {
            role,
            change_target,
            not_now,
            setup,
            work_toward,
        } = change;
        let parts = [
            SetRepository {
                work_toward,
                ..SetRepository::default()
            },
            SetRepository {
                setup,
                ..SetRepository::default()
            },
            SetRepository {
                role,
                change_target,
                not_now,
                ..SetRepository::default()
            },
        ];
        for part in parts {
            for step in self.setting(project_id, repository_id, part).await? {
                let (project_id, command_id) = (project_id.to_owned(), said_by.map(str::to_owned));
                let write = move |writing: &Writing<'_>, instance: &Instance| {
                    let by = By {
                        instance,
                        command_id: command_id.as_deref(),
                    };
                    by.set_repository(writing, &project_id, step)
                };
                self.write(cause, write).await?;
            }
        }
        Ok(())
    }

    /// A change to a repository, each part of it looked at and none written: refused as it would be made.
    pub async fn setting(
        &self,
        project_id: &str,
        repository_id: &str,
        change: SetRepository,
    ) -> Result<Vec<SettingStep>, ActError> {
        let (project, repository) = (project_id.to_owned(), repository_id.to_owned());
        let binding = move |connection: &Connection, instance: &Instance| {
            binding_of(connection, instance, &project, &repository)
        };
        let binding = self.read(binding).await?;
        let mut steps = Vec::new();
        if let Some(toward) = &change.work_toward {
            steps.extend(self.work_toward(&binding, toward.as_deref()).await?);
        }
        match change.setup {
            None => {}
            Some(None) => steps.push(SettingStep {
                binding_id: binding.id.clone(),
                write: StepWrite::Setup(None),
                said: fields! { "repository" => binding.name.as_str() },
            }),
            Some(Some(setup)) => steps.push(self.set_up(&binding, setup).await?),
        }
        let target = change.change_target;
        if (target.is_some() || change.not_now)
            && !is_fork(&self.git, binding.path.as_deref()).await
        {
            return Err(refused(ProjectRefusal::NotAFork));
        }
        if change.role.is_some() || target.is_some() || change.not_now {
            let role = change.role.map(|role| role.as_str().to_owned());
            // Pushing upstream, chosen here or from the offer, answers the offer, as not now does: it isn't made again,
            // switched back or not.
            let answered = target == Some(ChangeTarget::UpstreamBranch) || change.not_now;
            let target = target.map(|target| target.as_str().to_owned());
            steps.push(SettingStep {
                binding_id: binding.id,
                said: fields! {
                    "repository" => binding.name,
                    "role" if role.clone(),
                    "changeTarget" if target.clone(),
                },
                write: StepWrite::Bound {
                    role,
                    target,
                    answered,
                },
            });
        }
        Ok(steps)
    }

    /// The branch its tasks work toward; nothing where it is that already.
    async fn work_toward(
        &self,
        binding: &Binding,
        asked: Option<&str>,
    ) -> Result<Option<SettingStep>, ActError> {
        let id = binding.id.clone();
        let bound = self
            .read(move |connection, _| {
                let found = first(
                    connection,
                    "SELECT default_base_ref, change_target, work_toward FROM repository_bindings WHERE id = ?1",
                    [&id],
                    |row| {
                        let target: Option<String> = row.get(1)?;
                        Ok(Bound {
                            base: row.get(0)?,
                            change_target: target.as_deref().and_then(ChangeTarget::from_word),
                            work_toward: row.get(2)?,
                        })
                    },
                )?;
                found.ok_or_else(|| ReadError::not_found("repository", &id))
            })
            .await?;
        let at = Path::new(binding.path.as_deref().unwrap_or_default());
        let towards = Towards {
            repository: at,
            base: bound.base.as_deref(),
            change_target: bound.change_target,
        };
        let toward = toward_in(&self.git, &towards, asked).await;
        if toward == bound.work_toward {
            return Ok(None);
        }
        // A branch its remote has, where new tasks start: else nothing changes.
        if let Some(branch) = &toward {
            let start = start_of(
                &self.git,
                at,
                bound.base.as_deref(),
                bound.change_target,
                Some(branch),
            )
            .await;
            let there = binding.path.is_some()
                && has_branch(&self.git, at, branch, &start.remote, true).await;
            if !there {
                return Err(ErrorCode::BranchNotFound {
                    repository: binding.name.clone(),
                    branch: branch.clone(),
                }
                .into());
            }
        }
        Ok(Some(SettingStep {
            binding_id: binding.id.clone(),
            said: fields! { "repository" => binding.name.as_str(), "workToward" => toward.clone() },
            write: StepWrite::WorkToward(toward),
        }))
    }

    async fn set_up(&self, binding: &Binding, setup: SetupChange) -> Result<SettingStep, ActError> {
        // A window too old to show the teardown sends none: the one kept stays as it is.
        let teardown = match setup.teardown {
            Some(teardown) => teardown,
            None => {
                let id = binding.id.clone();
                let kept: Option<Option<String>> = self
                    .read(move |connection, _| {
                        first(
                            connection,
                            "SELECT recorded_setup FROM repository_bindings WHERE id = ?1",
                            [&id],
                            |row| row.get(0),
                        )
                    })
                    .await?;
                let recorded = recorded_of(kept.flatten().as_deref());
                recorded
                    .and_then(|recorded| recorded.teardown)
                    .unwrap_or_default()
            }
        };
        let tidy = setup_of(&setup.copy, &setup.commands, &teardown)
            .map_err(|_| refused(ProjectRefusal::BadSetup))?;
        let said = fields! {
            "repository" => binding.name.as_str(),
            "copy" => tidy.copy.clone(),
            "commands" => tidy.commands.clone(),
            "teardown" => tidy.teardown.clone(),
        };
        Ok(SettingStep {
            binding_id: binding.id.clone(),
            write: StepWrite::Setup(Some(tidy)),
            said,
        })
    }
}
