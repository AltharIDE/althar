//! What ran on a commit in GitLab: its pipeline's jobs, the pipelines those started, and the statuses a CI service outside it
//! posts.

use serde_json::Value;

use super::GitLab;
use super::answers::{MergeAnswer, Pipeline};
use crate::code_hosts::github::tail;
use crate::errors::{ConnectorFailed, Reason};
use crate::json::Num;
use crate::model::{Check, CheckState, Repository};
use crate::products::escapes::encode_component;
use crate::shape::shape;

shape! {
    /// A commit status: what GitLab's own CI posts for each job, and what a CI service outside it posts for the commit.
    struct StatusAnswer {
        id: Num,
        name: String,
        status: String,
        target_url?: Option<String>,
        description?: Option<String>,
    }

    struct JobAnswer {
        id: Num,
        name: String,
        status: String,
        allow_failure?: bool,
        web_url?: Option<String>,
        failure_reason?: Option<String>,
    }

    struct Downstream {
        status: String,
        web_url?: Option<String>,
    }

    /// A trigger job: it starts a child pipeline, or another project's, and its result is that pipeline's.
    struct BridgeAnswer {
        id: Num,
        name: String,
        status: String,
        allow_failure?: bool,
        web_url?: Option<String>,
        downstream("downstream_pipeline")?: Option<Downstream>,
    }
}

althar_kit::js::patterns! {
    /// A pipeline's job: its project, and its own id.
    JOB = new(r"^job:(\d+):(\d+)$");
}

/// What a check is, for telling GitLab's own pipeline jobs from the same job as a commit status: its name and where it points.
/// GitLab's commit statuses hold its pipeline's jobs as well as an outside CI's, so a job read from the pipeline is dropped
/// from the statuses.
type CheckKey = (String, String);

fn key_of(name: &str, url: Option<&String>) -> CheckKey {
    (name.to_owned(), url.cloned().unwrap_or_default())
}

/// A job's state. A failure the pipeline allows doesn't hold the merge request up.
pub fn job_state(status: &str, allow_failure: bool) -> CheckState {
    match status {
        "success" => CheckState::Passed,
        "failed" if allow_failure => CheckState::Neutral,
        "failed" => CheckState::Failed,
        "running" => CheckState::Running,
        "canceled" | "canceling" => CheckState::Cancelled,
        // A manual job hasn't run, and won't until someone starts it.
        "skipped" | "manual" => CheckState::Skipped,
        _ => CheckState::Queued,
    }
}

fn check(id: String, name: String, state: CheckState) -> Check {
    Check {
        id,
        name,
        state,
        url: None,
        workflow: None,
        started_at: None,
        completed_at: None,
        summary: None,
    }
}

/// The checks a commit status posts: the newest status each name has, less those a pipeline job already says.
fn status_checks(statuses: Vec<StatusAnswer>, pipeline: &[CheckKey]) -> Vec<Check> {
    let mut latest: Vec<StatusAnswer> = Vec::new();
    for status in statuses {
        let url = status.target_url.iter().flatten().next();
        if pipeline.contains(&key_of(&status.name, url)) {
            continue;
        }
        match latest.iter_mut().find(|known| known.name == status.name) {
            None => latest.push(status),
            Some(known) if known.id < status.id => *known = status,
            Some(_) => {}
        }
    }
    let checked = |status: StatusAnswer| Check {
        url: status.target_url.flatten(),
        summary: status.description.flatten(),
        ..check(
            format!("status:{}", status.id),
            status.name,
            job_state(&status.status, false),
        )
    };
    latest.into_iter().map(checked).collect()
}

/// Where a job is, from a check that is one.
fn job_in(check: &Check) -> Option<String> {
    let [_, project, job] = JOB.exec::<3>(&check.id)?;
    Some(format!("/projects/{}/jobs/{}", project?, job?))
}

impl GitLab {
    /// The newest of GitLab's own pipelines for a commit; one an outside CI made has no jobs to read.
    async fn pipeline_of(
        &self,
        repository: &Repository,
        sha: &str,
    ) -> Result<Option<Pipeline>, ConnectorFailed> {
        let project = self.project(repository);
        let at = format!("{project}/pipelines?sha={sha}&per_page=20");
        let pipelines: Vec<Pipeline> = self.http.cached(&at).await?;
        let own = |one: &Pipeline| one.source.as_deref() != Some("external");
        if let Some(pipeline) = pipelines.into_iter().find(own) {
            return Ok(Some(pipeline));
        }
        // A merged results pipeline runs on a merge commit, not on the head: the head's merge request says which.
        let at = format!("{project}/repository/commits/{sha}/merge_requests");
        let requests: Vec<MergeAnswer> = self.http.cached(&at).await?;
        let at_head =
            |one: &&MergeAnswer| one.is_open() && one.sha.iter().flatten().any(|head| head == sha);
        match requests.iter().find(at_head) {
            None => Ok(None),
            Some(open) => {
                let request = self.read(repository, open.iid).await?;
                Ok(request.head_pipeline.flatten())
            }
        }
    }

    pub(super) async fn checks(
        &self,
        repository: &Repository,
        sha: &str,
        _strict: bool,
    ) -> Result<Vec<Check>, ConnectorFailed> {
        // Commit statuses: GitLab's own CI posts one for each job, and a CI service outside it posts its own. Both are read
        // here, and a job that is also in the pipeline below is read once.
        let statuses = format!(
            "{}/repository/commits/{}/statuses?per_page=100&page=",
            self.project(repository),
            encode_component(sha)
        );
        let statuses = match self.cached_pages(&statuses).await {
            // A commit the project doesn't hold, as one on a fork is, has no statuses there: its checks are its pipeline's.
            Err(refused) if refused.reason == Reason::NotFound => Vec::new(),
            statuses => statuses?,
        };
        let Some(pipeline) = self.pipeline_of(repository, sha).await? else {
            return Ok(status_checks(statuses, &[]));
        };
        let on = pipeline
            .project_id
            .map_or_else(|| repository.id.clone(), |id| id.to_string());
        let at = format!("{}/projects/{on}/pipelines/{}", self.api, pipeline.id);
        let jobs = format!("{at}/jobs?per_page=100");
        let jobs: Vec<JobAnswer> = self.http.cached(&jobs).await?;
        // A child pipeline, or another project's, is started by a trigger job that the jobs leave out: its result is one check.
        let bridges = format!("{at}/bridges?per_page=100");
        let bridges: Vec<BridgeAnswer> = self.http.cached(&bridges).await?;
        // Each job's commit status is dropped from the statuses, by the job's name and its page, or its downstream pipeline's.
        let mut known: Vec<CheckKey> = Vec::new();
        let mut checks = Vec::new();
        for job in jobs {
            let url = job.web_url.flatten();
            known.push(key_of(&job.name, url.as_ref()));
            let state = job_state(&job.status, job.allow_failure == Some(true));
            checks.push(Check {
                url,
                summary: job.failure_reason.flatten(),
                // The job's project and id: where its log is.
                ..check(format!("job:{on}:{}", job.id), job.name, state)
            });
        }
        for bridge in bridges {
            let own = bridge.web_url.flatten();
            let started = bridge.downstream.flatten();
            let theirs = started.as_ref().and_then(|on| on.web_url.clone().flatten());
            known.push(key_of(&bridge.name, own.as_ref()));
            known.push(key_of(&bridge.name, theirs.as_ref()));
            let status = started.map_or(bridge.status, |started| started.status);
            let state = job_state(&status, bridge.allow_failure == Some(true));
            checks.push(Check {
                url: theirs.or(own),
                // No log of its own: the downstream pipeline's jobs have theirs.
                ..check(format!("bridge:{on}:{}", bridge.id), bridge.name, state)
            });
        }
        checks.extend(status_checks(statuses, &known));
        Ok(checks)
    }

    /// An archived trace may be sent from object storage, by a redirect `text` follows without the token. Refused or gone, it
    /// fails.
    pub(super) async fn check_log(
        &self,
        _repository: &Repository,
        check: &Check,
        whole: bool,
    ) -> Result<Option<String>, ConnectorFailed> {
        let Some(job) = job_in(check) else {
            return Ok(None);
        };
        let log = self.http.text(&format!("{}{job}/trace", self.api)).await?;
        Ok(Some(if whole { log } else { tail(&log) }))
    }

    /// A pipeline's job runs again as a new job, on the same commit.
    pub(super) async fn rerun(
        &self,
        _repository: &Repository,
        check: &Check,
    ) -> Result<bool, ConnectorFailed> {
        let Some(job) = job_in(check) else {
            return Ok(false);
        };
        let at = format!("{}{job}/retry", self.api);
        self.http.json::<Value>("POST", &at, None).await?;
        Ok(true)
    }
}
