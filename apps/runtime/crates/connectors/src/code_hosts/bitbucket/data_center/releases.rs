//! Bitbucket Data Center's releases (ADR-081, "A release"): it has neither releases nor CI of its own. A tag is made or deleted
//! through its git REST API, never moved, and the tag is the release: the repository's own CI (on Jenkins, Bamboo or the
//! like) does the rest. A run is a build that service reported on the tag's commit, which only it can run again or approve.
//! Docs relied on:
//! - tags (read): <https://developer.atlassian.com/server/bitbucket/rest/v906/api-group-repository/#api-api-latest-projects-projectkey-repos-repositoryslug-tags-name-get>
//! - tags (made, deleted): <https://developer.atlassian.com/server/bitbucket/rest/v906/api-group-git/>
//! - build statuses: <https://developer.atlassian.com/server/bitbucket/rest/v906/api-group-builds-and-deployments/>

use serde_json::{Value, json};

use super::branches::{BuildAnswer, build_state};
use super::{BitbucketDataCenter, PRODUCT, key_of, place_of, slug_of};
use crate::code_hosts::releases::{
    Gate, NewTag, Publishing, Release, ReleaseState, Run, Tag, another_services, no_releases,
    tag_taken,
};
use crate::errors::{ConnectorFailed, Reason};
use crate::model::{Repository, not_our_build};
use crate::products::escapes::encode_component;
use crate::shape::shape;

shape! {
    struct TagAnswer {
        display("displayId"): String,
        latest("latestCommit"): String,
    }

    struct CommitId { id: String }
}

/// A tag's page.
fn page_of(repository: &Repository, name: &str) -> String {
    let at = encode_component(&format!("refs/tags/{name}"));
    format!("{}/browse?at={at}", repository.web_url)
}

/// What the host has, or none where it says there is no such thing.
fn if_there<T>(asked: Result<T, ConnectorFailed>) -> Result<Option<T>, ConnectorFailed> {
    match asked {
        Ok(found) => Ok(Some(found)),
        Err(refused) if refused.reason == Reason::NotFound => Ok(None),
        Err(refused) => Err(refused),
    }
}

impl BitbucketDataCenter {
    /// Where a repository's tags are made and deleted.
    fn tags(&self, repository: &Repository) -> String {
        let place = place_of(key_of(repository), slug_of(repository));
        format!("{}/git/latest{place}/tags", self.rest)
    }

    pub(super) async fn commit_of(
        &self,
        repository: &Repository,
        reference: &str,
    ) -> Result<String, ConnectorFailed> {
        let commit = encode_component(reference);
        let at = format!("{}/commits/{commit}", self.base(repository));
        let commit: CommitId = self.http.get(&at).await?;
        Ok(commit.id)
    }

    pub(super) async fn tag(
        &self,
        repository: &Repository,
        name: &str,
    ) -> Result<Option<Tag>, ConnectorFailed> {
        let at = format!("{}/tags/{}", self.base(repository), encode_component(name));
        let found = if_there(self.http.get::<TagAnswer>(&at).await)?;
        Ok(found.map(|found| Tag {
            name: found.display,
            commit: found.latest,
            url: Some(page_of(repository, name)),
        }))
    }

    pub(super) async fn push_tag(
        &self,
        repository: &Repository,
        wanted: &NewTag,
    ) -> Result<Tag, ConnectorFailed> {
        let NewTag {
            name,
            commit,
            moves,
        } = wanted;
        match self.tag(repository, name).await? {
            Some(now) if now.commit == *commit => return Ok(now),
            Some(now) if !moves => return Err(tag_taken(PRODUCT, name, &now.commit)),
            // Deleted, then made again where it is asked to be: Data Center moves no tag.
            Some(_) => self.delete_tag(repository, name).await?,
            None => {}
        }
        let made = json!({ "name": name, "startPoint": commit, "message": "" });
        let at = self.tags(repository);
        self.http.json::<Value>("POST", &at, Some(&made)).await?;
        Ok(Tag {
            name: name.clone(),
            commit: commit.clone(),
            url: Some(page_of(repository, name)),
        })
    }

    pub(super) async fn delete_tag(
        &self,
        repository: &Repository,
        name: &str,
    ) -> Result<(), ConnectorFailed> {
        let at = format!("{}/{}", self.tags(repository), encode_component(name));
        if_there(self.http.json::<Value>("DELETE", &at, None).await)?;
        Ok(())
    }

    pub(super) async fn release(
        &self,
        repository: &Repository,
        name: &str,
    ) -> Result<Option<Release>, ConnectorFailed> {
        let found = self.tag(repository, name).await?;
        Ok(found.map(|found| Release {
            id: name.to_owned(),
            tag: name.to_owned(),
            name: None,
            state: ReleaseState::Tagged,
            url: found.url,
            files: Vec::new(),
        }))
    }

    pub(super) async fn publish_release(
        &self,
        _repository: &Repository,
        _name: &str,
        _release: &Publishing,
    ) -> Result<Release, ConnectorFailed> {
        Err(no_releases(PRODUCT))
    }

    /// The builds on the commit the ref is at, each a run with nothing to approve here: they are another service's.
    pub(super) async fn runs(
        &self,
        repository: &Repository,
        reference: &str,
    ) -> Result<Vec<Run>, ConnectorFailed> {
        let sha = self.commit_of(repository, reference).await?;
        let builds = self.builds(&sha).await?;
        let run = |build: BuildAnswer| Run {
            name: build.name.flatten().unwrap_or_else(|| build.key.clone()),
            id: build.key,
            reference: reference.to_owned(),
            sha: Some(sha.clone()),
            state: build_state(&build.state),
            url: build.url.flatten(),
            gates: Vec::new(),
        };
        Ok(builds.into_iter().map(run).collect())
    }

    pub(super) async fn approve_run(
        &self,
        _repository: &Repository,
        run: &Run,
        _gate: &Gate,
    ) -> Result<Run, ConnectorFailed> {
        Err(another_services(PRODUCT, run))
    }

    pub(super) async fn rerun_failed(
        &self,
        _repository: &Repository,
        run: &Run,
    ) -> Result<bool, ConnectorFailed> {
        Err(not_our_build(PRODUCT, &run.name, run.url.as_deref()))
    }
}
