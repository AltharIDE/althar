//! Bitbucket Cloud's releases (ADR-081, "A release"): it has none. A tag is made or deleted, never moved, and publishing puts the
//! release's files in the repository's Downloads. A run is a pipeline, and what one waits on is a manual step, which no API
//! runs: the person runs it from the pipeline's page. A pipeline runs again only whole, on the same commit. Docs relied on:
//! - tags: <https://developer.atlassian.com/cloud/bitbucket/rest/api-group-refs/>
//! - Downloads: <https://developer.atlassian.com/cloud/bitbucket/rest/api-group-downloads/>
//! - pipelines and their steps: <https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pipelines/>

use std::fmt::Write as _;

use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use super::answers::{Branch, Commit, Href, PerhapsPage, Values};
use super::{BitbucketCloud, PRODUCT};
use crate::code_hosts::releases::{
    Gate, GateKind, NewTag, Publishing, Release, ReleaseFile, ReleaseState, ReleaseUpload, Run,
    Tag, no_files, only_on_the_host, tag_taken,
};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::{Fields, Num};
use crate::model::{CheckState, Repository};
use crate::products::escapes::encode_component;
use crate::shape::shape;

/// How much of a file's hash its form is told apart by, in bytes.
const BOUNDARY_BYTES: usize = 12;

shape! {
    struct TagAnswer {
        name: String,
        target: Commit,
        links?: PerhapsPage,
    }

    struct FileLinks { own("self")?: Href }

    struct Download {
        name: String,
        size?: Option<Num>,
        links?: FileLinks,
    }

    struct State {
        name: String,
        result?: Option<Branch>,
        stage?: Option<Branch>,
    }

    struct PipelineAnswer {
        uuid: String,
        build_number: Num,
        state?: Option<State>,
        target: Fields,
    }

    struct Trigger { kind("type"): String }

    struct StepAnswer {
        uuid: String,
        name?: Option<String>,
        state?: Option<State>,
        trigger?: Option<Trigger>,
    }
}

althar_kit::js::patterns! {
    /// Bitbucket's refusal of a tag it has already.
    ALREADY_THERE = any_case(r"already exists");
    /// What starts a step a person runs.
    MANUAL = any_case(r"manual");
}

/// A pipeline's state, as a check's. One paused or halted waits on a manual step.
fn pipeline_state(state: Option<&State>) -> CheckState {
    let named = |of: &Option<Option<Branch>>, name: &str| {
        let of = of.iter().flatten().next();
        of.is_some_and(|of| of.name == name)
    };
    let Some(state) = state else {
        return CheckState::Queued;
    };
    match state.name.as_str() {
        "PENDING" | "PAUSED" | "HALTED" => CheckState::Queued,
        "IN_PROGRESS" | "RUNNING" if named(&state.stage, "PAUSED") => CheckState::Queued,
        "IN_PROGRESS" | "RUNNING" => CheckState::Running,
        _ if named(&state.result, "SUCCESSFUL") => CheckState::Passed,
        _ if named(&state.result, "STOPPED") => CheckState::Cancelled,
        _ => CheckState::Failed,
    }
}

impl PipelineAnswer {
    fn state(&self) -> CheckState {
        pipeline_state(self.state.iter().flatten().next())
    }

    /// The branch or tag it ran on, from its target.
    fn reference(&self) -> &str {
        let named = self.target.get("ref_name").and_then(Value::as_str);
        named.unwrap_or_default()
    }

    /// The commit it ran on.
    fn sha(&self) -> Option<String> {
        let commit = self.target.get("commit")?.get("hash")?;
        commit.as_str().map(str::to_owned)
    }

    fn page(&self, repository: &Repository) -> String {
        format!(
            "{}/pipelines/results/{}",
            repository.web_url, self.build_number
        )
    }
}

/// A Downloads upload, as Bitbucket takes it: a multipart form whose `files` are the file.
fn form_with(file: &ReleaseUpload, boundary: &str) -> Vec<u8> {
    // A name in quotes can't hold a quote or a line's end.
    let name = file.name.replace(['"', '\r', '\n'], "_");
    let kind = &file.media_type;
    let head = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"files\"; filename=\"{name}\"\r\nContent-Type: {kind}\r\n\r\n"
    );
    let foot = format!("\r\n--{boundary}--\r\n");
    [head.as_bytes(), &file.bytes, foot.as_bytes()].concat()
}

fn tag_of(repository: &Repository, answer: TagAnswer) -> Tag {
    let page = answer.links.and_then(|links| links.html);
    let own = || {
        let name = encode_component(&answer.name);
        format!("{}/src/{name}", repository.web_url)
    };
    Tag {
        url: Some(page.map_or_else(own, |page| page.href)),
        name: answer.name,
        commit: answer.target.hash,
    }
}

/// A tag as the release it is.
fn release_of(repository: &Repository, name: &str, files: Vec<ReleaseFile>) -> Release {
    Release {
        id: name.to_owned(),
        tag: name.to_owned(),
        name: None,
        state: ReleaseState::Tagged,
        url: Some(format!("{}/downloads/", repository.web_url)),
        files,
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

impl BitbucketCloud {
    pub(super) async fn commit_of(
        &self,
        repository: &Repository,
        reference: &str,
    ) -> Result<String, ConnectorFailed> {
        let commit = encode_component(reference);
        let at = format!("{}/commit/{commit}", self.repo(&repository.path));
        let commit: Commit = self.http.get(&at).await?;
        Ok(commit.hash)
    }

    fn tag_at(&self, repository: &Repository, name: &str) -> String {
        let name = encode_component(name);
        format!("{}/refs/tags/{name}", self.repo(&repository.path))
    }

    pub(super) async fn tag(
        &self,
        repository: &Repository,
        name: &str,
    ) -> Result<Option<Tag>, ConnectorFailed> {
        let found = self.http.get(&self.tag_at(repository, name)).await;
        Ok(if_there(found)?.map(|found| tag_of(repository, found)))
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
            // Bitbucket can't move a tag: it is deleted, then made again where it is asked to be.
            Some(_) => self.delete_tag(repository, name).await?,
            None => {}
        }
        let at = format!("{}/refs/tags", self.repo(&repository.path));
        let made = json!({ "name": name, "target": { "hash": commit } });
        match self.http.json::<TagAnswer>("POST", &at, Some(&made)).await {
            Ok(made) => Ok(tag_of(repository, made)),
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
        if_there(self.http.json::<Value>("DELETE", &at, None).await)?;
        Ok(())
    }

    async fn downloads(
        &self,
        repository: &Repository,
    ) -> Result<Vec<ReleaseFile>, ConnectorFailed> {
        let at = format!("{}/downloads?pagelen=100", self.repo(&repository.path));
        let answer: Values<Download> = self.http.get(&at).await?;
        let file = |file: Download| ReleaseFile {
            name: file.name,
            size: file.size.flatten(),
            url: file.links.and_then(|links| links.own).map(|own| own.href),
        };
        Ok(answer.0.into_iter().map(file).collect())
    }

    /// The tag as the release, with what Downloads holds: Bitbucket ties no file to a tag.
    pub(super) async fn release(
        &self,
        repository: &Repository,
        name: &str,
    ) -> Result<Option<Release>, ConnectorFailed> {
        if self.tag(repository, name).await?.is_none() {
            return Ok(None);
        }
        let files = self.downloads(repository).await?;
        Ok(Some(release_of(repository, name, files)))
    }

    pub(super) async fn publish_release(
        &self,
        repository: &Repository,
        name: &str,
        release: &Publishing,
    ) -> Result<Release, ConnectorFailed> {
        let files = release.files.as_deref().unwrap_or_default();
        if files.is_empty() {
            return Err(no_files(PRODUCT));
        }
        let there = self.downloads(repository).await?;
        let at = format!("{}/downloads", self.repo(&repository.path));
        for file in files {
            // Each file once: one there already, by its name, isn't put there again.
            if there.iter().any(|one| one.name == file.name) {
                continue;
            }
            let hash = Sha256::digest(&file.bytes);
            let mut boundary = "althar-".to_owned();
            for byte in hash.iter().take(BOUNDARY_BYTES) {
                // Writing to a text can't fail.
                let _ = write!(boundary, "{byte:02x}");
            }
            let form = form_with(file, &boundary);
            let kind = format!("multipart/form-data; boundary={boundary}");
            self.http.upload::<Value>(&at, &form, &kind).await?;
        }
        let after = self.release(repository, name).await;
        let after = after.map_err(ConnectorFailed::once_done)?;
        Ok(after.unwrap_or_else(|| release_of(repository, name, Vec::new())))
    }

    /// The manual steps a pipeline waits on.
    async fn gates_of(
        &self,
        repository: &Repository,
        pipeline: &PipelineAnswer,
    ) -> Result<Vec<Gate>, ConnectorFailed> {
        if pipeline.state() != CheckState::Queued {
            return Ok(Vec::new());
        }
        let repo = self.repo(&repository.path);
        let build = pipeline.build_number;
        let at = format!("{repo}/pipelines/{build}/steps?pagelen=100");
        let steps: Values<StepAnswer> = self.http.get(&at).await?;
        let waits = |step: &StepAnswer| {
            let trigger = step.trigger.iter().flatten().next();
            let state = step.state.iter().flatten().next();
            trigger.is_some_and(|trigger| MANUAL.test(&trigger.kind))
                && state.is_none_or(|state| state.name == "PENDING")
        };
        let gate = |step: StepAnswer| Gate {
            id: step.uuid,
            name: step
                .name
                .flatten()
                .unwrap_or_else(|| "a manual step".to_owned()),
            kind: GateKind::ManualStep,
            approvable: false,
            url: Some(pipeline.page(repository)),
        };
        Ok(steps.0.into_iter().filter(waits).map(gate).collect())
    }

    pub(super) async fn runs(
        &self,
        repository: &Repository,
        reference: &str,
    ) -> Result<Vec<Run>, ConnectorFailed> {
        let at = format!(
            "{}/pipelines?target.ref_name={}&sort=-created_on&pagelen=20",
            self.repo(&repository.path),
            encode_component(reference)
        );
        let pipelines: Values<PipelineAnswer> = self.http.get(&at).await?;
        let mut runs = Vec::new();
        for pipeline in pipelines.0 {
            if pipeline.reference() != reference {
                continue;
            }
            runs.push(Run {
                id: pipeline.build_number.to_string(),
                name: format!("Pipeline #{}", pipeline.build_number),
                reference: reference.to_owned(),
                sha: pipeline.sha(),
                state: pipeline.state(),
                url: Some(pipeline.page(repository)),
                gates: self.gates_of(repository, &pipeline).await?,
            });
        }
        Ok(runs)
    }

    pub(super) async fn approve_run(
        &self,
        _repository: &Repository,
        _run: &Run,
        gate: &Gate,
    ) -> Result<Run, ConnectorFailed> {
        Err(only_on_the_host(PRODUCT, gate))
    }

    /// A pipeline runs again only whole, as a new one on the same commit and ref: not its failed steps alone.
    pub(super) async fn rerun_failed(
        &self,
        repository: &Repository,
        run: &Run,
    ) -> Result<bool, ConnectorFailed> {
        let at = format!("{}/pipelines/{}", self.repo(&repository.path), run.id);
        self.run_again(repository, &at).await
    }
}
