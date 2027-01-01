//! GitLab's releases (ADR-081, "A release"): a tag is made or deleted, never moved, so moving one is deleting it and making it
//! again; a release has no draft, so making it is publishing it; a run is a pipeline, and what one waits on is a deployment's
//! approval or a manual job. Docs relied on:
//! - tags: <https://docs.gitlab.com/api/tags/>
//! - releases: <https://docs.gitlab.com/api/releases/>
//! - pipelines, retrying one: <https://docs.gitlab.com/api/pipelines/>
//! - jobs, playing a manual one: <https://docs.gitlab.com/api/jobs/>
//! - deployments, approving a blocked one (Premium):
//!   <https://docs.gitlab.com/api/deployments/#approve-or-reject-a-blocked-deployment>

use serde_json::{Value, json};

use super::branches::CommitId;
use super::{GitLab, PRODUCT};
use crate::code_hosts::releases::{
    Gate, GateKind, NewTag, Publishing, Release, ReleaseFile, ReleaseState, Run, Tag,
    not_approvable, tag_taken,
};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::{Num, fields};
use crate::model::{CheckState, Repository};
use crate::products::escapes::encode_component;
use crate::shape::shape;

shape! {
    struct TagAnswer { name: String, commit: CommitId }

    struct Links { own("self")?: Option<String> }

    struct AssetLink {
        name: String,
        url?: Option<String>,
    }

    struct Assets { links?: Vec<AssetLink> }

    struct ReleaseAnswer {
        tag_name: String,
        name?: Option<String>,
        links("_links")?: Option<Links>,
        assets?: Option<Assets>,
    }

    struct PipelineAnswer {
        id: Num,
        reference("ref")?: Option<String>,
        sha?: Option<String>,
        status: String,
        web_url?: Option<String>,
    }

    struct ManualJob {
        id: Num,
        name: String,
        web_url?: Option<String>,
    }

    struct Environment { name: String }
    struct Deployable { id: Num }

    struct Blocked {
        id: Num,
        environment?: Option<Environment>,
        deployable?: Option<Deployable>,
    }
}

althar_kit::js::patterns! {
    /// GitLab's refusal of a tag it has already.
    ALREADY_THERE = any_case(r"already exists");
}

/// A pipeline's state, as a check's: `manual` and `waiting_for_resource` wait; `scheduled` waits for its time.
fn pipeline_state(status: &str) -> CheckState {
    match status {
        "success" => CheckState::Passed,
        "failed" => CheckState::Failed,
        "canceled" | "canceling" => CheckState::Cancelled,
        "skipped" => CheckState::Skipped,
        "running" => CheckState::Running,
        _ => CheckState::Queued,
    }
}

impl ReleaseAnswer {
    fn release(self) -> Release {
        let file = |link: AssetLink| ReleaseFile {
            name: link.name,
            size: None,
            url: link.url.flatten(),
        };
        let files = self.assets.flatten().and_then(|assets| assets.links);
        Release {
            id: self.tag_name.clone(),
            tag: self.tag_name,
            name: self.name.flatten(),
            // A release GitLab has is out: it has no drafts.
            state: ReleaseState::Published,
            url: self.links.flatten().and_then(|links| links.own.flatten()),
            files: files.into_iter().flatten().map(file).collect(),
        }
    }
}

/// A tag as GitLab answers with it, on its page.
fn tag_of(repository: &Repository, name: &str, answer: TagAnswer) -> Tag {
    let url = format!("{}/-/tags/{}", repository.web_url, encode_component(name));
    Tag {
        name: answer.name,
        commit: answer.commit.id,
        url: Some(url),
    }
}

/// What the host has, or none where it says there is no such thing.
fn if_there<T>(asked: Result<T, ConnectorFailed>) -> Result<Option<T>, ConnectorFailed> {
    match asked {
        Ok(found) => Ok(Some(found)),
        Err(refused) if refused.reason == Reason::NotFound => Ok(None),
        Err(refused) => Err(refused),
    }
}

impl GitLab {
    pub(super) async fn commit_of(
        &self,
        repository: &Repository,
        reference: &str,
    ) -> Result<String, ConnectorFailed> {
        let commit = encode_component(reference);
        let at = format!("{}/repository/commits/{commit}", self.project(repository));
        let commit: CommitId = self.http.get(&at).await?;
        Ok(commit.id)
    }

    fn tag_at(&self, repository: &Repository, name: &str) -> String {
        let name = encode_component(name);
        format!("{}/repository/tags/{name}", self.project(repository))
    }

    pub(super) async fn tag(
        &self,
        repository: &Repository,
        name: &str,
    ) -> Result<Option<Tag>, ConnectorFailed> {
        let found = self.http.get(&self.tag_at(repository, name)).await;
        Ok(if_there(found)?.map(|found| tag_of(repository, name, found)))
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
            // GitLab can't move a tag: it is deleted, then made again where it is asked to be.
            Some(_) => self.delete_tag(repository, name).await?,
            None => {}
        }
        let at = format!("{}/repository/tags", self.project(repository));
        let made = json!({ "tag_name": name, "ref": commit });
        let made = self.http.json::<TagAnswer>("POST", &at, Some(&made)).await;
        match self.may_not(made).await {
            Ok(made) => Ok(tag_of(repository, name, made)),
            // Made meanwhile by someone else: as it now stands, it is this one, or taken.
            Err(refused) if refused.status == Some(400) && ALREADY_THERE.test(&refused.message) => {
                match self.tag(repository, name).await? {
                    None => Err(refused),
                    Some(made) if made.commit == *commit => Ok(made),
                    Some(made) => Err(tag_taken(PRODUCT, name, &made.commit)),
                }
            }
            Err(refused) => Err(refused),
        }
    }

    pub(super) async fn delete_tag(
        &self,
        repository: &Repository,
        name: &str,
    ) -> Result<(), ConnectorFailed> {
        let at = self.tag_at(repository, name);
        let gone = self.http.json::<Value>("DELETE", &at, None).await;
        if_there(self.may_not(gone).await)?;
        Ok(())
    }

    async fn release_answer(
        &self,
        repository: &Repository,
        name: &str,
    ) -> Result<Option<ReleaseAnswer>, ConnectorFailed> {
        let name = encode_component(name);
        let at = format!("{}/releases/{name}", self.project(repository));
        if_there(self.http.get(&at).await)
    }

    pub(super) async fn release(
        &self,
        repository: &Repository,
        name: &str,
    ) -> Result<Option<Release>, ConnectorFailed> {
        let answer = self.release_answer(repository, name).await?;
        Ok(answer.map(ReleaseAnswer::release))
    }

    pub(super) async fn publish_release(
        &self,
        repository: &Repository,
        name: &str,
        release: &Publishing,
    ) -> Result<Release, ConnectorFailed> {
        if let Some(now) = self.release_answer(repository, name).await? {
            return Ok(now.release());
        }
        // Of the tag as it is: with no `ref`, GitLab makes no tag of its own.
        let named = release.name.as_deref().unwrap_or(name);
        let made = fields([
            ("tag_name", Some(json!(name))),
            ("name", Some(json!(named))),
            (
                "description",
                release.notes.as_ref().map(|notes| json!(notes)),
            ),
        ]);
        let at = format!("{}/releases", self.project(repository));
        let made = self
            .http
            .json::<ReleaseAnswer>("POST", &at, Some(&made))
            .await;
        Ok(self.may_not(made).await?.release())
    }

    /// What a pipeline waits on: each manual job, as a deployment to approve where GitLab blocks it for one.
    async fn gates_of(
        &self,
        repository: &Repository,
        pipeline: &PipelineAnswer,
    ) -> Result<Vec<Gate>, ConnectorFailed> {
        let waits = [CheckState::Queued, CheckState::Running, CheckState::Passed];
        if !waits.contains(&pipeline_state(&pipeline.status)) {
            return Ok(Vec::new());
        }
        let project = self.project(repository);
        let at = format!("{project}/pipelines/{}/jobs?scope[]=manual", pipeline.id);
        let manual: Vec<ManualJob> = self.http.get(&at).await?;
        if manual.is_empty() {
            return Ok(Vec::new());
        }
        // Deployment approvals are Premium's: without them, the listing refuses or is empty, and each manual job is played.
        let at = format!(
            "{project}/deployments?status=blocked&order_by=updated_at&sort=desc&per_page=50"
        );
        let blocked: Vec<Blocked> = self.http.get(&at).await.unwrap_or_default();
        let gate = |job: ManualJob| {
            let holds = |one: &&Blocked| {
                let job_of = one.deployable.iter().flatten().next();
                job_of.is_some_and(|held| held.id == job.id)
            };
            let deployment = blocked.iter().find(holds);
            let environment = deployment.and_then(|one| one.environment.iter().flatten().next());
            Gate {
                id: deployment.map_or(job.id, |one| one.id).to_string(),
                kind: match deployment {
                    None => GateKind::ManualJob,
                    Some(_) => GateKind::Deployment,
                },
                name: environment.map_or(job.name, |on| on.name.clone()),
                // Whether the account is among the environment's approvers, GitLab says only by refusing it.
                approvable: true,
                url: job.web_url.flatten(),
            }
        };
        Ok(manual.into_iter().map(gate).collect())
    }

    async fn run_of(
        &self,
        repository: &Repository,
        pipeline: PipelineAnswer,
    ) -> Result<Run, ConnectorFailed> {
        let gates = self.gates_of(repository, &pipeline).await?;
        Ok(Run {
            id: pipeline.id.to_string(),
            name: format!("Pipeline {}", pipeline.id),
            reference: pipeline.reference.flatten().unwrap_or_default(),
            sha: pipeline.sha.flatten(),
            state: pipeline_state(&pipeline.status),
            url: pipeline.web_url.flatten(),
            gates,
        })
    }

    pub(super) async fn runs(
        &self,
        repository: &Repository,
        reference: &str,
    ) -> Result<Vec<Run>, ConnectorFailed> {
        let at = format!(
            "{}/pipelines?ref={}&order_by=id&sort=desc&per_page=20",
            self.project(repository),
            encode_component(reference)
        );
        let pipelines: Vec<PipelineAnswer> = self.http.get(&at).await?;
        let mut runs = Vec::new();
        for pipeline in pipelines {
            runs.push(self.run_of(repository, pipeline).await?);
        }
        Ok(runs)
    }

    pub(super) async fn approve_run(
        &self,
        repository: &Repository,
        run: &Run,
        gate: &Gate,
    ) -> Result<Run, ConnectorFailed> {
        if !gate.approvable {
            return Err(not_approvable(PRODUCT, gate));
        }
        let project = self.project(repository);
        let deployment = gate.kind == GateKind::Deployment;
        let (at, body) = if deployment {
            let approved = json!({
                "status": "approved",
                "comment": "Approved through Althar, on the person’s word.",
            });
            let at = format!("{project}/deployments/{}/approval", gate.id);
            (at, Some(approved))
        } else {
            (format!("{project}/jobs/{}/play", gate.id), None)
        };
        let asked = self.http.json::<Value>("POST", &at, body.as_ref()).await;
        // Not one of its approvers, or a protected environment's: GitLab refuses, and the person approves on GitLab.
        self.may_not(asked).await.map_err(|refused| {
            let kept_out = refused.reason == Reason::Forbidden;
            if kept_out || (refused.status == Some(400) && deployment) {
                not_approvable(PRODUCT, gate)
            } else {
                refused
            }
        })?;
        let now = format!("{project}/pipelines/{}", run.id);
        let reading = async {
            let now: PipelineAnswer = self.http.get(&now).await?;
            self.run_of(repository, now).await
        };
        reading.await.map_err(ConnectorFailed::once_done)
    }

    /// Every failed or cancelled job of the pipeline, again, as new jobs on the same commit.
    pub(super) async fn rerun_failed(
        &self,
        repository: &Repository,
        run: &Run,
    ) -> Result<bool, ConnectorFailed> {
        let at = format!("{}/pipelines/{}/retry", self.project(repository), run.id);
        let again = self.http.json::<Value>("POST", &at, None).await;
        self.may_not(again).await?;
        Ok(true)
    }
}
