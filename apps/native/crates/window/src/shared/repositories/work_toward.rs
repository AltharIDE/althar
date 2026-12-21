//! The branch a project's new tasks work toward in each of its repositories, as the person changes it (ADR-093; the
//! renderer's `shared/repositories/useWorkToward.ts`): in its General settings, or beside Run, where the branch picked is
//! the project's. Shown at once, kept by the runtime, and the repositories read again either way, so one that didn't hold,
//! as a branch the remote no longer has, goes back as it was and says why where it was picked. A branch typed that the
//! remote doesn't have is made there first, from the default branch, then worked toward.

use std::collections::HashMap;
use std::rc::Rc;

use althar_client::reads::keys;
use althar_client::{Workspace, command_id};
use althar_contract::{CreateBranchPayload, Lane, SetRepositoryPayload, calls};

use crate::model::{Scope, State};

/// Why the last change didn't hold, by its repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkTowardFailed {
    pub repository_id: String,
    pub message: String,
}

#[derive(Clone, Default)]
struct Held {
    /// The person's choice while it is on its way, by repository: none for the default.
    pending: HashMap<String, Option<String>>,
    failed: Option<WorkTowardFailed>,
}

pub struct WorkToward {
    workspace: Rc<Workspace>,
    scope: Scope,
    project_id: String,
    held: State<Held>,
}

impl WorkToward {
    pub fn new(workspace: Rc<Workspace>, scope: &Scope, project_id: &str) -> WorkToward {
        WorkToward {
            workspace,
            scope: scope.clone(),
            project_id: project_id.to_owned(),
            held: State::new(Held::default(), scope),
        }
    }

    /// The branch to show for a repository: the person's choice while it is on its way, else the one kept; none for the
    /// default.
    pub fn shown(&self, repository_id: &str, kept: Option<&str>) -> Option<String> {
        self.held
            .read(|held| match held.pending.get(repository_id) {
                Some(pending) => pending.clone(),
                None => kept.map(str::to_owned),
            })
    }

    /// Why the last change didn't hold, by its repository.
    pub fn failed(&self) -> Option<WorkTowardFailed> {
        self.held.get().failed.clone()
    }

    pub fn change(&self, repository_id: &str, branch: Option<&str>) {
        self.keep(repository_id, branch.map(str::to_owned), false);
    }

    /// Makes the branch on the remote, then works toward it.
    pub fn create(&self, repository_id: &str, branch: &str) {
        self.keep(repository_id, Some(branch.to_owned()), true);
    }

    fn keep(&self, repository_id: &str, branch: Option<String>, made: bool) {
        self.held.update(|held| {
            held.failed = None;
            held.pending
                .insert(repository_id.to_owned(), branch.clone());
        });
        let (workspace, held, project_id, repository_id) = (
            self.workspace.clone(),
            self.held.clone(),
            self.project_id.clone(),
            repository_id.to_owned(),
        );
        self.scope.detach(async move {
            let calls = workspace.calls();
            let named = if made {
                let branch = branch.clone().unwrap_or_default();
                calls
                    .call::<calls::CreateBranch>(CreateBranchPayload {
                        branch,
                        command_id: command_id(),
                        project_id: project_id.clone(),
                        repository_id: repository_id.clone(),
                        ..Default::default()
                    })
                    .await
                    .map(Some)
            } else {
                Ok(branch)
            };
            let kept = match named {
                Ok(named) => {
                    calls
                        .call::<calls::SetRepository>(SetRepositoryPayload {
                            project_id: project_id.clone(),
                            repository_id: repository_id.clone(),
                            work_toward: Some(named),
                            command_id: command_id(),
                            ..Default::default()
                        })
                        .await
                }
                Err(failure) => Err(failure),
            };
            if let Err(failure) = kept {
                held.update(|held| {
                    held.failed = Some(WorkTowardFailed {
                        repository_id: repository_id.clone(),
                        message: failure.words(),
                    });
                });
            }
            let _ = workspace
                .reads()
                .fetch(&keys::repositories(&project_id), Lane::Immediate)
                .await;
            held.update(|held| {
                held.pending.remove(&repository_id);
            });
        });
    }
}
