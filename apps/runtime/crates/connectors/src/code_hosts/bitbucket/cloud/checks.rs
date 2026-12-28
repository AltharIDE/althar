//! What ran on a commit on Bitbucket Cloud: its commit statuses, Pipelines' runs among them, which keep their steps' logs and
//! run again whole.

use serde_json::{Value, json};

use super::BitbucketCloud;
use super::answers::{Branch, Values};
use crate::code_hosts::github::tail;
use crate::errors::ConnectorFailed;
use crate::http::without_trailing_slashes;
use crate::json::Fields;
use crate::model::{Check, CheckState, Repository};
use crate::products::escapes::encode_component;
use crate::shape::shape;

shape! {
    struct StatusAnswer {
        key: String,
        name?: Option<String>,
        state: String,
        url?: Option<String>,
        description?: Option<String>,
    }

    /// A pipeline's target: where it ran (a branch, or a pull request's), at which commit, sent back as it is to run it again.
    struct PipelineAnswer { target: Fields }

    struct StepState { result?: Option<Branch> }

    struct StepAnswer {
        uuid: String,
        state?: Option<StepState>,
    }
}

althar_kit::js::patterns! {
    /// Where a run's page is, under its repository's: its build number.
    RUN = new(r"^/(?:pipelines/results|addon/pipelines/home#!/results)/(\d+)");
    /// A check that is a Pipelines run.
    PIPELINE = new(r"^pipeline:(\d+)$");
}

/// A commit status's state; anything Bitbucket adds later is neither a pass nor a failure.
pub fn status_state(state: &str) -> CheckState {
    match state {
        "SUCCESSFUL" => CheckState::Passed,
        "FAILED" => CheckState::Failed,
        "INPROGRESS" => CheckState::Running,
        "STOPPED" => CheckState::Cancelled,
        _ => CheckState::Neutral,
    }
}

/// Where a commit status points at a Pipelines run of this repository: its build number.
fn pipeline_of<'a>(repository: &Repository, url: Option<&'a str>) -> Option<&'a str> {
    let home = without_trailing_slashes(&repository.web_url);
    let url = url?;
    let ours = url.get(..home.len())?.to_lowercase() == home.to_lowercase();
    let [_, build] = RUN.exec::<2>(url.get(home.len()..).filter(|_| ours)?)?;
    build
}

impl StatusAnswer {
    fn check(self, repository: &Repository) -> Check {
        let url = self.url.flatten();
        // A Pipelines run by its build number, where its steps' logs are.
        let id = match pipeline_of(repository, url.as_deref()) {
            None => format!("status:{}", self.key),
            Some(build) => format!("pipeline:{build}"),
        };
        Check {
            id,
            name: self.name.flatten().unwrap_or(self.key),
            state: status_state(&self.state),
            url,
            workflow: None,
            started_at: None,
            completed_at: None,
            summary: self.description.flatten().filter(|said| !said.is_empty()),
        }
    }
}

impl StepAnswer {
    fn failed(&self) -> bool {
        let state = self.state.iter().flatten().next();
        let result = state.and_then(|state| state.result.iter().flatten().next());
        result.is_some_and(|result| matches!(result.name.as_str(), "FAILED" | "ERROR"))
    }
}

impl BitbucketCloud {
    pub(super) async fn checks(
        &self,
        repository: &Repository,
        sha: &str,
        _strict: bool,
    ) -> Result<Vec<Check>, ConnectorFailed> {
        let sha = encode_component(sha);
        let repo = self.repo(&repository.path);
        let at = format!("{repo}/commit/{sha}/statuses?pagelen=100");
        let statuses: Values<StatusAnswer> = self.http.cached(&at).await?;
        let statuses = statuses.0.into_iter();
        Ok(statuses.map(|status| status.check(repository)).collect())
    }

    /// Where a check's run is, from a check that is a Pipelines one.
    fn run_of(&self, repository: &Repository, check: &Check) -> Option<String> {
        let [_, build] = PIPELINE.exec::<2>(&check.id)?;
        let repo = self.repo(&repository.path);
        Some(format!("{repo}/pipelines/{}", build?))
    }

    pub(super) async fn check_log(
        &self,
        repository: &Repository,
        check: &Check,
        whole: bool,
    ) -> Result<Option<String>, ConnectorFailed> {
        let Some(run) = self.run_of(repository, check) else {
            return Ok(None);
        };
        let steps: Values<StepAnswer> = self.http.get(&format!("{run}/steps?pagelen=100")).await?;
        let Some(failed) = steps.0.iter().find(|step| step.failed()) else {
            return Ok(None);
        };
        // A finished step's log has moved to storage elsewhere; Bitbucket redirects there, and `text` follows without the token.
        let at = format!("{run}/steps/{}/log", encode_component(&failed.uuid));
        let log = self.http.text(&at).await?;
        Ok(Some(if whole { log } else { tail(&log) }))
    }

    /// Runs a pipeline again, as a new one on the same commit and branch.
    pub(super) async fn run_again(
        &self,
        repository: &Repository,
        run: &str,
    ) -> Result<bool, ConnectorFailed> {
        let run: PipelineAnswer = self.http.get(run).await?;
        let body = json!({ "target": run.target });
        let at = format!("{}/pipelines", self.repo(&repository.path));
        self.http.json::<Value>("POST", &at, Some(&body)).await?;
        Ok(true)
    }

    /// A pipeline runs again only whole: not a step of its own.
    pub(super) async fn rerun(
        &self,
        repository: &Repository,
        check: &Check,
    ) -> Result<bool, ConnectorFailed> {
        match self.run_of(repository, check) {
            None => Ok(false),
            Some(run) => self.run_again(repository, &run).await,
        }
    }
}
