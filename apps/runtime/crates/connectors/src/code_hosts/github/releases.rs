//! GitHub's releases (ADR-081, "A release"): a tag is a ref made through the Git database, a release is drafted (here, by
//! release.yml) and published by turning its draft off, a run is an Actions workflow run, and what one waits on is an
//! environment's required reviewers. Docs relied on:
//! - refs: <https://docs.github.com/en/rest/git/refs>
//! - releases: <https://docs.github.com/en/rest/releases/releases>
//! - runs: <https://docs.github.com/en/rest/actions/workflow-runs> (pending deployments, reviewing them, re-running failed
//!   jobs)

use serde_json::{Value, json};

use super::{GitHub, PRODUCT};
use crate::code_hosts::releases::{
    Gate, GateKind, NewTag, Publishing, Release, ReleaseFile, ReleaseState, Run, Tag, no_draft,
    not_approvable, tag_taken,
};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::{Num, fields, number_in};
use crate::model::{CheckState, Repository};
use crate::products::escapes::encode_component;
use crate::shape::shape;

shape! {
    struct GitObject {
        sha: String,
        kind("type"): String,
    }

    /// A ref, or a tag's own object: what either points at.
    struct Pointer { object: GitObject }

    struct Asset {
        name: String,
        size?: Option<Num>,
        browser_download_url?: Option<String>,
    }

    struct ReleaseAnswer {
        id: Num,
        tag_name: String,
        name?: Option<String>,
        draft: bool,
        html_url?: Option<String>,
        assets?: Vec<Asset>,
    }

    struct RunAnswer {
        id: Num,
        name?: Option<String>,
        head_branch?: Option<String>,
        head_sha?: Option<String>,
        status?: Option<String>,
        conclusion?: Option<String>,
        html_url?: Option<String>,
    }

    struct RunsAnswer { workflow_runs: Vec<RunAnswer> }

    struct Environment {
        id: Num,
        name: String,
    }

    struct Pending {
        environment: Environment,
        current_user_can_approve?: bool,
    }
}

althar_kit::js::patterns! {
    /// GitHub's refusal of a ref made already.
    ALREADY_THERE = any_case(r"already exists");
}

impl RunAnswer {
    /// Its state, as a check's: `waiting` (for an environment's reviewers) and `requested` are still to run.
    fn state(&self) -> CheckState {
        let said = |field: &Option<Option<String>>| field.clone().flatten().unwrap_or_default();
        let conclusion = said(&self.conclusion);
        match (said(&self.status).as_str(), conclusion.as_str()) {
            ("completed", "success") => CheckState::Passed,
            ("completed", "skipped") => CheckState::Skipped,
            ("completed", "cancelled") => CheckState::Cancelled,
            ("completed", "neutral") => CheckState::Neutral,
            ("completed", _) => CheckState::Failed,
            ("in_progress", _) => CheckState::Running,
            _ => CheckState::Queued,
        }
    }
}

impl ReleaseAnswer {
    fn release(self) -> Release {
        let file = |asset: Asset| ReleaseFile {
            name: asset.name,
            size: asset.size.flatten(),
            url: asset.browser_download_url.flatten(),
        };
        let files = self.assets.unwrap_or_default().into_iter();
        Release {
            id: self.id.to_string(),
            tag: self.tag_name,
            name: self.name.flatten(),
            state: if self.draft {
                ReleaseState::Draft
            } else {
                ReleaseState::Published
            },
            url: self.html_url.flatten(),
            files: files.map(file).collect(),
        }
    }
}

fn tag_on(repository: &Repository, name: &str, commit: &str) -> Tag {
    Tag {
        name: name.to_owned(),
        commit: commit.to_owned(),
        url: Some(format!(
            "{}/releases/tag/{}",
            repository.web_url,
            encode_component(name)
        )),
    }
}

impl GitHub {
    pub(super) async fn tag(
        &self,
        repository: &Repository,
        name: &str,
    ) -> Result<Option<Tag>, ConnectorFailed> {
        let here = self.repo(&repository.path);
        let at = format!("{here}/git/ref/tags/{}", encode_component(name));
        let mut object = match self.http.get::<Pointer>(&at).await {
            Ok(pointer) => pointer.object,
            Err(refused) if refused.reason == Reason::NotFound => return Ok(None),
            Err(refused) => return Err(refused),
        };
        // An annotated tag points at its tag object: the commit is under it.
        for _ in 0..4 {
            if object.kind != "tag" {
                break;
            }
            let at = format!("{here}/git/tags/{}", object.sha);
            object = self.http.get::<Pointer>(&at).await?.object;
        }
        Ok(Some(tag_on(repository, name, &object.sha)))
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
        let here = self.repo(&repository.path);
        match self.tag(repository, name).await? {
            Some(now) if now.commit == *commit => return Ok(now),
            Some(now) if !moves => return Err(tag_taken(PRODUCT, name, &now.commit)),
            Some(_) => {
                let at = format!("{here}/git/refs/tags/{}", encode_component(name));
                let to = json!({ "sha": commit, "force": true });
                self.http.json::<Value>("PATCH", &at, Some(&to)).await?;
            }
            None => {
                let made = json!({ "ref": format!("refs/tags/{name}"), "sha": commit });
                let asked = self
                    .http
                    .json::<Value>("POST", &format!("{here}/git/refs"), Some(&made))
                    .await;
                match asked {
                    Ok(_) => {}
                    // Made meanwhile by someone else: as it now stands, it is this one, or taken.
                    Err(refused)
                        if refused.status == Some(422) && ALREADY_THERE.test(&refused.message) =>
                    {
                        match self.tag(repository, name).await? {
                            None => return Err(refused),
                            Some(made) if made.commit == *commit => {}
                            Some(made) => return Err(tag_taken(PRODUCT, name, &made.commit)),
                        }
                    }
                    Err(refused) => return Err(refused),
                }
            }
        }
        Ok(tag_on(repository, name, commit))
    }

    pub(super) async fn delete_tag(
        &self,
        repository: &Repository,
        name: &str,
    ) -> Result<(), ConnectorFailed> {
        let here = self.repo(&repository.path);
        let at = format!("{here}/git/refs/tags/{}", encode_component(name));
        match self.http.json::<Value>("DELETE", &at, None).await {
            Ok(_) => Ok(()),
            // GitHub answers 422 for a ref already gone: only one that then isn't there is gone.
            Err(refused) if refused.reason == Reason::NotFound || refused.status == Some(422) => {
                match self.tag(repository, name).await? {
                    None => Ok(()),
                    Some(_) => Err(refused),
                }
            }
            Err(refused) => Err(refused),
        }
    }

    /// Every release, drafts included (only the list has drafts, to an account that can push): the tag's, newest first.
    async fn release_answer(
        &self,
        repository: &Repository,
        name: &str,
    ) -> Result<Option<ReleaseAnswer>, ConnectorFailed> {
        let at = format!("{}/releases?per_page=100", self.repo(&repository.path));
        let releases: Vec<ReleaseAnswer> = self.http.get(&at).await?;
        Ok(releases.into_iter().find(|one| one.tag_name == name))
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
        let now = self.release_answer(repository, name).await?;
        let now = now.ok_or_else(|| no_draft(PRODUCT, name))?;
        if !now.draft {
            return Ok(now.release());
        }
        let given = |text: &Option<String>| text.as_ref().map(|text| json!(text));
        let public = fields([
            ("draft", Some(json!(false))),
            ("name", given(&release.name)),
            ("body", given(&release.notes)),
        ]);
        let at = format!("{}/releases/{}", self.repo(&repository.path), now.id);
        let made: ReleaseAnswer = self.http.json("PATCH", &at, Some(&public)).await?;
        Ok(made.release())
    }

    fn actions_run(&self, repository: &Repository, id: impl std::fmt::Display) -> String {
        format!("{}/actions/runs/{id}", self.repo(&repository.path))
    }

    async fn gates_of(
        &self,
        repository: &Repository,
        run: &RunAnswer,
    ) -> Result<Vec<Gate>, ConnectorFailed> {
        if run.status.iter().flatten().next().map(String::as_str) != Some("waiting") {
            return Ok(Vec::new());
        }
        let at = self.actions_run(repository, run.id);
        let pending: Vec<Pending> = self.http.get(&format!("{at}/pending_deployments")).await?;
        let gate = |deployment: Pending| Gate {
            id: deployment.environment.id.to_string(),
            name: deployment.environment.name,
            kind: GateKind::Environment,
            // GitHub says whether the account is among its reviewers, and isn't stopped by "Prevent self-review".
            approvable: deployment.current_user_can_approve == Some(true),
            url: run.html_url.clone().flatten(),
        };
        Ok(pending.into_iter().map(gate).collect())
    }

    async fn run_of(
        &self,
        repository: &Repository,
        run: RunAnswer,
    ) -> Result<Run, ConnectorFailed> {
        let gates = self.gates_of(repository, &run).await?;
        let state = run.state();
        let name = run.name.flatten();
        Ok(Run {
            id: run.id.to_string(),
            name: name.unwrap_or_else(|| format!("Run {}", run.id)),
            reference: run.head_branch.flatten().unwrap_or_default(),
            sha: run.head_sha.flatten(),
            state,
            url: run.html_url.flatten(),
            gates,
        })
    }

    pub(super) async fn runs(
        &self,
        repository: &Repository,
        reference: &str,
    ) -> Result<Vec<Run>, ConnectorFailed> {
        // A tag's push runs with the tag as its "branch", which the filter takes too.
        let at = format!(
            "{}/actions/runs?branch={}&per_page=20",
            self.repo(&repository.path),
            encode_component(reference)
        );
        let answer: RunsAnswer = self.http.get(&at).await?;
        let mut runs = Vec::new();
        for run in answer.workflow_runs {
            if run.head_branch.iter().flatten().next().map(String::as_str) == Some(reference) {
                runs.push(self.run_of(repository, run).await?);
            }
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
        let approved = json!({
            "environment_ids": [number_in(&gate.id).map(|id| Num(id).value())],
            "state": "approved",
            "comment": "Approved through Althar, on the person’s word.",
        });
        let at = self.actions_run(repository, &run.id);
        let pending = format!("{at}/pending_deployments");
        let asked = self
            .http
            .json::<Value>("POST", &pending, Some(&approved))
            .await;
        asked.map_err(|refused| {
            if refused.reason == Reason::Forbidden || refused.status == Some(422) {
                not_approvable(PRODUCT, gate)
            } else {
                refused
            }
        })?;
        let reading = async {
            let now: RunAnswer = self.http.get(&at).await?;
            self.run_of(repository, now).await
        };
        reading.await.map_err(ConnectorFailed::once_done)
    }

    pub(super) async fn rerun_failed(
        &self,
        repository: &Repository,
        run: &Run,
    ) -> Result<bool, ConnectorFailed> {
        let at = self.actions_run(repository, &run.id);
        let at = format!("{at}/rerun-failed-jobs");
        self.http.json::<Value>("POST", &at, None).await?;
        Ok(true)
    }
}
