//! Pull requests on Bitbucket Cloud as one is read, listed, found, opened, edited, declined and brought up to date.

use althar_kit::js::trim;
use serde_json::{Value, json};
use url::form_urlencoded::Serializer;

use super::answers::{Listed, PullAnswer, Size, path_of, quoted};
use super::{BitbucketCloud, PRODUCT};
use crate::code_hosts::branch_update::{UpdatedInCopy, update_in_copy};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::{Num, fields};
use crate::model::{
    Asked, BranchUpdate, ChangeEdit, ChangeList, ChangeQuery, ChangeRequest, ChangeState,
    ChangeToReview, ChangeWords, ListedState, NewChange, PULL_REQUEST, Product, PushTarget,
    Repository, lacking, no_reopen, still_open,
};
use crate::products::escapes::encode_component;
use crate::shape::shape;

/// How many pull requests a page of Bitbucket's list holds, at most.
const LISTED_PAGE: usize = 50;

shape! {
    /// A file the pull request changes, and by how many lines.
    struct Diffstat { lines_added?: Num, lines_removed?: Num }
}

/// What a filter was given, its spaces trimmed: none where that leaves nothing.
fn given(text: Option<&str>) -> Option<&str> {
    text.map(trim).filter(|text| !text.is_empty())
}

/// Bitbucket's states for each a list can ask for: a declined pull request, or one superseded by another, is closed.
fn listed_states(state: ListedState) -> &'static [&'static str] {
    match state {
        ListedState::Open => &["OPEN"],
        ListedState::Closed => &["DECLINED", "SUPERSEDED"],
        ListedState::Merged => &["MERGED"],
        ListedState::All => &["OPEN", "MERGED", "DECLINED", "SUPERSEDED"],
    }
}

/// What a pull request has, sent back with an edit of it, so nothing else changes: reviewers left out would be taken off.
fn kept(now: &PullAnswer) -> (Value, Option<Value>) {
    let reviewers = now.reviewers.iter().flatten();
    let reviewers = reviewers.filter_map(|reviewer| reviewer.uuid.as_ref());
    let reviewers = reviewers.map(|uuid| json!({ "uuid": uuid })).collect();
    (
        reviewers,
        now.close_source_branch.map(|closes| json!(closes)),
    )
}

impl BitbucketCloud {
    pub(super) async fn read(
        &self,
        repository: &Repository,
        number: Num,
    ) -> Result<PullAnswer, ConnectorFailed> {
        self.http.get(&self.pull(repository, number)).await
    }

    /// A pull request's size, file by file; a diff Bitbucket won't count in time leaves it unsaid, not the pull request unread.
    async fn size_of(&self, repository: &Repository, number: Num) -> Option<Size> {
        let at = format!("{}/diffstat", self.pull(repository, number));
        let files: Vec<Diffstat> = self.all(at).await.ok()?;
        let sum = |of: fn(&Diffstat) -> Option<Num>| {
            let lines = files.iter().filter_map(of);
            lines.fold(0.0, |sum, Num(lines)| sum + lines)
        };
        Some(Size {
            additions: sum(|file| file.lines_added),
            deletions: sum(|file| file.lines_removed),
            files: files.len().into(),
        })
    }

    pub(super) async fn change(
        &self,
        repository: &Repository,
        number: Num,
        queue: bool,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let at = self.pull(repository, number);
        let answer: PullAnswer = self.http.cached(&at).await?;
        let size = self.size_of(repository, number).await;
        let read = answer.change(repository, size)?;
        if !queue || read.state != ChangeState::Open {
            return Ok(read);
        }
        self.with_queue(repository, read).await
    }

    pub(super) async fn find_changes(
        &self,
        repository: &Repository,
        source: &str,
        from: Option<&Repository>,
    ) -> Result<Vec<ChangeRequest>, ConnectorFailed> {
        // A fork's branch of the same name isn't this repository's.
        let on = from.unwrap_or(repository).path.join("/");
        let asked = format!(
            "source.branch.name = {} AND source.repository.full_name = {} AND state = \"OPEN\"",
            quoted(source),
            quoted(&on)
        );
        let at = format!(
            "{}/pullrequests?q={}",
            self.repo(&repository.path),
            encode_component(&asked)
        );
        let pulls: Listed<PullAnswer> = self.http.get(&at).await?;
        let pulls = pulls.values.iter();
        pulls.map(|pull| pull.change(repository, None)).collect()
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

    /// A repository's pull requests, newest change first, narrowed in Bitbucket's query language.
    pub(super) async fn list_changes(
        &self,
        repository: &Repository,
        query: &ChangeQuery,
    ) -> Result<ChangeList, ConnectorFailed> {
        let listed = self.listed(repository, query).await;
        listed.map_err(lacking("read:pullrequest:bitbucket"))
    }

    async fn listed(
        &self,
        repository: &Repository,
        query: &ChangeQuery,
    ) -> Result<ChangeList, ConnectorFailed> {
        let mut asked = Vec::new();
        if let Some(author) = given(query.author.as_deref()) {
            let author = author.strip_prefix('@').unwrap_or(author);
            if !author.is_empty() {
                asked.push(format!("author.nickname = {}", quoted(author)));
            }
        }
        if let Some(words) = given(query.text.as_deref()) {
            asked.push(format!("title ~ {}", quoted(words)));
        }
        if query.review_requested == Some(true) {
            let me = self.account().await?.id;
            asked.push(format!("reviewers.uuid = {}", quoted(&me)));
        }
        if let Some(draft) = query.draft {
            asked.push(format!("draft = {draft}"));
        }
        let mut params = vec![
            ("pagelen", query.limit.clamp(1, LISTED_PAGE).to_string()),
            ("sort", "-updated_on".to_owned()),
            ("fields", "+values.participants".to_owned()),
        ];
        let states = listed_states(query.state).iter();
        params.extend(states.map(|state| ("state", (*state).to_owned())));
        if !asked.is_empty() {
            params.push(("q", asked.join(" AND ")));
        }
        let params = Serializer::new(String::new()).extend_pairs(params).finish();
        let at = format!("{}/pullrequests?{params}", self.repo(&repository.path));
        let pulls: Listed<PullAnswer> = self.http.cached(&at).await?;
        let changes = pulls.values.iter().map(|pull| pull.listed(repository));
        Ok(ChangeList {
            changes: changes.collect::<Result<_, _>>()?,
            more: pulls.next.is_some(),
        })
    }

    pub(super) async fn open_change(
        &self,
        repository: &Repository,
        change: &NewChange,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        // One already open from the branch is the one: adopted, not duplicated, nor written over.
        let from = change.from.as_ref();
        let open = self.find_change(repository, &change.source, from).await?;
        if let Some(open) = open {
            return Ok(open);
        }
        // From a fork: the branch is the fork's.
        let fork = from.map(|from| json!({ "full_name": from.path.join("/") }));
        let source = fields([
            ("branch", Some(json!({ "name": change.source }))),
            ("repository", fork),
        ]);
        let body = json!({
            "title": change.title,
            "description": change.body,
            "source": source,
            "destination": { "branch": { "name": change.target } },
            "draft": change.draft,
        });
        let at = format!("{}/pullrequests", self.repo(&repository.path));
        let made = self.http.json::<PullAnswer>("POST", &at, Some(&body)).await;
        match made {
            Ok(made) => made.change(repository, None),
            // Opened by someone else meanwhile: theirs is the one.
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
        pull.change(repository, None)
    }

    pub(super) async fn mark_ready(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let now = self.read(repository, change.number).await?;
        let (reviewers, closes) = kept(&now);
        let ready = fields([
            ("title", Some(json!(now.title))),
            (
                "description",
                Some(json!(now.description.flatten().unwrap_or_default())),
            ),
            ("reviewers", Some(reviewers)),
            ("close_source_branch", closes),
            ("draft", Some(json!(false))),
        ]);
        self.put(repository, change, ready).await
    }

    pub(super) async fn edit_change(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
        edit: &ChangeEdit,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let now = self.read(repository, change.number).await?;
        let (reviewers, closes) = kept(&now);
        let title = edit.title.as_ref().unwrap_or(&now.title);
        let body = edit.body.clone().or(now.description.flatten());
        let base = edit.base.as_ref();
        let edited = fields([
            ("title", Some(json!(title))),
            ("description", Some(json!(body.unwrap_or_default()))),
            ("reviewers", Some(reviewers)),
            ("close_source_branch", closes),
            ("draft", now.draft.map(|draft| json!(draft))),
            (
                "destination",
                base.map(|base| json!({ "branch": { "name": base } })),
            ),
        ]);
        self.put(repository, change, edited).await
    }

    /// Bitbucket's word for closing one unmerged is declining it.
    pub(super) async fn close_change(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let now = self.read(repository, change.number).await?;
        if !now.is_open() {
            return now.change(repository, None);
        }
        let at = format!("{}/decline", self.pull(repository, change.number));
        let declined: PullAnswer = self.http.json("POST", &at, None).await?;
        declined.change(repository, None)
    }

    /// Declining is final on Bitbucket Cloud: its pull requests have no reopening.
    pub(super) async fn reopen_change(
        &self,
        _repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        Err(no_reopen(PRODUCT, PULL_REQUEST, change.number))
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
        // Its branch is where it came from: a fork's, for one from a fork; a fork that is gone took it along.
        let on = match now.source.repository {
            None => repository.path.clone(),
            Some(None) => return Ok(()),
            Some(Some(on)) => path_of(&on.full_name),
        };
        let at = self.branch(&on, &now.source.branch.name);
        match self.http.json::<Value>("DELETE", &at, None).await {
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
        let now = now.change(repository, None)?;
        update_in_copy(self, &*self.merge_in_copy, repository, now, expected_head).await
    }

    pub(super) async fn change_to_review(
        &self,
        repository: &Repository,
        number: Num,
    ) -> Result<ChangeToReview, ConnectorFailed> {
        let one = self.read(repository, number).await?;
        let change = one.change(repository, None)?;
        let source = one.source.repository.iter().flatten().next();
        let author = one.author().and_then(|author| author.uuid.as_deref());
        let member = match (source, author) {
            (Some(_), Some(author)) => self.member_of(repository, author).await?,
            _ => false,
        };
        let own = repository.path.join("/");
        let fork = source.filter(|on| on.full_name != own);
        Ok(ChangeToReview {
            change,
            member,
            fork: fork.map(|on| path_of(&on.full_name)),
            base_sha: one.destination.commit.map(|commit| commit.hash),
        })
    }
}

impl UpdatedInCopy for BitbucketCloud {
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
