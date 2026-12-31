//! `push_tag` (`pushTag`, packages/runtime/src/workflow/pullRequests/coordinatorReleases.ts): a commit tagged on the code host, a
//! tag moved, or one deleted, on the person's word: the commit their words name, or the default branch's head where they name
//! none. Read first: a tag on that commit already is done; one on another commit is refused unless they asked to move it.

use std::sync::Arc;

use althar_connectors::code_hosts::releases::NewTag;
use althar_connectors::model::{ChangeState, CodeHost, Repository};
use althar_kit::js::trim;
use althar_record::fields;
use althar_record::json::Json;
use futures_util::future::BoxFuture;

use super::super::acting::refused;
use super::super::places::{Projects, says};
use super::asked::{Wanted, done, fresh, half_done, told, waiting};
use super::{sha, tag_name};
use crate::changes::Changes;
use crate::errands::taking::{Answer, Fresh, NotTaken, Now, Sending, Takes};
use crate::failed::Failed;

/// What is asked of a tag.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TagAsked<'a> {
    pub tag: &'a str,
    pub repository: Option<&'a str>,
    pub commit: Option<&'a str>,
    pub moves: bool,
    pub deletes: bool,
    /// The errand whose step it is.
    pub errand: Option<&'a str>,
}

impl<'a> TagAsked<'a> {
    pub fn of(given: &'a Json) -> Self {
        let is = |name: &str| given.get(name) == Some(&Json::Bool(true));
        Self {
            tag: given.text_of("tag").unwrap_or_default(),
            repository: given.text_of("repository"),
            commit: given.text_of("commit"),
            moves: is("move"),
            deletes: is("delete"),
            errand: given.text_of("errand"),
        }
    }
}

struct Tagging {
    projects: Projects,
    changes: Changes,
    project_id: String,
    host: Arc<dyn CodeHost>,
    repository: Repository,
    name: String,
    commit: Option<String>,
    moves: bool,
    deletes: bool,
    errand: Option<String>,
}

impl Tagging {
    fn place(&self) -> String {
        self.repository.path.join("/")
    }

    /// The commit a task's merge landed: all of the task's are in before its tag, which goes on its last merge in the tag's own
    /// repository.
    async fn landed(&self, task: &str) -> Result<Result<String, Fresh>, Failed> {
        let errand = self.errand.as_deref();
        let pulls = self.projects.task_pulls(&self.project_id, task, errand);
        let pulls = pulls.await?;
        let is_in = |state| state == ChangeState::Merged;
        if pulls.is_empty() || !pulls.iter().all(|one| is_in(one.change.state)) {
            let why = match pulls.len() > 1 {
                true => "Not all of the task’s pull requests have merged yet.",
                false => "The task’s pull request has not merged yet.",
            };
            return Ok(Err(waiting(why.to_owned())));
        }
        let mut last = pulls.into_iter().rev();
        let its = last.find(|one| one.is_on(self.host.as_ref(), &self.repository));
        let Some(its) = its else {
            return refused(
                "The task’s pull request belongs to another repository. Name that repository for the tag."
                    .to_owned(),
            );
        };
        match its.change.merge_commit.flatten() {
            Some(commit) => Ok(Ok(commit)),
            None => refused(
                "The code host has not identified this pull request’s landed commit. No tag was pushed; read the pull request again."
                    .to_owned(),
            ),
        }
    }

    async fn look(&self) -> Result<Fresh, Failed> {
        let (host, repository, name) = (&self.host, &self.repository, &self.name);
        let now = host.tag(repository, name).await.map_err(says)?;
        if self.deletes {
            return Ok(match now {
                None => done(format!(
                    "{name} isn’t on {}: there is nothing to delete.",
                    self.place()
                )),
                Some(now) => Fresh {
                    head: Some(now.commit),
                    ..fresh(Now::Absent)
                },
            });
        }
        let task = self.commit.as_deref();
        let task = task.and_then(|commit| commit.strip_prefix("task:"));
        let commit = match task {
            Some(task) => match self.landed(task).await? {
                Ok(commit) => commit,
                Err(not_yet) => return Ok(not_yet),
            },
            None => {
                let named = self.commit.as_ref().unwrap_or(&repository.default_branch);
                host.commit_of(repository, named).await.map_err(says)?
            }
        };
        let head = Some(commit.clone());
        Ok(match now {
            Some(now) if now.commit == commit => Fresh {
                head,
                ..done(format!("{name} is on {} already.", sha(&commit)))
            },
            Some(now) if !self.moves => {
                return refused(format!(
                    "{name} is on {} already, not on {}. Moving a tag must be asked for, since people and CI may have read it there: tell the person, and move it only on their word (move).",
                    sha(&now.commit),
                    sha(&commit)
                ));
            }
            // Where it was is proof it wasn't moved: a lost answer is tried again.
            _ => Fresh {
                head,
                ..fresh(Now::Absent)
            },
        })
    }
}

impl Takes for Tagging {
    fn read(&mut self) -> BoxFuture<'_, Result<Fresh, Failed>> {
        Box::pin(self.look())
    }

    fn act<'a>(
        &'a mut self,
        fresh: &'a Fresh,
        sending: Sending<'a>,
    ) -> BoxFuture<'a, Result<Answer, NotTaken>> {
        Box::pin(async {
            let (host, repository, name) = (&self.host, &self.repository, &self.name);
            let place = self.place();
            let calling = async {
                if self.deletes {
                    let gone = host.delete_tag(repository, name).await;
                    gone.map_err(told)?;
                    return Ok(Answer::Done(format!(
                        "Deleted the tag {name} from {place}."
                    )));
                }
                let tag = NewTag {
                    name: name.clone(),
                    commit: fresh.head.clone().unwrap_or_default(),
                    moves: self.moves,
                };
                let pushed = host.push_tag(repository, &tag).await;
                // Moving is deleting then making it on some hosts: refused half way, it may have changed, and is read back.
                let tag = pushed.map_err(if self.moves { half_done } else { told })?;
                let (did, to) = match self.moves {
                    true => ("Moved", "to"),
                    false => ("Pushed", "on"),
                };
                let at = tag.url.map_or_else(String::new, |url| format!(" ({url})"));
                let on = sha(&tag.commit);
                Ok(Answer::Done(format!(
                    "{did} the tag {name} {to} {on} on {place}{at}. Whatever the repository's CI does with a tag starts now: read_release shows its runs."
                )))
            };
            let taken = sending.send(Box::new(|_| Ok(())), calling).await;
            if taken.is_ok() {
                self.changes.host_moved(&self.project_id);
            }
            taken
        })
    }
}

impl Projects {
    /// The tag Althar makes on the code host, on the person's word: the coordinator's `push_tag`, and a lead's where it has no
    /// tag of its own to push, or takes an errand's step (ADR-081, a lead's tag).
    pub(crate) async fn tag_on_host(
        &self,
        changes: &Changes,
        project_id: &str,
        asked: TagAsked<'_>,
    ) -> Result<Wanted, Failed> {
        let name = tag_name(asked.tag)?;
        let (host, repository) = self.repository_of(project_id, asked.repository).await?;
        let commit = asked.commit.map(trim).filter(|commit| !commit.is_empty());
        if asked.deletes && (asked.moves || commit.is_some()) {
            return refused(
                "Deleting a tag takes no commit, and doesn’t move it: ask for one of them."
                    .to_owned(),
            );
        }
        let request = fields! {
            "tag" => name.as_str(),
            "commit" if commit,
            "move" if asked.moves.then_some(true),
            "delete" if asked.deletes.then_some(true),
        };
        Ok(Wanted {
            target: format!("{} tag {name}", repository.path.join("/")),
            branch: None,
            request,
            recurs: true,
            by: Box::new(Tagging {
                projects: self.clone(),
                changes: changes.clone(),
                project_id: project_id.to_owned(),
                host,
                repository,
                name,
                commit: commit.map(str::to_owned),
                moves: asked.moves,
                deletes: asked.deletes,
                errand: asked.errand.map(str::to_owned),
            }),
        })
    }
}
