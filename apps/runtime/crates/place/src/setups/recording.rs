//! A repository's setup as a lead records it (`record_setup`, packages/runtime/src/workspace/launches/setups.ts): the
//! files to copy and the lines each later task's folder is made ready with.

use std::path::PathBuf;

use althar_record::json::Json;
use althar_record::{Writing, fields, sql};
use althar_rt_store::ActError;
use althar_rt_store::reads::first;

use super::Setups;
use super::again::{Folder, NotSetUp, names_of, refused};
use super::clones::Stop;
use super::from_checkout::copy_into;
use crate::projects::on_disk;
use crate::projects::setup::{Recorded, Tidy, recorded_of, setup_of};
use crate::runnables;

/// What a lead gave of a setup, as its call says it.
#[derive(Clone, Debug, Default)]
pub struct Given {
    pub copy: Vec<String>,
    pub commands: Vec<String>,
    pub teardown: Vec<String>,
    /// The repository it is of, by its name or its slug, in a task of several.
    pub repository: Option<String>,
}

/// A setup a lead records, tidied, with the repository it is of and the task's folder of it.
#[derive(Clone, Debug)]
pub struct Recording {
    pub project_id: String,
    pub task_id: String,
    binding_id: String,
    /// The repository's name.
    pub name: String,
    pub tidy: Tidy,
    checkout: Option<PathBuf>,
    worktree: PathBuf,
    /// Its task's lead works on a worker: it is kept for every worker, and the workspace's own stays as it is.
    pub is_for_workers: bool,
}

/// What came of keeping a setup a lead records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    Recorded,
    /// The person's own says just that: it stays theirs.
    Theirs,
    /// It may not take the place of the one there is by itself.
    Waits,
}

impl Tidy {
    /// Its column, recorded at `at` by the lead of `task_id`.
    fn recorded_by_lead(&self, at: &str, task_id: &str) -> String {
        fields! {
            "copy" => self.copy.clone(),
            "commands" => self.commands.clone(),
            "teardown" if (!self.teardown.is_empty()).then(|| self.teardown.clone()),
            "at" => at,
            "taskId" => task_id,
        }
        .text()
    }
}

impl Recording {
    /// Keeps it as its repository's setup, in place of the one recorded before, where `may` lets it replace that one, read in
    /// the same transaction.
    pub fn keep(
        &self,
        writing: &Writing<'_>,
        actor_id: &str,
        may: impl FnOnce(Option<&Recorded>) -> bool,
    ) -> Result<Kept, ActError> {
        let before: Option<Option<String>> = writing.read::<_, ActError>(|connection| {
            let kept = "SELECT recorded_setup FROM repository_bindings WHERE id = ?1";
            Ok(first(connection, kept, [&self.binding_id], |row| {
                row.get(0)
            })?)
        })?;
        let before = recorded_of(before.flatten().as_deref());
        let theirs = before.as_ref().filter(|one| one.task_id.is_none());
        let same = |one: &Recorded| {
            let teardown = one.teardown.as_deref().unwrap_or_default();
            let Tidy {
                copy,
                commands,
                teardown: undoes,
            } = &self.tidy;
            one.copy == *copy && one.commands == *commands && teardown == *undoes
        };
        if theirs.is_some_and(same) {
            return Ok(Kept::Theirs);
        }
        if !may(before.as_ref()) {
            return Ok(Kept::Waits);
        }
        let at = writing.timestamp()?;
        writing.run(
            sql!("UPDATE repository_bindings SET recorded_setup = ?1 WHERE id = ?2"),
            (
                self.tidy.recorded_by_lead(&at, &self.task_id),
                &self.binding_id,
            ),
        )?;
        let payload = fields! {
            "repository" => self.name.as_str(),
            "copy" => self.tidy.copy.clone(),
            "commands" => self.tidy.commands.clone(),
            "teardown" => self.tidy.teardown.clone(),
        };
        let kind = "project.setup_recorded";
        runnables::record(writing, &self.project_id, actor_id, kind, payload)?;
        Ok(Kept::Recorded)
    }

    /// Keeps it as its repository's setup for its workers (ADR-103): every worker runs it in place of the repository's own. The
    /// person's own setup on the workspace is never touched by it, and what it copies isn't taken to a worker.
    pub fn keep_for_workers(&self, writing: &Writing<'_>, actor_id: &str) -> Result<(), ActError> {
        let tidy = Tidy {
            copy: Vec::new(),
            ..self.tidy.clone()
        };
        let at = writing.timestamp()?;
        writing.run(
            sql!("UPDATE repository_bindings SET worker_setup = ?1 WHERE id = ?2"),
            (tidy.recorded_by_lead(&at, &self.task_id), &self.binding_id),
        )?;
        let payload = fields! {
            "repository" => self.name.as_str(),
            "commands" => tidy.commands,
            "teardown" => tidy.teardown,
        };
        let kind = "project.worker_setup_recorded";
        runnables::record(writing, &self.project_id, actor_id, kind, payload)
    }

    /// It, as a change to the project's settings gives it.
    pub fn change(&self) -> Json {
        let setup = fields! {
            "copy" => self.tidy.copy.clone(),
            "commands" => self.tidy.commands.clone(),
            "teardown" => self.tidy.teardown.clone(),
        };
        fields! { "setup" => Json::Fields(vec![(self.name.clone(), setup)]) }
    }
}

impl Setups {
    /// Reads what a task's lead records, and what it is of: refused, in words for it, where it can't be kept.
    pub async fn recording(&self, task_id: &str, given: Given) -> Result<Recording, NotSetUp> {
        let tidy = match setup_of(&given.copy, &given.commands, &given.teardown) {
            Ok(tidy) => tidy,
            Err(why) => return refused(why),
        };
        let mut found = self.again_of(task_id, given.repository.as_deref()).await?;
        let some = !found.is_empty();
        // Local, the person's checkout was ready before the task: what it needed isn't what a new worktree needs.
        found.retain(|one| one.folder != Folder::Checkout);
        if found.len() > 1 {
            return refused(format!(
                "Say which repository it is for, as repository: {}.",
                names_of(&found)
            ));
        }
        let Some(one) = found.pop() else {
            return refused(match some {
                true => {
                    "The task works Local, in the person's own checkout, which they set up themselves: there is no setup to record from it."
                }
                false => {
                    "The task's worktree isn't on this computer, so Althar can't record its setup. Tell the person."
                }
            });
        };
        Ok(Recording {
            is_for_workers: self.works_away(task_id).await?,
            project_id: one.unset.project_id,
            task_id: task_id.to_owned(),
            binding_id: one.binding_id,
            name: one.unset.name,
            tidy,
            checkout: one.unset.checkout,
            worktree: one.unset.worktree,
        })
    }

    /// Copies the files a setup names from the person's checkout into the folder of the task whose lead recorded it, once it
    /// is kept: what it says of each.
    pub async fn bring(&self, recording: &Recording) -> Result<Vec<String>, ActError> {
        let (checkout, worktree) = (recording.checkout.clone(), recording.worktree.clone());
        let copy = recording.tidy.copy.clone();
        let taking = move || copy_into(checkout.as_deref(), &worktree, &copy, &Stop::new(false));
        Ok(on_disk(taking).await?.said)
    }

    /// The same, of the setups a task's lead asked the person for, once they said yes: by each repository's name, the files.
    /// Away from the press, and never failing: the lead has them where it finds them.
    pub fn bring_agreed(&self, task_id: &str, agreed: Vec<(String, Vec<String>)>) {
        let (setups, task_id) = (self.clone(), task_id.to_owned());
        let work = async move {
            for (name, copy) in agreed {
                let given = Given {
                    copy,
                    repository: Some(name),
                    ..Given::default()
                };
                let brought = async {
                    let recording = setups.recording(&task_id, given).await?;
                    Ok::<_, NotSetUp>(setups.bring(&recording).await?)
                };
                match brought.await {
                    Ok(said) => tracing::debug!(
                        files = said.len(),
                        "Files a setup copies were brought to its task"
                    ),
                    Err(error) => {
                        tracing::warn!(?error, "Could not copy the files of a setup to its task");
                    }
                }
            }
        };
        let (background, scope) = (&self.0.background, &self.0.scope);
        background.fork("Setups.bring", scope, work);
    }
}
