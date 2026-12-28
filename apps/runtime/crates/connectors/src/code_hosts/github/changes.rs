//! Pull requests as one is read, found, opened, edited, closed and brought up to date.

use serde_json::{Value, json};

use super::answers::{Behind, PullAnswer};
use super::{GitHub, PRODUCT};
use crate::code_hosts::branch_copy::{BranchAt, CopyMerge, CopyMerged};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::{Num, fields};
use crate::model::{
    BranchUpdate, ChangeEdit, ChangeRequest, ChangeState, ChangeToReview, NewChange, PULL_REQUEST,
    PushTarget, Repository, merged_for_good, not_open, still_open,
};
use crate::products::escapes::{branch_path, encode_component};
use crate::secret::Secret;

althar_kit::js::patterns! {
    /// GitHub's refusal of a second pull request from a branch.
    ALREADY_THERE = any_case(r"already exists");
    /// Its refusal of an update that would conflict.
    CONFLICTS = any_case(r"merge conflict");
    /// Its refusal of one whose branch moved.
    MOVED = any_case(r"expected head sha|head sha didn");
}

/// A branch as a pull request's head names it: with its owner, the fork's where it is on one.
fn head_of(repository: &Repository, source: &str, from: Option<&Repository>) -> String {
    let owner = from.unwrap_or(repository).path.first();
    format!("{}:{source}", owner.map_or("", String::as_str))
}

impl GitHub {
    async fn read_pull(&self, at: &str) -> Result<ChangeRequest, ConnectorFailed> {
        let pull: PullAnswer = self.http.get(at).await?;
        Ok(pull.change())
    }

    async fn patch_pull(&self, at: &str, edit: Value) -> Result<ChangeRequest, ConnectorFailed> {
        let pull: PullAnswer = self.http.json("PATCH", at, Some(&edit)).await?;
        Ok(pull.change())
    }

    pub(super) async fn find_changes(
        &self,
        repository: &Repository,
        source: &str,
        from: Option<&Repository>,
    ) -> Result<Vec<ChangeRequest>, ConnectorFailed> {
        let head = encode_component(&head_of(repository, source, from));
        let at = self.repo(&repository.path);
        let at = format!("{at}/pulls?state=open&head={head}");
        let pulls: Vec<PullAnswer> = self.http.get(&at).await?;
        Ok(pulls.iter().map(PullAnswer::change).collect())
    }

    pub(super) async fn find_change(
        &self,
        repository: &Repository,
        source: &str,
        from: Option<&Repository>,
    ) -> Result<Option<ChangeRequest>, ConnectorFailed> {
        let found = self.find_changes(repository, source, from).await?;
        Ok(found.into_iter().next())
    }

    pub(super) async fn open_change(
        &self,
        repository: &Repository,
        change: &NewChange,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let from = change.from.as_ref();
        let head = match from {
            None => change.source.clone(),
            Some(_) => head_of(repository, &change.source, from),
        };
        let body = json!({
            "title": change.title,
            "body": change.body,
            "head": head,
            "base": change.target,
            "draft": change.draft,
        });
        let at = format!("{}/pulls", self.repo(&repository.path));
        match self.http.json::<PullAnswer>("POST", &at, Some(&body)).await {
            Ok(pull) => Ok(pull.change()),
            // One already open from the branch is the one: adopted, not duplicated.
            Err(refused)
                if refused.reason == Reason::Rejected && ALREADY_THERE.test(&refused.message) =>
            {
                let found = self.find_change(repository, &change.source, from).await?;
                found.ok_or(refused)
            }
            Err(refused) => Err(refused),
        }
    }

    pub(super) async fn change(
        &self,
        repository: &Repository,
        number: Num,
        queue: bool,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let pull: PullAnswer = self.http.cached(&self.pull(repository, number)).await?;
        let change = pull.change();
        if !queue || change.state != ChangeState::Open {
            return Ok(change);
        }
        self.with_queue(repository, change).await
    }

    pub(super) async fn mark_ready(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let ready = "mutation($id: ID!) { markPullRequestReadyForReview(input: { pullRequestId: $id }) { pullRequest { id } } }";
        self.mutate(ready, json!({ "id": change.id })).await?;
        self.read_pull(&self.pull(repository, change.number)).await
    }

    pub(super) async fn close_change(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let at = self.pull(repository, change.number);
        let now: PullAnswer = self.http.get(&at).await?;
        if now.state != "open" {
            return Ok(now.change());
        }
        self.patch_pull(&at, json!({ "state": "closed" })).await
    }

    pub(super) async fn reopen_change(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let at = self.pull(repository, change.number);
        let now: PullAnswer = self.http.get(&at).await?;
        let seen = now.change();
        if now.state == "open" {
            return Ok(seen);
        }
        if seen.state == ChangeState::Merged {
            return Err(merged_for_good(PRODUCT, PULL_REQUEST, change.number));
        }
        self.patch_pull(&at, json!({ "state": "open" })).await
    }

    /// Only what is given is sent: GitHub leaves the rest as it is.
    pub(super) async fn edit_change(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
        edit: &ChangeEdit,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let given = |text: &Option<String>| text.as_ref().map(|text| json!(text));
        let edit = fields([
            ("title", given(&edit.title)),
            ("body", given(&edit.body)),
            ("base", given(&edit.base)),
        ]);
        let at = self.pull(repository, change.number);
        self.patch_pull(&at, edit).await
    }

    pub(super) async fn delete_branch(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<(), ConnectorFailed> {
        let at = self.pull(repository, change.number);
        let now: PullAnswer = self.http.get(&at).await?;
        if now.state == "open" {
            return Err(still_open(PRODUCT, PULL_REQUEST, change.number));
        }
        // Its branch is where its head is: a fork's, for one from a fork; a fork that is gone took it along.
        let Some(on) = now.head.repo.flatten() else {
            return Ok(());
        };
        let path: Vec<&str> = on.full_name.split('/').collect();
        let (on, branch) = (self.repo(&path), branch_path(&now.head.reference));
        let gone = format!("{on}/git/refs/heads/{branch}");
        match self.http.json::<Value>("DELETE", &gone, None).await {
            Ok(_) => Ok(()),
            // GitHub answers 422 for a branch already gone, but for the default branch, a validation or throttling too: only
            // one GitHub then says isn't there is gone, and any other refusal is said.
            Err(refused) if refused.status == Some(422) => {
                let still = format!("{on}/git/ref/heads/{branch}");
                match self.http.get::<Value>(&still).await {
                    Ok(_) => Err(refused),
                    Err(answer) if answer.reason == Reason::NotFound => Ok(()),
                    Err(answer) => Err(answer),
                }
            }
            Err(refused) => Err(refused),
        }
    }

    pub(super) async fn update_branch(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
        expected_head: &str,
    ) -> Result<BranchUpdate, ConnectorFailed> {
        let at = self.pull(repository, change.number);
        let now: PullAnswer = self.http.get(&at).await?;
        let seen = now.change();
        if seen.state != ChangeState::Open {
            return Err(not_open(PRODUCT, PULL_REQUEST, change.number, seen.state));
        }
        let head = &now.head.sha;
        // A push since the caller read it: not merged unseen. GitHub checks it too (`expected_head_sha`), for a push in
        // between.
        if head != expected_head {
            return Ok(BranchUpdate::Moved {
                head: Some(head.clone()),
            });
        }
        let compare = format!(
            "{}/compare/{}...{}",
            self.repo(&repository.path),
            encode_component(&now.base.reference),
            encode_component(head)
        );
        let compared: Behind = self.http.get(&compare).await?;
        if compared.behind_by == Num(0.0) {
            return Ok(BranchUpdate::Current);
        }
        // Its merge, not a rebase: GitHub's update-branch does either, as it is told.
        let update = json!({ "expected_head_sha": expected_head, "update_method": "merge" });
        let asked = self
            .http
            .json::<Value>("PUT", &format!("{at}/update-branch"), Some(&update))
            .await;
        if let Err(refused) = asked {
            if !matches!(refused.reason, Reason::Rejected | Reason::Forbidden) {
                return Err(refused);
            }
            if CONFLICTS.test(&refused.message) {
                // GitHub says only that it conflicts: the files are read in a copy of Althar's own, which pushes nothing.
                let files = self.files_conflicting(repository, &now).await;
                return Ok(BranchUpdate::Conflict {
                    files: files.unwrap_or_default(),
                });
            }
            if MOVED.test(&refused.message) {
                let read: PullAnswer = self.http.get(&at).await?;
                return Ok(BranchUpdate::Moved {
                    head: Some(read.head.sha),
                });
            }
            // A fork's branch that GitHub won't let the account push to: the author didn't allow maintainers to, or the fork
            // is private.
            return match seen.head_repository.flatten() {
                Some(_) => Ok(BranchUpdate::NoAccess {
                    reason: refused.message,
                }),
                None => Err(refused),
            };
        }
        // GitHub answers 202 and merges in the background: the branch may not have moved yet.
        let after: PullAnswer = self.http.get(&at).await?;
        Ok(BranchUpdate::Updated {
            head: Some(after.head.sha).filter(|after| after != head),
        })
    }

    /// The files a pull request's branch would conflict in with its base, found by merging in a copy; none where that can't
    /// be done.
    async fn files_conflicting(
        &self,
        repository: &Repository,
        now: &PullAnswer,
    ) -> Result<Vec<String>, ConnectorFailed> {
        let head = now.head.repo.iter().flatten().next();
        let head = head.map_or_else(|| repository.path.join("/"), |on| on.full_name.clone());
        let into = BranchAt {
            target: self.push_target_of(&head).await?,
            branch: now.head.reference.clone(),
        };
        let from = BranchAt {
            target: self.push_target(repository).await?,
            branch: now.base.reference.clone(),
        };
        let merge = CopyMerge {
            into,
            head: now.head.sha.clone(),
            from,
            push: false,
        };
        Ok(match self.merge_in_copy.merge(merge).await {
            CopyMerged::Conflict(files) => files,
            _ => Vec::new(),
        })
    }

    pub(super) async fn push_target(
        &self,
        repository: &Repository,
    ) -> Result<PushTarget, ConnectorFailed> {
        self.push_target_of(&repository.path.join("/")).await
    }

    async fn push_target_of(&self, path: &str) -> Result<PushTarget, ConnectorFailed> {
        let credential = self.credentials.credential().await?;
        let basic = credential.as_git_user("x-access-token");
        Ok(PushTarget {
            url: format!("{}/{path}.git", self.web),
            header: Some(Secret::new(format!("Authorization: {}", basic.told()))),
        })
    }

    pub(super) async fn change_to_review(
        &self,
        repository: &Repository,
        number: Num,
    ) -> Result<ChangeToReview, ConnectorFailed> {
        let pull: PullAnswer = self.http.get(&self.pull(repository, number)).await?;
        Ok(pull.to_review())
    }
}
