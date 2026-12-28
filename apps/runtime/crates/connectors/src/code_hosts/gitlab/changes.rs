//! Merge requests as one is read, found, opened, edited, closed and brought up to date.

use std::time::Duration;

use serde_json::{Value, json};

use super::answers::{MergeAnswer, ProjectAnswer, ready_title, said};
use super::repositories::path_of;
use super::{GitLab, PRODUCT, failed, lock};
use crate::code_hosts::branch_update::{UpdatedInCopy, update_in_copy};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::{Num, fields, number_in};
use crate::model::{
    Asked, BranchUpdate, ChangeEdit, ChangeRequest, ChangeState, ChangeToReview, ChangeWords,
    MERGE_REQUEST, NewChange, Product, PushTarget, Repository, merged_for_good, still_open,
};
use crate::products::escapes::encode_component;
use crate::shape::shape;

/// GitLab says a branch pushed a moment ago "does not exist" until it has worked through the push in the background: a merge
/// request asked for straight after the push is refused, and the same one a few seconds later opens. Nothing was made, so
/// it's asked again, this many times, waiting twice as long each time: for a quarter of a minute.
const SOURCE_AGAIN: u32 = 5;
const SOURCE_AFTER: Duration = Duration::from_millis(500);

/// How many merge requests' sizes are kept: more than are open at once, in any project Althar follows.
const SIZES_KEPT: usize = 1_000;

const SIZE: &str = "query($path: ID!, $iid: String!) { project(fullPath: $path) { mergeRequest(iid: $iid) { diffStatsSummary { additions deletions fileCount } } } }";

shape! {
    struct Stats { additions: Num, deletions: Num, files("fileCount"): Num }
    struct Sized { stats("diffStatsSummary"): Option<Stats> }
    struct SizedIn { request("mergeRequest"): Option<Sized> }

    /// A merge request's size, from GitLab's GraphQL, which REST doesn't give without the whole diff.
    struct SizeAnswer { project: Option<SizedIn> }
}

althar_kit::js::patterns! {
    /// GitLab's refusal of a branch it doesn't know yet.
    SOURCE_UNKNOWN = any_case(r"source_branch\b.*does not exist");
    /// Its refusal of a second merge request from a branch.
    ALREADY_THERE = any_case(r"already exists");
}

/// A merge request's size, at the head it was counted at.
#[derive(Clone)]
pub(super) struct Size {
    sha: Option<String>,
    additions: Num,
    deletions: Num,
    files: Num,
}

fn source_unknown(refused: &ConnectorFailed) -> bool {
    refused.reason == Reason::Rejected && SOURCE_UNKNOWN.test(&refused.message)
}

impl GitLab {
    pub(super) async fn read(
        &self,
        repository: &Repository,
        number: Num,
    ) -> Result<MergeAnswer, ConnectorFailed> {
        self.http.get(&self.request(repository, number)).await
    }

    async fn put(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
        edit: Value,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let at = self.request(repository, change.number);
        let request: MergeAnswer = self.http.json("PUT", &at, Some(&edit)).await?;
        Ok(request.change())
    }

    /// The size known of a merge request at a head, which is then the one read latest.
    fn known_size(&self, key: &str, sha: Option<&String>) -> Option<Size> {
        let mut sizes = lock(&self.sizes);
        let known = |(at, size): &(String, Size)| at == key && size.sha.as_ref() == sha;
        let at = sizes.iter().position(known)?;
        let known = sizes.remove(at);
        let size = known.1.clone();
        sizes.push(known);
        Some(size)
    }

    /// How big a merge request is. A server too old to say, or a query it refuses, leaves it unknown, and the merge request
    /// reads as before.
    async fn size_of(&self, repository: &Repository, request: &MergeAnswer) -> Option<Size> {
        let key = format!("{}!{}", repository.id, request.iid);
        let sha = said(&request.sha);
        if let Some(known) = self.known_size(&key, sha.as_ref()) {
            return Some(known);
        }
        let which = json!({ "path": repository.path.join("/"), "iid": request.iid.to_string() });
        let asked = self
            .http
            .graphql::<SizeAnswer>(&self.graphql, SIZE, which)
            .await;
        let stats = asked.ok()?.project?.request?.stats?;
        let size = Size {
            sha,
            additions: stats.additions,
            deletions: stats.deletions,
            files: stats.files,
        };
        let mut sizes = lock(&self.sizes);
        sizes.retain(|(at, _)| *at != key);
        sizes.push((key, size.clone()));
        let over = sizes.len().saturating_sub(SIZES_KEPT);
        sizes.drain(..over);
        Some(size)
    }

    /// The repository a merge request's branch is on, by its path, where that is another project than the one it goes into:
    /// an empty path where it is gone, or the account can't see it.
    async fn fork_of(&self, request: &MergeAnswer) -> Result<Option<Vec<String>>, ConnectorFailed> {
        let from = match request.source_project_id {
            Some(None) => return Ok(Some(Vec::new())),
            None => return Ok(None),
            Some(from) if from == request.target_project_id => return Ok(None),
            Some(Some(from)) => from,
        };
        let at = format!("{}/projects/{from}", self.api);
        match self.http.cached::<ProjectAnswer>(&at).await {
            Ok(answer) => Ok(Some(path_of(&answer.path_with_namespace))),
            Err(refused) if refused.reason == Reason::NotFound => Ok(Some(Vec::new())),
            Err(refused) => Err(refused),
        }
    }

    /// A merge request as Althar has a change, with where its branch is.
    async fn with_fork(&self, request: &MergeAnswer) -> Result<ChangeRequest, ConnectorFailed> {
        let change = request.change();
        Ok(match self.fork_of(request).await? {
            None => change,
            Some(fork) => ChangeRequest {
                head_repository: Some(Some(fork)),
                ..change
            },
        })
    }

    pub(super) async fn find_changes(
        &self,
        repository: &Repository,
        source: &str,
        from: Option<&Repository>,
    ) -> Result<Vec<ChangeRequest>, ConnectorFailed> {
        let at = format!(
            "{}/merge_requests?state=opened&source_branch={}",
            self.project(repository),
            encode_component(source)
        );
        let requests: Vec<MergeAnswer> = self.http.get(&at).await?;
        // A fork's branch of the same name isn't this one: the project it is on says whose it is.
        let on = &from.unwrap_or(repository).id;
        let ours = |request: &&MergeAnswer| match request.source_project_id {
            None => true,
            Some(from) => from.is_some_and(|from| from.to_string() == *on),
        };
        let ours = requests.iter().filter(ours);
        Ok(ours.map(MergeAnswer::change).collect())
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
        // From a fork, the merge request is made on the fork, into the project it was forked from.
        let from = change.from.as_ref();
        let on = from.unwrap_or(repository);
        let into = from.map(|_| json!(number_in(&repository.id).map(Num)));
        let title = if change.draft {
            format!("Draft: {}", ready_title(&change.title))
        } else {
            change.title.clone()
        };
        let body = fields([
            ("source_branch", Some(json!(change.source))),
            ("target_branch", Some(json!(change.target))),
            ("target_project_id", into),
            ("title", Some(json!(title))),
            ("description", Some(json!(change.body))),
        ]);
        let at = format!("{}/merge_requests", self.project(on));
        let mut again = 0;
        let made = loop {
            let made = self.http.json::<MergeAnswer>("POST", &at, Some(&body));
            match made.await {
                Err(refused) if again < SOURCE_AGAIN && source_unknown(&refused) => {
                    let wait = SOURCE_AFTER * 2_u32.pow(again);
                    self.http.clock().sleep(wait).await;
                    again += 1;
                }
                made => break made,
            }
        };
        match made {
            Ok(made) => Ok(made.change()),
            // Still unknown after that: which project hasn't the branch, in words that say so, not GitLab's field name.
            Err(refused) if source_unknown(&refused) => {
                let message = format!("{} has no branch {}", on.path.join("/"), change.source);
                Err(ConnectorFailed {
                    status: refused.status,
                    ..failed(Reason::Rejected, message)
                })
            }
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
        let at = self.request(repository, number);
        let request: MergeAnswer = self.http.cached(&at).await?;
        let size = self.size_of(repository, &request).await;
        let change = self.with_fork(&request).await?;
        let change = match size {
            None => change,
            Some(size) => ChangeRequest {
                additions: Some(size.additions),
                deletions: Some(size.deletions),
                changed_files: Some(size.files),
                ..change
            },
        };
        if !queue || change.state != ChangeState::Open {
            return Ok(change);
        }
        Ok(self.on_train(repository, number, change).await)
    }

    pub(super) async fn mark_ready(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        // Its title as it is now, not as Althar last read it: a rename on GitLab since stays.
        let now = self.read(repository, change.number).await?;
        if !now.is_draft() {
            return Ok(now.change());
        }
        let edit = json!({ "title": ready_title(&now.title) });
        self.put(repository, change, edit).await
    }

    pub(super) async fn close_change(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let now = self.read(repository, change.number).await?;
        if !now.is_open() {
            return Ok(now.change());
        }
        let edit = json!({ "state_event": "close" });
        self.may_not(self.put(repository, change, edit).await).await
    }

    pub(super) async fn reopen_change(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let now = self.read(repository, change.number).await?;
        if now.is_open() {
            return Ok(now.change());
        }
        if now.state == "merged" {
            return Err(merged_for_good(PRODUCT, MERGE_REQUEST, change.number));
        }
        let edit = json!({ "state_event": "reopen" });
        self.may_not(self.put(repository, change, edit).await).await
    }

    /// GitLab says draft with the title's prefix: a draft keeps it, as it is now, else the new title would mark it ready.
    pub(super) async fn edit_change(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
        edit: &ChangeEdit,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let title = match &edit.title {
            None => None,
            Some(title) => {
                let now = self.read(repository, change.number).await?;
                let prefix = if now.is_draft() { "Draft: " } else { "" };
                Some(json!(format!("{prefix}{}", ready_title(title))))
            }
        };
        let edit = fields([
            ("title", title),
            ("description", edit.body.as_ref().map(|body| json!(body))),
            ("target_branch", edit.base.as_ref().map(|base| json!(base))),
        ]);
        self.may_not(self.put(repository, change, edit).await).await
    }

    pub(super) async fn delete_branch(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<(), ConnectorFailed> {
        let now = self.read(repository, change.number).await?;
        if now.is_open() {
            return Err(still_open(PRODUCT, MERGE_REQUEST, change.number));
        }
        // Its branch is in the project it came from: a fork's, for one from a fork.
        let on = match now.source_project_id {
            Some(None) => return Ok(()),
            None => self.project(repository),
            Some(Some(from)) => format!("{}/projects/{from}", self.api),
        };
        let branch = encode_component(&now.source_branch);
        let at = format!("{on}/repository/branches/{branch}");
        let gone = self.http.json::<Value>("DELETE", &at, None).await;
        match self.may_not(gone).await {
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
        let request = self.read(repository, change.number).await?;
        let now = self.with_fork(&request).await?;
        update_in_copy(self, &*self.merge_in_copy, repository, now, expected_head).await
    }

    pub(super) async fn change_to_review(
        &self,
        repository: &Repository,
        number: Num,
    ) -> Result<ChangeToReview, ConnectorFailed> {
        let one = self.read(repository, number).await?;
        let fork = self.fork_of(&one).await?;
        let known = one.source_project_id.flatten().is_some();
        let member = match one.author.iter().flatten().next() {
            Some(author) if known => self.member_of(repository, author).await?,
            _ => false,
        };
        let refs = one.diff_refs.iter().flatten().next();
        Ok(ChangeToReview {
            fork,
            base_sha: refs.map(|refs| refs.start_sha.clone()),
            member,
            change: one.change(),
        })
    }
}

impl UpdatedInCopy for GitLab {
    fn called(&self) -> (Product, ChangeWords) {
        (PRODUCT, MERGE_REQUEST)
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
