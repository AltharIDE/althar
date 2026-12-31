//! What has become of a tag (`tagNow`): done only where the tag is on the commit the step asks for, as push_tag proves it: a
//! task's landed merge commit, once the host says which; a commit or branch named; or, named none, the default branch's head.
//! An errand kept by an older version as "tag it once <task> merged", naming no commit, asks for that merge's commit. Ended where
//! the tag is on another commit than a fixed one asked for (push_tag would refuse to move it), or the merge it waits for was
//! closed. Met where it isn't tagged and every wait is a merge of a task whose pull request merged.

use althar_connectors::model::{ChangeState, CodeHost, Repository};
use althar_kit::js::{patterns, trim};
use althar_rt_place::errands::labels::NoteLink;
use serde_json::Value;

use super::super::places::{Projects, says};
use super::super::task_pulls::Pulled;
use super::{At, MERGED, Stands, happened, kind_of, pull_said, short, word};
use crate::errands::watched::WATCHED;
use crate::failed::Failed;

patterns! {
    A_COMMIT = any_case(r"^[0-9a-f]{7,64}$");
}

fn is_merge(wait: &Value) -> bool {
    MERGED.contains(&kind_of(wait).as_str())
}

impl Projects {
    /// A task's merge in this tag's repository, once all the task's pull requests are in: the last, where it has several there.
    async fn landed(
        &self,
        at: At<'_>,
        task_id: &str,
        (host, repository): (&dyn CodeHost, &Repository),
    ) -> Option<Pulled> {
        let pulls = self.pulls_of(at, task_id).await;
        if pulls
            .iter()
            .any(|one| one.change.state != ChangeState::Merged)
        {
            return None;
        }
        let mut last = pulls.into_iter().rev();
        last.find(|one| one.is_on(host, repository))
    }

    /// The commit a task's merge landed: none until the host says which, as push_tag refuses to guess.
    async fn landed_commit(
        &self,
        at: At<'_>,
        task: &str,
        on: (&dyn CodeHost, &Repository),
    ) -> Result<Option<String>, Failed> {
        let Some(id) = self.task_of(at.project_id, Some(task)).await? else {
            return Ok(None);
        };
        let landed = self.landed(at, &id, on).await;
        Ok(landed.and_then(|one| one.change.merge_commit.flatten()))
    }

    pub(super) async fn tag_now(&self, at: At<'_>) -> Result<Stands, Failed> {
        let request = &at.step.said.request;
        let is = |field: &str| request.get(field) == Some(&Value::Bool(true));
        let name = request.get("tag").and_then(Value::as_str);
        // Moving or deleting a tag can't be told from the tag being there.
        let Some(name) = name.filter(|_| !is("move") && !is("delete")) else {
            return Ok(Stands::Not);
        };
        let place = at.step.said.target.split(" tag ").next();
        let (host, repository) = self.repository_of(at.project_id, place).await?;
        let on = (host.as_ref(), &repository);
        let named = request.get("commit").and_then(Value::as_str).map(trim);
        let named = named.filter(|commit| !commit.is_empty());
        let waits = &at.step.waits;
        if let Some(tag) = host.tag(&repository, name).await.map_err(says)? {
            let is_legacy =
                |wait: &&Value| is_merge(wait) && !WATCHED.contains(&word(wait, "kind"));
            let legacy = waits.iter().find(is_legacy).filter(|_| named.is_none());
            let wanted = match (named, legacy) {
                (Some(task), _) if task.starts_with("task:") => {
                    self.landed_commit(at, task, on).await?
                }
                (Some(named), _) => Some(host.commit_of(&repository, named).await.map_err(says)?),
                (None, Some(wait)) => self.landed_commit(at, word(wait, "target"), on).await?,
                (None, None) => {
                    let head = host.commit_of(&repository, &repository.default_branch);
                    Some(head.await.map_err(says)?)
                }
            };
            // One Althar can't tell yet: not what was asked for, and the step stays.
            let Some(wanted) = wanted else {
                return Ok(Stands::Not);
            };
            let label = name.to_owned();
            let link = tag.url.map(|url| NoteLink { label, url });
            let links = link.into_iter().collect();
            if tag.commit == wanted {
                return Ok(Stands::Done(happened(
                    format!("{name} is tagged already"),
                    links,
                )));
            }
            // On another commit than one that doesn't move: push_tag won't move it unasked, so the step can't go on as it is.
            let is_fixed = |named: &str| named.starts_with("task:") || A_COMMIT.test(named);
            if named.is_some_and(is_fixed) || legacy.is_some() {
                let (there, wanted) = (short(&tag.commit), short(&wanted));
                let said = format!("{name} is on {there} already, not on {wanted}");
                let can = "Ask to move it, if it belongs there.";
                return Ok(Stands::Ended(happened(said, links), can));
            }
            return Ok(Stands::Not);
        }
        // The merge it waits for won't come: its pull request was closed.
        for wait in waits.iter().filter(|wait| is_merge(wait)) {
            let task = self.task_of(at.project_id, Some(word(wait, "target")));
            let pulls = match task.await? {
                None => Vec::new(),
                Some(task) => self.pulls_of(at, &task).await,
            };
            let closed = |one: &&Pulled| one.change.state == ChangeState::Closed;
            if let Some(pull) = pulls.iter().find(closed) {
                let link = pull_said(&pull.change);
                let said = format!("{} was closed without merging", link.label);
                let can = "Ask again once it merges.";
                return Ok(Stands::Ended(happened(said, vec![link]), can));
            }
        }
        if !waits.iter().all(is_merge) {
            return Ok(Stands::Not);
        }
        let mut seen = Stands::Not;
        for wait in waits {
            let task = self.task_of(at.project_id, Some(word(wait, "target")));
            let landed = match task.await? {
                None => None,
                Some(task) => self.landed(at, &task, on).await,
            };
            let Some(pull) = landed else {
                return Ok(Stands::Not);
            };
            let link = pull_said(&pull.change);
            seen = Stands::Met(happened(format!("{} merged", link.label), vec![link]));
        }
        Ok(seen)
    }
}
