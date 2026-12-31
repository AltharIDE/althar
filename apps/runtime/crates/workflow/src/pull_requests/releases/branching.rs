//! `create_branch` (`createBranch`, packages/runtime/src/workflow/pullRequests/coordinatorReleases.ts; ADR-093): a branch made on
//! the code host from a branch, a tag or a commit, on the person's word: release/0.8.0 from main, or from v0.7.0. Pushed by
//! Althar from the person's clone, never forced, so a branch there already is never moved: one at that commit is done, one
//! elsewhere refused.

use std::path::PathBuf;
use std::sync::Arc;

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::{CodeHost, Repository};
use althar_git::redact::redacted;
use althar_git::remotes::{BranchOn, PUSHED, Push};
use althar_git::sign_in::Target;
use althar_kit::js::{patterns, trim};
use althar_record::fields;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_store::reads::rows;
use althar_rt_store::{Lane, ReadError};
use futures_util::future::BoxFuture;

use super::super::acting::refused;
use super::super::places::{Projects, says};
use super::asked::{Wanted, done, fresh};
use super::sha;
use super::steps::{Known, meant};
use crate::changes::Changes;
use crate::errands::taking::{Answer, Fresh, NotTaken, Now, Sending, Takes};
use crate::failed::Failed;

patterns! {
    BRANCH = new(r"^[A-Za-z0-9._/-]+$");
    A_COMMIT = any_case(r"^[0-9a-f]{7,64}$");
}

/// A name git takes for a branch, and never one read as an option.
pub(super) fn branch_name(asked: &str) -> Result<String, Failed> {
    let name = trim(asked);
    let name = name.strip_prefix("refs/heads/").unwrap_or(name);
    let is_out = name.starts_with('-') || name.contains("..") || name.ends_with('/');
    if BRANCH.test(name) && !is_out {
        return Ok(name.to_owned());
    }
    refused(format!("`{asked}` isn't a name git takes for a branch."))
}

/// The project's repositories that are on this computer, each with its clone.
fn clones(
    connection: &Connection,
    (project_id, device_id): (&str, &str),
) -> Result<Vec<Known>, ReadError> {
    rows(
        connection,
        "SELECT b.slug, b.display_name, l.path FROM repository_bindings b
          JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?2
          WHERE b.project_id = ?1 AND b.detached_at IS NULL ORDER BY b.created_at, b.rowid",
        [project_id, device_id],
        |row| {
            Ok(Known {
                slug: row.get(0)?,
                name: row.get(1)?,
                at: row.get(2)?,
            })
        },
    )
}

struct Branching {
    projects: Projects,
    changes: Changes,
    project_id: String,
    host: Arc<dyn CodeHost>,
    repository: Repository,
    /// The person's clone, which it is pushed from.
    clone: PathBuf,
    branch: String,
    from: String,
    /// As git reaches the repository, signed in as Althar: what a push goes by.
    target: Target,
}

impl Branching {
    fn place(&self) -> String {
        self.repository.path.join("/")
    }

    /// Where what it starts from is kept here until it is pushed.
    fn start(&self) -> String {
        format!("refs/althar/start/{}", self.branch)
    }

    async fn forget(&self, kept: &str) {
        let forgetting = self
            .projects
            .git
            .git(&self.clone, ["update-ref", "-d", kept]);
        if let Err(failed) = forgetting.await {
            tracing::debug!(error = %failed, "Could not take away what a branch was made from");
        }
    }

    /// Where `from` is, fetched here: a commit, else a branch, else a tag; none where the repository has none by that name. What
    /// an earlier read left is never taken for it, as the TypeScript takes it where nothing could be fetched.
    async fn start_of(&self) -> Option<String> {
        let (git, clone, target, from) =
            (&self.projects.git, &self.clone, &self.target, &self.from);
        let start = self.start();
        let first = async |name: &str| {
            let found = git.commits_of(clone, &[name]).await;
            found.into_iter().next().flatten()
        };
        if A_COMMIT.test(from) {
            if let Some(here) = first(from).await {
                return Some(here);
            }
            let spec = [format!("+{from}:{start}")];
            if !git.fetch_specs(clone, target, &spec).await {
                return None;
            }
        } else if git.fetch_into(clone, target, from, &start).await.is_none() {
            let spec = [format!("+refs/tags/{from}:{start}")];
            if !git.fetch_specs(clone, target, &spec).await {
                return None;
            }
        }
        first(&start).await
    }

    async fn look(&self) -> Result<Fresh, Failed> {
        let (place, branch, from) = (self.place(), &self.branch, &self.from);
        let there = self
            .projects
            .git
            .branch_on(&self.clone, &self.target, branch);
        let there = match there.await {
            BranchOn::Unasked => {
                return refused(format!(
                    "Althar couldn't reach {place} to read its branches. Try again."
                ));
            }
            BranchOn::NotThere => None,
            BranchOn::At(commit) => Some(commit),
        };
        let Some(commit) = self.start_of().await else {
            return refused(format!("{place} has no branch, tag or commit {from}."));
        };
        let on = sha(&commit);
        let head = Some(commit.clone());
        match there {
            None => Ok(Fresh {
                head,
                ..fresh(Now::Absent)
            }),
            Some(there) => {
                self.forget(&self.start()).await;
                if there == commit {
                    return Ok(Fresh {
                        head,
                        ..done(format!("{place} has {branch} on {on} already."))
                    });
                }
                refused(format!(
                    "{place} has a branch {branch} already, on {}, not on {from} ({on}). Althar never moves a branch that is there: tell the person.",
                    sha(&there)
                ))
            }
        }
    }

    /// Pushes it, only where there is no such branch, checked by the host as it takes the push (an empty lease): one made there
    /// meanwhile, even behind this commit, stays as it is, and this push is refused.
    async fn push(&self, commit: &str) -> Result<(), ConnectorFailed> {
        let (git, branch, place) = (&self.projects.git, &self.branch, self.place());
        let push = Push {
            commit: Some(commit),
            lease: Some(""),
            onto: None,
        };
        let pushed = git.push_to(&self.clone, &self.target, branch, push).await;
        let Err(failed) = pushed else {
            return Ok(());
        };
        let not = |reason, words| ConnectorFailed::new(self.host.product(), reason, words);
        // Where the host has it now: it took the push though its answer was lost, or someone made it meanwhile; otherwise a hook
        // or the host's rules refused it.
        match git.branch_on(&self.clone, &self.target, branch).await {
            BranchOn::At(there) if there == commit => Ok(()),
            BranchOn::At(_) => {
                let words = format!(
                    "{place} has a branch {branch} now, made while Althar was making it. Althar never moves a branch that is there: tell the person."
                );
                Err(not(Reason::Rejected, words))
            }
            now => {
                let said = trim(&failed.stderr);
                let said = match said.is_empty() {
                    true => failed.to_string(),
                    false => said.to_owned(),
                };
                let reason = match now {
                    BranchOn::Unasked => Reason::Unreachable,
                    _ => Reason::Rejected,
                };
                let words = format!("{place} didn't take {branch}: {}", redacted(&said));
                Err(not(reason, words))
            }
        }
    }
}

impl Takes for Branching {
    fn read(&mut self) -> BoxFuture<'_, Result<Fresh, Failed>> {
        Box::pin(self.look())
    }

    fn act<'a>(
        &'a mut self,
        fresh: &'a Fresh,
        sending: Sending<'a>,
    ) -> BoxFuture<'a, Result<Answer, NotTaken>> {
        Box::pin(async {
            let commit = fresh.head.clone().unwrap_or_default();
            let (branch, from, place) = (&self.branch, &self.from, self.place());
            let calling = async {
                self.push(&commit).await?;
                let on = sha(&commit);
                Ok(Answer::Done(format!(
                    "Made {branch} on {place}, from {from} at {on}. Tasks work toward it with toward: {branch}; the person can make it the project's Work toward in its settings."
                )))
            };
            let taken = sending.send(Box::new(|_| Ok(())), calling).await;
            self.forget(&self.start()).await;
            if taken.is_ok() {
                self.forget(&format!("{PUSHED}{branch}")).await;
                let git = &self.projects.git;
                git.fetch_branch(&self.clone, branch, "origin").await;
                self.changes.host_moved(&self.project_id);
            }
            taken
        })
    }
}

impl Projects {
    pub(super) async fn create_branch(
        &self,
        changes: &Changes,
        project_id: &str,
        given: &Json,
    ) -> Result<Wanted, Failed> {
        let branch = branch_name(given.text_of("branch").unwrap_or_default())?;
        let named = given.text_of("repository");
        let (host, repository) = self.repository_of(project_id, named).await?;
        let (project, device) = (project_id.to_owned(), self.instance.device_id.clone());
        let read = move |connection: &Connection| clones(connection, (&project, &device));
        let all = self.reads.run(Lane::Background, read).await?;
        let clone = meant(all, named, &repository)?.at;
        let from = given
            .text_of("from")
            .map(trim)
            .filter(|from| !from.is_empty());
        let from = from.unwrap_or(&repository.default_branch).to_owned();
        if from.starts_with('-') {
            return refused(format!("`{from}` isn't a branch, a tag or a commit."));
        }
        let target = host.push_target(&repository).await.map_err(says)?;
        Ok(Wanted {
            target: format!("{} branch {branch}", repository.path.join("/")),
            branch: None,
            request: fields! { "branch" => branch.as_str(), "from" => from.as_str() },
            recurs: false,
            by: Box::new(Branching {
                projects: self.clone(),
                changes: changes.clone(),
                project_id: project_id.to_owned(),
                host,
                repository,
                clone: clone.into(),
                branch,
                from,
                target: Target {
                    url: target.url,
                    header: target.header.map(|header| header.told().to_owned()),
                },
            }),
        })
    }
}
