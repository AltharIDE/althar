//! Where a terminal opens (`terminalFolder`, packages/runtime/src/workspace/launches/launches.ts): beside a run, in the
//! folder it runs in; else in the task's worktree, or the project's repository.

use std::path::{Path, PathBuf};

use althar_agents::system::Variables;
use althar_kit::errors::LaunchRefusedWhy;
use althar_rt_store::{ActError, ReadError};
use futures_util::future::BoxFuture;

use super::{Opens, PlacesTerminals, There, ToOpen};
use crate::launches::Launches;
use crate::launches::places::refused;
use crate::launches::run_process::COMPOSE;
use crate::projects::on_disk;
use crate::setups::on_worker::there;

impl PlacesTerminals for Launches {
    fn place(&self, asked: &ToOpen) -> BoxFuture<'static, Result<Opens, ActError>> {
        let (this, asked) = (self.clone(), asked.clone());
        Box::pin(async move { this.terminal_folder(&asked).await })
    }

    fn while_folders_stay<'a>(
        &'a self,
        asked: &'a ToOpen,
        work: BoxFuture<'a, ()>,
    ) -> BoxFuture<'a, ()> {
        match &asked.task_id {
            None => work,
            Some(task_id) => Box::pin(self.0.parts.folders.with_folder(task_id, work)),
        }
    }

    fn is_there(&self, project_id: &str) -> BoxFuture<'static, Result<bool, ReadError>> {
        let (this, project_id) = (self.clone(), project_id.to_owned());
        Box::pin(async move { this.has_project(&project_id).await })
    }
}

impl Launches {
    async fn told_in(&self, task_id: Option<&str>, path: &Path) -> Result<Variables, ReadError> {
        let stack = match task_id {
            Some(task_id) => self.stack_in(task_id, path).await?,
            None => None,
        };
        Ok(stack.map(|stack| (COMPOSE, stack)).into_iter().collect())
    }

    async fn terminal_folder(&self, asked: &ToOpen) -> Result<Opens, ActError> {
        let run = asked.launch_id.as_deref();
        if let Some(run) = run.and_then(|id| self.0.runs.known(id)) {
            let folder = run.folder.clone();
            if run.worker_id.is_none() && on_disk(move || folder.exists()).await? {
                return Ok(Opens {
                    path: run.folder.clone(),
                    at: run.at.clone(),
                    env: self.told_in(run.task_id.as_deref(), &run.folder).await?,
                    there: None,
                });
            }
        }
        let task_id = asked.task_id.as_deref();
        // A run on a worker: its terminal opens where it runs, in its task's folder there.
        let known = run.and_then(|id| self.0.runs.known(id));
        let run = known.filter(|run| run.worker_id.is_some());
        let of_task = match &run {
            Some(run) => run.task_id.clone(),
            None => asked.task_id.clone(),
        };
        if let Some(of_task) = of_task
            && let Some(worker_id) = self.worker_of(Some(of_task.clone())).await?
        {
            let beside = run.map(|run| run.folder.clone());
            return self.opens_there(asked, of_task, worker_id, beside).await;
        }
        let project = self.project(&asked.project_id, task_id).await?;
        let Some(place) = project.places.into_iter().next() else {
            return Err(refused(match task_id {
                None => LaunchRefusedWhy::ProjectOffComputer,
                Some(_) => LaunchRefusedWhy::TaskOffComputer,
            }));
        };
        let title = self.title_of(asked.task_id.clone()).await?;
        // A finished task's folder that was removed opens in its repository's own folder, as its runs say (ADR-056).
        let binding = place.binding.clone();
        let path = on_disk(move || {
            let root = if place.root.exists() {
                &place.root
            } else {
                &place.binding.repository
            };
            place.binding.within(root)
        });
        let path = path.await?;
        Ok(Opens {
            env: self.told_in(task_id, &path).await?,
            path,
            at: title.unwrap_or(binding.name),
            there: None,
        })
    }

    /// Where a terminal of a task that works on a worker opens there: beside a run, in the repository it runs in, whose folder here
    /// is `beside`; else the task's first.
    async fn opens_there(
        &self,
        asked: &ToOpen,
        task_id: String,
        worker_id: String,
        beside: Option<PathBuf>,
    ) -> Result<Opens, ActError> {
        let project = self.project(&asked.project_id, Some(&task_id)).await?;
        let mut places = project.places;
        let is_its = |root: &Path| {
            beside
                .as_ref()
                .is_some_and(|folder| folder.starts_with(root))
        };
        let at = places.iter().position(|place| is_its(&place.root));
        if places.is_empty() {
            return Err(refused(LaunchRefusedWhy::NoWorktreeForWorker));
        }
        let place = places.swap_remove(at.unwrap_or(0));
        let title = self.title_of(Some(task_id.clone())).await?;
        let parts = &self.0.parts;
        // Nothing of the task open there: it opens as its lead's start would open it, as a command run there does.
        let how = parts
            .openings
            .for_command(&asked.project_id, &task_id, &worker_id);
        Ok(Opens {
            env: Variables::default(),
            at: title.unwrap_or(place.binding.name),
            there: Some(There {
                execution: parts.openings.execution.clone(),
                background: parts.background.clone(),
                worker_id,
                project_id: asked.project_id.clone(),
                worktree: place.root.to_string_lossy().into_owned(),
                directory: there(place.binding.within.as_deref()),
                how,
            }),
            path: place.root,
        })
    }
}
