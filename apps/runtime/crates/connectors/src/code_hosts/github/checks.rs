//! What ran on a commit: GitHub's check runs and statuses, and what a job of Actions says of itself, its log, its steps, its
//! workflow and what it kept.

use althar_kit::js::{Pattern, trim};
use base64::Engine as _;
use base64::alphabet;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig};
use serde_json::Value;

use super::GitHub;
use crate::errors::{ConnectorFailed, Reason};
use crate::http::{Page, paged};
use crate::json::Num;
use crate::model::{Annotation, Artifact, Check, CheckState, Repository, Step, WorkflowFile};
use crate::products::escapes::{branch_path, encode_component};
use crate::shape::shape;

/// How much of a failed check's log an agent reads: its end, where the failure is.
const LOG_LINES: usize = 150;
const LOG_CHARACTERS: usize = 12_000;

/// How many of a list a page holds.
const PAGE: usize = 100;

shape! {
    struct Suite { id: Num }
    struct RunOutput { title?: Option<String> }
    struct App { slug?: String }

    struct CheckRun {
        id: Num,
        name: String,
        status: String,
        check_suite?: Suite,
        started_at?: Option<String>,
        completed_at?: Option<String>,
        conclusion?: Option<String>,
        html_url?: Option<String>,
        details_url?: Option<String>,
        output?: RunOutput,
        app?: Option<App>,
    }

    struct CheckRuns { check_runs: Vec<CheckRun> }

    struct StatusAnswer {
        id: Num,
        context: String,
        state: String,
        target_url?: Option<String>,
        description?: Option<String>,
    }

    struct CombinedStatus { statuses: Vec<StatusAnswer> }

    struct WorkflowRun {
        check_suite_id: Num,
        name: Option<String>,
    }

    struct WorkflowRuns { workflow_runs: Vec<WorkflowRun> }

    /// What a check run reported beyond its title.
    struct Reported {
        summary?: Option<String>,
        text?: Option<String>,
    }

    struct Report { output?: Reported }

    struct AnnotationAnswer {
        path: String,
        start_line: Num,
        message: String,
        title?: Option<String>,
        annotation_level?: Option<String>,
    }

    struct StepAnswer {
        name: String,
        conclusion?: Option<String>,
    }

    struct JobSteps { steps?: Option<Vec<StepAnswer>> }

    struct JobRun { run_id: Num }

    struct JobAt {
        run_id: Num,
        head_sha: String,
    }

    struct RunPath { path: String }

    struct FileAnswer {
        content?: String,
        encoding?: String,
    }

    struct ArtifactAnswer {
        id: Num,
        name: String,
        size_in_bytes: Num,
        expired: bool,
    }

    struct Artifacts { artifacts: Vec<ArtifactAnswer> }
}

althar_kit::js::patterns! {
    /// A check run of Actions': its id is its job's.
    JOB = new(r"^run:(\d+):github-actions$");
    /// Any check run.
    RUN = new(r"^run:(\d+):");
    /// A whole commit's id, rather than a branch.
    COMMIT = any_case(r"^[0-9a-f]{40,64}$");
}

/// The end of a log.
pub fn tail(log: &str) -> String {
    let log = log.trim_end_matches(althar_kit::js::is_space);
    let lines: Vec<&str> = log.split('\n').collect();
    let last = lines.get(lines.len().saturating_sub(LOG_LINES)..);
    let last = last.unwrap_or_default().join("\n");
    let over = althar_kit::js::length(&last).saturating_sub(LOG_CHARACTERS);
    let mut units = 0;
    let within = last.char_indices().find(|(_, c)| {
        let from = units;
        units += c.len_utf16();
        from >= over
    });
    // The half of a character JavaScript's cut could leave is left out.
    let from = within.map_or(last.len(), |(at, _)| at);
    last.get(from..).unwrap_or_default().to_owned()
}

/// A check run's state from its status and conclusion.
pub fn check_run_state(status: &str, conclusion: Option<&str>) -> CheckState {
    match (status, conclusion) {
        ("completed", Some("success")) => CheckState::Passed,
        ("completed", Some("skipped")) => CheckState::Skipped,
        ("completed", Some("cancelled")) => CheckState::Cancelled,
        ("completed", Some("neutral" | "stale")) => CheckState::Neutral,
        ("completed", _) => CheckState::Failed,
        ("in_progress", _) => CheckState::Running,
        _ => CheckState::Queued,
    }
}

/// A file's bytes from base64, with the line ends GitHub writes it with.
fn unbased(text: &str) -> Vec<u8> {
    let config = GeneralPurposeConfig::new()
        .with_decode_allow_trailing_bits(true)
        .with_decode_padding_mode(base64::engine::DecodePaddingMode::Indifferent);
    let engine = GeneralPurpose::new(&alphabet::STANDARD, config);
    let kept: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    engine.decode(kept).unwrap_or_default()
}

impl CheckRun {
    fn slug(&self) -> &str {
        let app = self.app.iter().flatten().next();
        app.and_then(|app| app.slug.as_deref()).unwrap_or_default()
    }

    fn check(self, workflows: &[WorkflowRun]) -> Check {
        let workflow = self.check_suite.as_ref().map(|suite| {
            let own = workflows.iter().find(|run| run.check_suite_id == suite.id);
            own.and_then(|run| run.name.clone())
        });
        let conclusion = self.conclusion.iter().flatten().next();
        Check {
            id: format!("run:{}:{}", self.id, self.slug()),
            state: check_run_state(&self.status, conclusion.map(String::as_str)),
            name: self.name,
            url: self.html_url.flatten().or(self.details_url.flatten()),
            workflow,
            started_at: self.started_at,
            completed_at: self.completed_at,
            summary: self.output.and_then(|output| output.title.flatten()),
        }
    }
}

impl StatusAnswer {
    fn check(self) -> Check {
        Check {
            id: format!("status:{}", self.id),
            name: self.context,
            state: match self.state.as_str() {
                "success" => CheckState::Passed,
                "pending" => CheckState::Running,
                _ => CheckState::Failed,
            },
            url: self.target_url.flatten(),
            workflow: None,
            started_at: None,
            completed_at: None,
            summary: self.description.flatten(),
        }
    }
}

/// The id a check run's own id has in it, where the check is one the pattern reads.
fn id_in<'a>(pattern: &Pattern, check: &'a Check) -> Option<&'a str> {
    let [_, id] = pattern.exec::<2>(&check.id)?;
    id
}

impl GitHub {
    fn job(&self, repository: &Repository, id: &str) -> String {
        format!("{}/actions/jobs/{id}", self.repo(&repository.path))
    }

    pub(super) async fn checks(
        &self,
        repository: &Repository,
        sha: &str,
        strict: bool,
    ) -> Result<Vec<Check>, ConnectorFailed> {
        let here = self.repo(&repository.path);
        let at = &format!("{here}/commits/{}", encode_component(sha));
        let page_of = |page: usize| match page {
            1 => String::new(),
            page => format!("&page={page}"),
        };
        let runs = paged(1, |page| async move {
            let at = format!("{at}/check-runs?per_page=100{}", page_of(page));
            let items = self.http.cached::<CheckRuns>(&at).await?.check_runs;
            let next = (items.len() >= PAGE).then_some(page + 1);
            Ok(Page { items, next })
        })
        .await;
        let runs = match runs {
            // A fine-grained token is given no check runs, and GitHub refuses them: the commit's statuses are read alone.
            Err(refused) if refused.reason == Reason::Forbidden && !strict => Vec::new(),
            runs => runs?,
        };
        // Every page of the combined status: it holds the latest status GitHub has for each context, a hundred at a time.
        let statuses = paged(1, |page| async move {
            let at = format!("{at}/status?per_page=100{}", page_of(page));
            let items = self.http.cached::<CombinedStatus>(&at).await?.statuses;
            let next = (items.len() >= PAGE).then_some(page + 1);
            Ok(Page { items, next })
        })
        .await?;
        let jobs = |run: &CheckRun| run.slug() == "github-actions" && run.check_suite.is_some();
        let workflows = if runs.iter().any(jobs) {
            let by = if COMMIT.test(sha) {
                "head_sha"
            } else {
                "branch"
            };
            let at = format!(
                "{here}/actions/runs?{by}={}&per_page=100",
                encode_component(sha)
            );
            let runs = self.http.cached::<WorkflowRuns>(&at).await;
            runs.map(|runs| runs.workflow_runs).unwrap_or_default()
        } else {
            Vec::new()
        };
        let runs = runs.into_iter().map(|run| run.check(&workflows));
        Ok(runs
            .chain(statuses.into_iter().map(StatusAnswer::check))
            .collect())
    }

    /// Only GitHub Actions keeps logs Althar can read. GitHub answers with a redirect to the log in its storage, signed for a
    /// minute, which `text` follows without the token. Refused, or gone once kept long enough, it fails.
    pub(super) async fn check_log(
        &self,
        repository: &Repository,
        check: &Check,
        whole: bool,
    ) -> Result<Option<String>, ConnectorFailed> {
        let Some(id) = id_in(&JOB, check) else {
            return Ok(None);
        };
        let at = format!("{}/logs", self.job(repository, id));
        let log = self.http.text(&at).await?;
        Ok(Some(if whole { log } else { tail(&log) }))
    }

    pub(super) async fn check_annotations(
        &self,
        repository: &Repository,
        check: &Check,
    ) -> Result<Vec<Annotation>, ConnectorFailed> {
        let Some(id) = id_in(&RUN, check) else {
            return Ok(Vec::new());
        };
        let at = self.repo(&repository.path);
        let at = format!("{at}/check-runs/{id}/annotations?per_page=100");
        let rows: Vec<AnnotationAnswer> = self.http.get(&at).await?;
        let annotation = |row: AnnotationAnswer| Annotation {
            path: row.path,
            line: row.start_line,
            message: row.message,
            title: row.title.flatten().filter(|title| !title.is_empty()),
            level: row.annotation_level.flatten(),
        };
        Ok(rows.into_iter().map(annotation).collect())
    }

    pub(super) async fn check_steps(
        &self,
        repository: &Repository,
        check: &Check,
    ) -> Result<Option<Vec<Step>>, ConnectorFailed> {
        let Some(id) = id_in(&JOB, check) else {
            return Ok(None);
        };
        let job: JobSteps = self.http.get(&self.job(repository, id)).await?;
        let steps = job.steps.flatten().unwrap_or_default().into_iter();
        let step = |step: StepAnswer| Step {
            name: step.name,
            conclusion: step.conclusion.flatten(),
        };
        Ok(Some(steps.map(step).collect()))
    }

    /// A job's workflow file, as it was at the commit the job ran on: its run's own path, read at that commit.
    pub(super) async fn check_workflow(
        &self,
        repository: &Repository,
        check: &Check,
    ) -> Result<Option<WorkflowFile>, ConnectorFailed> {
        let Some(id) = id_in(&JOB, check) else {
            return Ok(None);
        };
        let here = self.repo(&repository.path);
        let job: JobAt = self.http.get(&self.job(repository, id)).await?;
        let run = format!("{here}/actions/runs/{}", job.run_id);
        let run: RunPath = self.http.get(&run).await?;
        // A called workflow's run names its caller's file with the ref after it: the file is before the "@".
        let path = run.path.split('@').next().unwrap_or_default();
        let at = format!(
            "{here}/contents/{}?ref={}",
            branch_path(path),
            encode_component(&job.head_sha)
        );
        let file: FileAnswer = self.http.get(&at).await?;
        let based = file.encoding.as_deref() == Some("base64");
        Ok(file.content.filter(|_| based).map(|content| WorkflowFile {
            path: path.to_owned(),
            text: String::from_utf8_lossy(&unbased(&content)).into_owned(),
        }))
    }

    pub(super) async fn check_artifacts(
        &self,
        repository: &Repository,
        check: &Check,
    ) -> Result<Vec<Artifact>, ConnectorFailed> {
        let Some(id) = id_in(&JOB, check) else {
            return Ok(Vec::new());
        };
        let job: JobRun = self.http.get(&self.job(repository, id)).await?;
        let at = format!(
            "{}/actions/runs/{}/artifacts?per_page=100",
            self.repo(&repository.path),
            job.run_id
        );
        let kept: Artifacts = self.http.get(&at).await?;
        let kept = kept.artifacts.into_iter().filter(|row| !row.expired);
        let artifact = |row: ArtifactAnswer| Artifact {
            id: row.id.to_string(),
            name: row.name,
            size: row.size_in_bytes,
        };
        Ok(kept.map(artifact).collect())
    }

    pub(super) async fn check_artifact(
        &self,
        repository: &Repository,
        id: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, ConnectorFailed> {
        let at = self.repo(&repository.path);
        let at = format!("{at}/actions/artifacts/{}/zip", encode_component(id));
        self.http.bytes(&at, max_bytes).await
    }

    /// A check run from another service (CodeQL, CircleCI's app) keeps its log there, but says what it found in its output.
    pub(super) async fn check_report(
        &self,
        repository: &Repository,
        check: &Check,
    ) -> Result<Option<String>, ConnectorFailed> {
        let Some(id) = id_in(&RUN, check) else {
            return Ok(None);
        };
        let at = format!("{}/check-runs/{id}", self.repo(&repository.path));
        let run: Report = self.http.get(&at).await?;
        let said = run.output.map(|output| [output.summary, output.text]);
        let said = said.into_iter().flatten().flatten().flatten();
        let said: Vec<String> = said.filter(|part| !trim(part).is_empty()).collect();
        Ok((!said.is_empty()).then(|| tail(&said.join("\n\n"))))
    }

    /// Only a GitHub Actions job runs again from here.
    pub(super) async fn rerun(
        &self,
        repository: &Repository,
        check: &Check,
    ) -> Result<bool, ConnectorFailed> {
        let Some(id) = id_in(&JOB, check) else {
            return Ok(false);
        };
        let at = format!("{}/rerun", self.job(repository, id));
        self.http.json::<Value>("POST", &at, None).await?;
        Ok(true)
    }
}
