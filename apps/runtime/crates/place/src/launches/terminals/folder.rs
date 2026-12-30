//! Where a terminal opens (`terminalFolder`, packages/runtime/src/workspace/launches/launches.ts): beside a run, in the
//! folder it runs in; else in the task's worktree, or the project's repository.

use std::path::Path;

use althar_agents::system::Variables;
use althar_kit::errors::LaunchRefusedWhy;
use althar_rt_store::{ActError, Lane, ReadError};
use futures_util::future::BoxFuture;
use rusqlite::Connection;

use super::{Opens, PlacesTerminals, ToOpen};
use crate::launches::Launches;
use crate::launches::places::refused;
use crate::launches::run_process::COMPOSE;
use crate::launches::starting::on_worker;
use crate::projects::on_disk;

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
            if on_disk(move || folder.exists()).await? {
                return Ok(Opens {
                    path: run.folder.clone(),
                    at: run.at.clone(),
                    env: self.told_in(run.task_id.as_deref(), &run.folder).await?,
                });
            }
        }
        let task_id = asked.task_id.as_deref();
        if let Some(id) = asked.task_id.clone() {
            let read = move |connection: &Connection| on_worker(connection, &id);
            if self.0.parts.reads.run(Lane::Interactive, read).await? {
                return Err(ActError::owed("a terminal on a worker"));
            }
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
        })
    }
}
