//! Pull requests on Bitbucket Data Center as one is read, found, opened, edited, declined and brought up to date. Each write is
//! at the version read, so nothing done meanwhile is written over.

use serde_json::{Value, json};

use super::answers::{Listed, PullAnswer, within};
use super::{BitbucketDataCenter, PRODUCT, key_of, place_of, slug_of};
use crate::code_hosts::branch_update::{UpdatedInCopy, update_in_copy};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::{Num, fields};
use crate::model::{
    Asked, BranchUpdate, ChangeEdit, ChangeRequest, ChangeToReview, ChangeWords, NewChange,
    PULL_REQUEST, Product, PushTarget, Repository, merged_for_good, still_open,
};
use crate::products::escapes::encode_component;

/// A repository as a pull request's ends name theirs.
fn ref_in(repository: &Repository) -> Value {
    json!({ "slug": slug_of(repository), "project": { "key": key_of(repository) } })
}

/// A pull request's reviewers, sent back with an edit of it: those left out would be taken off.
fn reviewers(now: &PullAnswer) -> Value {
    let reviewers = now.reviewers.iter().flatten();
    let reviewers = reviewers.map(|one| json!({ "user": { "name": one.user.name } }));
    reviewers.collect()
}

impl BitbucketDataCenter {
    pub(super) async fn read(
        &self,
        repository: &Repository,
        number: Num,
    ) -> Result<PullAnswer, ConnectorFailed> {
        self.http.get(&self.pull(repository, number)).await
    }

    pub(super) async fn change(
        &self,
        repository: &Repository,
        number: Num,
        queue: bool,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let at = self.pull(repository, number);
        let answer: PullAnswer = self.http.cached(&at).await?;
        let change = answer.change(repository)?;
        if !queue {
            return Ok(change);
        }
        Ok(self.with_auto_merge(repository, change).await)
    }

    pub(super) async fn find_changes(
        &self,
        repository: &Repository,
        source: &str,
        from: Option<&Repository>,
    ) -> Result<Vec<ChangeRequest>, ConnectorFailed> {
        let source = format!("refs/heads/{source}");
        // Outgoing from the repository the branch is on: a fork's, for one into the repository it was forked from.
        let at = format!(
            "{}/pull-requests?at={}&direction=OUTGOING&state=OPEN",
            self.base(from.unwrap_or(repository)),
            encode_component(&source)
        );
        let pulls: Listed<PullAnswer> = self.http.get(&at).await?;
        // Outgoing includes one from this branch to a fork's parent; only one into this repository counts.
        let ours = |one: &&PullAnswer| one.from.id == source && within(repository, &one.to);
        let ours = pulls.values.iter().filter(ours);
        ours.map(|one| one.change(repository)).collect()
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
        // One already open from the branch is the one: adopted, not duplicated.
        let from = change.from.as_ref();
        let open = self.find_change(repository, &change.source, from).await?;
        if let Some(open) = open {
            return Ok(open);
        }
        let on = ref_in(from.unwrap_or(repository));
        let body = json!({
            "title": change.title,
            "description": change.body,
            "fromRef": { "id": format!("refs/heads/{}", change.source), "repository": on },
            "toRef": {
                "id": format!("refs/heads/{}", change.target),
                "repository": ref_in(repository),
            },
            // A server older than 8.18 opens it ready.
            "draft": change.draft,
        });
        let at = format!("{}/pull-requests", self.base(repository));
        let made = self.http.json::<PullAnswer>("POST", &at, Some(&body)).await;
        match made {
            Ok(made) => made.change(repository),
            // Opened by someone else meanwhile, Data Center's 409: theirs is the one.
            Err(refused) if refused.reason == Reason::Rejected => {
                let found = self.find_change(repository, &change.source, from).await?;
                found.ok_or(refused)
            }
            Err(refused) => Err(refused),
        }
    }

    async fn put(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
        edit: Value,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let at = self.pull(repository, change.number);
        let pull: PullAnswer = self.http.json("PUT", &at, Some(&edit)).await?;
        pull.change(repository)
    }

    pub(super) async fn mark_ready(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let now = self.read(repository, change.number).await?;
        if now.draft != Some(true) {
            return now.change(repository);
        }
        let ready = json!({
            "version": now.version,
            "title": now.title,
            "description": now.description.clone().flatten().unwrap_or_default(),
            "reviewers": reviewers(&now),
            "draft": false,
        });
        self.put(repository, change, ready).await
    }

    pub(super) async fn edit_change(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
        edit: &ChangeEdit,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let now = self.read(repository, change.number).await?;
        let title = edit.title.as_ref().unwrap_or(&now.title);
        let body = edit.body.clone().or(now.description.clone().flatten());
        let into = &now.to.repository;
        let base = edit.base.as_ref().map(|base| {
            let on = json!({ "slug": into.slug, "project": { "key": into.project.key } });
            json!({ "id": format!("refs/heads/{base}"), "repository": on })
        });
        let edited = fields([
            ("version", Some(json!(now.version))),
            ("title", Some(json!(title))),
            ("description", Some(json!(body.unwrap_or_default()))),
            ("reviewers", Some(reviewers(&now))),
            ("draft", now.draft.map(|draft| json!(draft))),
            ("toRef", base),
        ]);
        self.put(repository, change, edited).await
    }

    /// Moves a pull request on, at the version read: `decline`, or `reopen`.
    async fn moved(
        &self,
        repository: &Repository,
        now: &PullAnswer,
        to: &str,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let at = self.pull(repository, now.id);
        let at = format!("{at}/{to}?version={}", now.version);
        let moved: PullAnswer = self.http.json("POST", &at, Some(&json!({}))).await?;
        moved.change(repository)
    }

    /// Bitbucket's word for closing one unmerged is declining it.
    pub(super) async fn close_change(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let now = self.read(repository, change.number).await?;
        if !now.is_open() {
            return now.change(repository);
        }
        self.moved(repository, &now, "decline").await
    }

    pub(super) async fn reopen_change(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let now = self.read(repository, change.number).await?;
        if now.is_open() {
            return now.change(repository);
        }
        if now.state == "MERGED" {
            return Err(merged_for_good(PRODUCT, PULL_REQUEST, change.number));
        }
        self.moved(repository, &now, "reopen").await
    }

    pub(super) async fn delete_branch(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<(), ConnectorFailed> {
        let now = self.read(repository, change.number).await?;
        if now.is_open() {
            return Err(still_open(PRODUCT, PULL_REQUEST, change.number));
        }
        // Its branch is where it came from, a fork's for one from a fork, and goes by the branch utilities, beside the main
        // API.
        let on = &now.from.repository;
        let place = place_of(&on.project.key, &on.slug);
        let at = format!("{}/branch-utils/latest{place}/branches", self.rest);
        let gone = json!({ "name": now.from.id, "dryRun": false });
        match self.http.json::<Value>("DELETE", &at, Some(&gone)).await {
            Err(refused) if refused.status != Some(404) => Err(refused),
            _ => Ok(()),
        }
    }

    pub(super) async fn update_branch(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
        expected_head: &str,
    ) -> Result<BranchUpdate, ConnectorFailed> {
        let now = self.read(repository, change.number).await?;
        let now = now.change(repository)?;
        update_in_copy(self, &*self.merge_in_copy, repository, now, expected_head).await
    }

    pub(super) async fn change_to_review(
        &self,
        repository: &Repository,
        number: Num,
    ) -> Result<ChangeToReview, ConnectorFailed> {
        let one = self.read(repository, number).await?;
        let change = one.change(repository)?;
        let source = one.source_path();
        let own = source.join("/").to_lowercase() == repository.path.join("/").to_lowercase();
        let member = match one.author() {
            None => false,
            Some(author) => self.member_of(repository, author).await?,
        };
        Ok(ChangeToReview {
            change,
            member,
            fork: (!own).then_some(source),
            base_sha: one.to.latest.flatten(),
        })
    }
}

impl UpdatedInCopy for BitbucketDataCenter {
    fn called(&self) -> (Product, ChangeWords) {
        (PRODUCT, PULL_REQUEST)
    }

    fn fork_at<'a>(
        &'a self,
        into: &'a Repository,
        path: &'a [String],
    ) -> Asked<'a, Option<Repository>> {
        let fork = Repository {
            path: path.to_vec(),
            ..into.clone()
        };
        Box::pin(std::future::ready(Ok(Some(fork))))
    }

    fn pushes_to<'a>(&'a self, repository: &'a Repository) -> Asked<'a, PushTarget> {
        Box::pin(self.push_target(repository))
    }
}
