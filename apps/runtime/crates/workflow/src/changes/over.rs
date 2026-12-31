//! What a run's end asks of its task's changes (`endFor`, `hostFor`, `unshipped`, `nothingBuilt`, `holds`, `opensNext`,
//! packages/runtime/src/workflow/changes/changes.ts): how the task ends, what it has in no pull request yet, and that its next
//! is on its way.

use althar_git::Git;
use althar_rt_place::code_hosts::recorded_remotes::RemotesOf;
use althar_rt_read::standing::built_nothing;
use althar_rt_read::standing::line::minding::OpeningNext;
use althar_rt_read::thread::{end_of, host_of};
use althar_rt_store::{Lane, ReadError};

use super::Changes;
use super::records::seen_of;
use super::turns::Listening;
use crate::failed::Failed;

/// A repository of a task with work in no pull request yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Unshipped {
    pub folder_id: String,
    /// When its last pull request opened, or was last pushed to by Althar.
    pub opened_at: Option<String>,
}

impl Listening {
    /// How a task ends where its plan doesn't say, by its repositories' remotes as they are recorded, or, `afresh`, as git has
    /// them now: one added since the repository was is where it ends.
    pub(super) async fn end_for(
        &self,
        (project_id, task_id): (&str, &str),
        afresh: bool,
    ) -> Result<Option<String>, ReadError> {
        if afresh {
            let of = RemotesOf::Task(task_id.to_owned());
            self.remotes.refresh(of, None).await;
        }
        let of = (project_id.to_owned(), task_id.to_owned());
        let ending = self
            .queries
            .read_afresh(Lane::Interactive, move |connection, reading| {
                end_of(connection, reading, (&of.0, &of.1))
            });
        ending.await
    }
}

impl Changes {
    /// The git its repositories are read with.
    pub(crate) fn git(&self) -> &Git {
        &self.0.listening.git
    }

    /// How a task ends where its plan doesn't say ([`Listening::end_for`]): its repositories' remotes read again first, or,
    /// where it isn't asked `afresh`, apart, for the next that asks.
    pub(crate) async fn end_for(
        &self,
        of: (&str, &str),
        afresh: bool,
    ) -> Result<Option<String>, ReadError> {
        if !afresh {
            self.look_at_remotes(RemotesOf::Task(of.1.to_owned()));
        }
        self.0.listening.end_for(of, afresh).await
    }

    /// The code host a project is on, by its name; none where it is on none Althar knows.
    pub(crate) async fn host_for(&self, project_id: &str) -> Result<Option<String>, ReadError> {
        let project = project_id.to_owned();
        let queries = &self.0.listening.queries;
        let host = queries.read_afresh(Lane::Interactive, move |connection, reading| {
            host_of(connection, reading, &project)
        });
        host.await
    }

    /// The repositories of a task that has a pull request with commits in none yet.
    pub(crate) async fn unshipped(&self, task_id: &str) -> Result<Vec<Unshipped>, Failed> {
        let after = self.0.listening.unshipped_of(task_id).await?;
        let after = after.into_iter().map(|one| Unshipped {
            folder_id: one.folder_id,
            opened_at: one.opened_at,
        });
        Ok(after.collect())
    }

    /// How many commits of a task's no pull request open or merged has: what its next Ship sends in one of their own.
    pub async fn commits_waiting(&self, task_id: &str) -> Result<usize, Failed> {
        let after = self.0.listening.unshipped_of(task_id).await?;
        Ok(after.iter().map(|one| one.commits.len()).sum())
    }

    /// Whether a task has a pull request, in any of its repositories, whatever became of it.
    pub(crate) async fn has_any(&self, task_id: &str) -> Result<bool, ReadError> {
        let task = task_id.to_owned();
        let seen = (self.0.listening).read(move |connection| seen_of(connection, &task));
        Ok(!seen.await?.is_empty())
    }

    /// Whether a task has nothing on any of its branches, nor changes not committed; not so where git can't say.
    pub(crate) async fn nothing_built(&self, task_id: &str) -> bool {
        let task = task_id.to_owned();
        let queries = &self.0.listening.queries;
        let built = queries.read_afresh(Lane::Interactive, move |connection, reading| {
            built_nothing(connection, reading, &task)
        });
        built.await.unwrap_or(false)
    }

    /// Whether what a task's lead committed waits for Ship, in any of its folders here.
    pub(crate) async fn holds(&self, task_id: &str) -> Result<bool, ReadError> {
        Ok(!self.0.listening.held_of(task_id).await?.is_empty())
    }

    /// A task's next pull request opens by itself, until what this gives is dropped: its card says it is under way.
    pub(crate) fn opening_next(&self, task_id: &str) -> OpeningNext {
        let reading = &self.0.listening.queries.reading;
        reading.minding.opening_next(task_id)
    }
}
