//! The fake's releases, as each product's adapter has them (ADR-081, "A release"): tags made, moved and deleted; GitHub's
//! drafts published, GitLab's releases made, Bitbucket Cloud's files put in Downloads, and Data Center's tag alone; runs on a
//! tag that wait on a gate, approved where the account may, and failed ones run again. A test acts as CI and as other people:
//! it starts runs, drafts releases, and moves branches.

use std::collections::HashMap;

use ring::digest::{SHA1_FOR_LEGACY_USE_ONLY, digest};
use serde::Serialize;

use super::FakeService;
use super::repositories::key_of;
use crate::code_hosts::releases::{
    Gate, GateKind, NewTag, Publishing, Release, ReleaseFile, ReleaseState, ReleaseWay, Run, Tag,
    another_services, no_draft, no_files, no_releases, not_approvable, only_on_the_host, tag_taken,
};
use crate::errors::ConnectorFailed;
use crate::json::Num;
use crate::model::{CheckState, Product, Repository, not_our_build};
use crate::products::escapes::encode_component;

/// How each product releases, as its adapter says.
pub fn releasing_of(product: Product) -> ReleaseWay {
    match product {
        Product::GitLab => ReleaseWay::Made,
        Product::BitbucketCloud => ReleaseWay::Downloads,
        Product::BitbucketDataCenter => ReleaseWay::Tag,
        _ => ReleaseWay::Draft,
    }
}

/// A gate a run waits on, as a test starts it: the kind its product has unless said; the account may give it unless said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FakeGate {
    /// Its name.
    pub name: String,
    /// What it is.
    pub kind: Option<GateKind>,
    /// Whether the account may give it.
    pub approvable: bool,
}

/// A run CI starts, as `start_run` takes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FakeRun {
    /// The branch or tag it is on.
    pub reference: String,
    /// Its name: `release` unless said.
    pub name: Option<String>,
    /// Where it stands: waiting on its gates, else running, unless said.
    pub state: Option<CheckState>,
    /// What it waits on.
    pub gates: Vec<FakeGate>,
}

/// A tag made or moved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PushedTag {
    /// Its name.
    pub name: String,
    /// The commit it is on.
    pub commit: String,
    /// Whether it was on another before.
    pub moved: bool,
}

/// A gate given, by the run it was on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Approval {
    /// The run's id.
    pub run: String,
    /// The gate's.
    pub gate: String,
}

/// A branch or a tag of a repository's: its path in lower case, and the name.
type At = (String, String);

struct Kept {
    id: String,
    name: String,
    draft: bool,
    files: Vec<ReleaseFile>,
}

struct RunOf {
    path: String,
    run: Run,
}

/// The tags, releases, files and runs a fake has.
#[derive(Default)]
pub(super) struct Releases {
    /// Where each branch a test moved is.
    heads: HashMap<At, String>,
    tags: HashMap<At, String>,
    releases: HashMap<At, Kept>,
    downloads: HashMap<String, Vec<ReleaseFile>>,
    runs: Vec<RunOf>,
    pushed: Vec<PushedTag>,
    deleted: Vec<String>,
    approvals: Vec<Approval>,
    published: Vec<String>,
    reran: Vec<String>,
    ids: u64,
}

impl Releases {
    fn next_id(&mut self) -> String {
        self.ids += 1;
        self.ids.to_string()
    }

    fn run(&mut self, id: &str) -> Option<&mut Run> {
        let run = self.runs.iter_mut().find(|of| of.run.id == id);
        run.map(|of| &mut of.run)
    }
}

/// `path name`, in a repository.
fn at(repository: &Repository, name: &str) -> At {
    (key_of(&repository.path), name.to_owned())
}

/// A commit, or enough of one to be told by.
fn is_commit(reference: &str) -> bool {
    (7..=64).contains(&reference.len()) && reference.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// The commit a branch no test moved is at: one of its own.
fn first_commit((path, branch): &At) -> String {
    let named = format!("{path} {branch}");
    let sha = digest(&SHA1_FOR_LEGACY_USE_ONLY, named.as_bytes());
    let bytes = sha.as_ref().iter();
    bytes.map(|byte| format!("{byte:02x}")).collect()
}

fn tag_url(repository: &Repository, name: &str) -> String {
    let name = encode_component(name);
    format!("{}/releases/tag/{name}", repository.web_url)
}

fn tag_of(repository: &Repository, name: &str, commit: &str) -> Tag {
    Tag {
        name: name.to_owned(),
        commit: commit.to_owned(),
        url: Some(tag_url(repository, name)),
    }
}

/// A tag that is the release, as the Bitbuckets have it.
fn tagged(name: &str, url: Option<String>, files: Vec<ReleaseFile>) -> Release {
    Release {
        id: name.to_owned(),
        tag: name.to_owned(),
        name: None,
        state: ReleaseState::Tagged,
        url,
        files,
    }
}

fn said(kept: &Kept, tag: &str, url: Option<String>) -> Release {
    Release {
        id: kept.id.clone(),
        tag: tag.to_owned(),
        name: Some(kept.name.clone()),
        state: if kept.draft {
            ReleaseState::Draft
        } else {
            ReleaseState::Published
        },
        url,
        files: kept.files.clone(),
    }
}

impl FakeService {
    pub(super) async fn commit_of(
        &self,
        repository: &Repository,
        reference: &str,
    ) -> Result<String, ConnectorFailed> {
        self.called("commitOf").await?;
        let state = self.lock();
        let releases = &state.releases;
        let at = at(repository, reference);
        if let Some(tagged) = releases.tags.get(&at) {
            return Ok(tagged.clone());
        }
        if is_commit(reference) {
            return Ok(reference.to_owned());
        }
        // A branch: the default branch, or any a test moved.
        match releases.heads.get(&at) {
            Some(head) => Ok(head.clone()),
            None if reference == repository.default_branch => Ok(first_commit(&at)),
            None => Err(self.missing(format!("commit or branch {reference}"))),
        }
    }

    pub(super) async fn tag(
        &self,
        repository: &Repository,
        name: &str,
    ) -> Result<Option<Tag>, ConnectorFailed> {
        self.called("tag").await?;
        let state = self.lock();
        let commit = state.releases.tags.get(&at(repository, name));
        Ok(commit.map(|commit| tag_of(repository, name, commit)))
    }

    pub(super) async fn push_tag(
        &self,
        repository: &Repository,
        wanted: &NewTag,
    ) -> Result<Tag, ConnectorFailed> {
        self.called("pushTag").await?;
        let NewTag {
            name,
            commit,
            moves,
        } = wanted;
        let releases = &mut self.lock().releases;
        let at = at(repository, name);
        let now = releases.tags.get(&at);
        if now != Some(commit) {
            if let Some(now) = now
                && !moves
            {
                return Err(tag_taken(self.product, name, now));
            }
            let moved = now.is_some();
            releases.tags.insert(at, commit.clone());
            releases.pushed.push(PushedTag {
                name: name.clone(),
                commit: commit.clone(),
                moved,
            });
        }
        Ok(tag_of(repository, name, commit))
    }

    pub(super) async fn delete_tag(
        &self,
        repository: &Repository,
        name: &str,
    ) -> Result<(), ConnectorFailed> {
        self.called("deleteTag").await?;
        let releases = &mut self.lock().releases;
        if releases.tags.remove(&at(repository, name)).is_some() {
            releases.deleted.push(name.to_owned());
        }
        Ok(())
    }

    fn release_of(
        &self,
        releases: &Releases,
        repository: &Repository,
        name: &str,
    ) -> Option<Release> {
        let at = at(repository, name);
        let there = || releases.tags.contains_key(&at);
        match releasing_of(self.product) {
            ReleaseWay::Tag => {
                there().then(|| tagged(name, Some(tag_url(repository, name)), Vec::new()))
            }
            ReleaseWay::Downloads => there().then(|| {
                let files = releases.downloads.get(&at.0).cloned();
                let url = format!("{}/downloads/", repository.web_url);
                tagged(name, Some(url), files.unwrap_or_default())
            }),
            ReleaseWay::Draft | ReleaseWay::Made => {
                let kept = releases.releases.get(&at)?;
                Some(said(kept, name, Some(tag_url(repository, name))))
            }
        }
    }

    pub(super) async fn release(
        &self,
        repository: &Repository,
        name: &str,
    ) -> Result<Option<Release>, ConnectorFailed> {
        self.called("release").await?;
        Ok(self.release_of(&self.lock().releases, repository, name))
    }

    pub(super) async fn publish_release(
        &self,
        repository: &Repository,
        name: &str,
        wanted: &Publishing,
    ) -> Result<Release, ConnectorFailed> {
        self.called("publishRelease").await?;
        let releases = &mut self.lock().releases;
        let at = at(repository, name);
        match releasing_of(self.product) {
            ReleaseWay::Tag => return Err(no_releases(self.product)),
            ReleaseWay::Downloads => {
                let files = wanted.files.as_deref().unwrap_or_default();
                if files.is_empty() {
                    return Err(no_files(self.product));
                }
                let there = releases.downloads.entry(at.0).or_default();
                let new = |name: &str| !there.iter().any(|one| one.name == name);
                let added = files.iter().filter(|file| new(&file.name));
                let mut added: Vec<ReleaseFile> = added
                    .map(|file| ReleaseFile {
                        name: file.name.clone(),
                        size: Some(Num(file.bytes.len() as f64)),
                        url: Some(format!("{}/downloads/{}", repository.web_url, file.name)),
                    })
                    .collect();
                if !added.is_empty() {
                    there.append(&mut added);
                    releases.published.push(name.to_owned());
                }
            }
            ReleaseWay::Made => {
                if !releases.releases.contains_key(&at) {
                    if !releases.tags.contains_key(&at) {
                        return Err(self.refused_as(422, "Tag does not exist"));
                    }
                    let kept = Kept {
                        id: format!("release-{}", releases.next_id()),
                        name: wanted.name.clone().unwrap_or_else(|| name.to_owned()),
                        draft: false,
                        files: Vec::new(),
                    };
                    releases.releases.insert(at, kept);
                    releases.published.push(name.to_owned());
                }
            }
            ReleaseWay::Draft => {
                let Some(found) = releases.releases.get_mut(&at) else {
                    return Err(no_draft(self.product, name));
                };
                if std::mem::take(&mut found.draft) {
                    if let Some(name) = &wanted.name {
                        found.name.clone_from(name);
                    }
                    releases.published.push(name.to_owned());
                }
            }
        }
        // Only a tag nobody made, on Bitbucket Cloud, has nothing to read back.
        let after = self.release_of(releases, repository, name);
        Ok(after.unwrap_or_else(|| tagged(name, None, Vec::new())))
    }

    pub(super) async fn runs(
        &self,
        repository: &Repository,
        reference: &str,
    ) -> Result<Vec<Run>, ConnectorFailed> {
        self.called("runs").await?;
        let path = key_of(&repository.path);
        let state = self.lock();
        let runs = state.releases.runs.iter().rev();
        let runs = runs.filter(|of| of.path == path && of.run.reference == reference);
        Ok(runs.map(|of| of.run.clone()).collect())
    }

    pub(super) async fn approve_run(
        &self,
        _repository: &Repository,
        run: &Run,
        gate: &Gate,
    ) -> Result<Run, ConnectorFailed> {
        self.called("approveRun").await?;
        if self.product == Product::BitbucketCloud {
            return Err(only_on_the_host(self.product, gate));
        }
        if self.product == Product::BitbucketDataCenter {
            return Err(another_services(self.product, run));
        }
        let releases = &mut self.lock().releases;
        let Some(now) = releases.run(&run.id) else {
            return Err(self.missing(format!("run {}", run.id)));
        };
        // As GitHub: what doesn't wait (given already, or never asked) can't be given.
        let Some(waiting) = now.gates.iter().find(|one| one.id == gate.id) else {
            let message = format!("{} isn’t waiting", gate.name);
            return Err(self.refused_as(422, &message));
        };
        if !waiting.approvable {
            return Err(not_approvable(self.product, waiting));
        }
        now.gates.retain(|one| one.id != gate.id);
        if now.gates.is_empty() {
            now.state = CheckState::Running;
        }
        let after = now.clone();
        releases.approvals.push(Approval {
            run: run.id.clone(),
            gate: gate.id.clone(),
        });
        Ok(after)
    }

    pub(super) async fn rerun_failed(
        &self,
        repository: &Repository,
        run: &Run,
    ) -> Result<bool, ConnectorFailed> {
        self.called("rerunFailed").await?;
        if self.product == Product::BitbucketDataCenter {
            let url = run.url.as_deref();
            return Err(not_our_build(self.product, &run.name, url));
        }
        let releases = &mut self.lock().releases;
        let Some(at) = releases.runs.iter().position(|of| of.run.id == run.id) else {
            return Err(self.missing(format!("run {}", run.id)));
        };
        let now = releases.runs[at].run.clone();
        if now.state != CheckState::Failed {
            return Ok(false);
        }
        releases.reran.push(run.id.clone());
        // Bitbucket runs the pipeline again whole, as a new one; the others run the failed jobs again within it.
        if self.product == Product::BitbucketCloud {
            let path = releases.runs[at].path.clone();
            let id = releases.next_id();
            let run = Run {
                name: format!("Pipeline #{id}"),
                state: CheckState::Running,
                url: Some(format!("{}/pipelines/results/{id}", repository.web_url)),
                id,
                ..now
            };
            releases.runs.push(RunOf { path, run });
        } else {
            releases.runs[at].run.state = CheckState::Running;
        }
        Ok(true)
    }

    /// A branch's head moves, as a push or a merge moves it. Each branch starts at a commit of its own.
    pub fn move_branch(&self, path: &[&str], branch: &str, commit: &str) {
        let at = (key_of(path), branch.to_owned());
        let releases = &mut self.lock().releases;
        releases.heads.insert(at, commit.to_owned());
    }

    /// Someone else tags a commit on the host.
    pub fn tag_by_hand(&self, path: &[&str], name: &str, commit: &str) {
        let at = (key_of(path), name.to_owned());
        let releases = &mut self.lock().releases;
        releases.tags.insert(at, commit.to_owned());
        releases.pushed.push(PushedTag {
            name: name.to_owned(),
            commit: commit.to_owned(),
            moved: false,
        });
    }

    /// CI starts a run on a branch or a tag.
    pub fn start_run(&self, path: &[&str], wanted: FakeRun) -> Run {
        let releases = &mut self.lock().releases;
        let id = releases.next_id();
        let url = format!("https://fake.example/{}/runs/{id}", path.join("/"));
        let own_kind = match self.product {
            Product::GitLab => GateKind::Deployment,
            Product::BitbucketCloud => GateKind::ManualStep,
            _ => GateKind::Environment,
        };
        // A manual step on Bitbucket Cloud is the person's alone; Data Center's builds have nothing Althar gives.
        let theirs = matches!(
            self.product,
            Product::BitbucketCloud | Product::BitbucketDataCenter
        );
        let waits = !wanted.gates.is_empty();
        let gates = wanted.gates.into_iter().enumerate();
        let gates = gates.map(|(index, gate)| Gate {
            id: format!("gate-{id}-{index}"),
            name: gate.name,
            kind: gate.kind.unwrap_or(own_kind),
            approvable: !theirs && gate.approvable,
            url: Some(url.clone()),
        });
        let gates: Vec<Gate> = gates.collect();
        let path = key_of(path);
        let sha = releases
            .tags
            .get(&(path.clone(), wanted.reference.clone()))
            .cloned();
        let run = Run {
            id,
            name: wanted.name.unwrap_or_else(|| "release".to_owned()),
            reference: wanted.reference,
            sha,
            state: wanted.state.unwrap_or(if waits {
                CheckState::Queued
            } else {
                CheckState::Running
            }),
            url: Some(url),
            gates: if self.product == Product::BitbucketDataCenter {
                Vec::new()
            } else {
                gates
            },
        };
        releases.runs.push(RunOf {
            path,
            run: run.clone(),
        });
        run
    }

    /// A run ends, as CI ends it.
    pub fn finish_run(&self, id: &str, state: CheckState) {
        if let Some(run) = self.lock().releases.run(id) {
            run.state = state;
            run.gates.clear();
        }
    }

    /// CI drafts a tag's release with its files, as release.yml does on GitHub.
    pub fn draft_release(&self, path: &[&str], tag: &str, files: &[&str]) -> Release {
        let releases = &mut self.lock().releases;
        let kept = Kept {
            id: format!("release-{}", releases.next_id()),
            name: tag.to_owned(),
            draft: true,
            files: (files.iter())
                .map(|name| ReleaseFile {
                    name: (*name).to_owned(),
                    size: Some(Num(1.0)),
                    url: None,
                })
                .collect(),
        };
        let drafted = said(&kept, tag, None);
        releases
            .releases
            .insert((key_of(path), tag.to_owned()), kept);
        drafted
    }

    /// Every tag made or moved, in order, by Althar or by hand.
    pub fn tags_pushed(&self) -> Vec<PushedTag> {
        self.lock().releases.pushed.clone()
    }

    /// Every tag deleted, in order.
    pub fn tags_deleted(&self) -> Vec<String> {
        self.lock().releases.deleted.clone()
    }

    /// Every gate given, in order, by the run it was on.
    pub fn approvals(&self) -> Vec<Approval> {
        self.lock().releases.approvals.clone()
    }

    /// Every release published, by its tag, in order; on Bitbucket Cloud, each publishing that put files in Downloads.
    pub fn published(&self) -> Vec<String> {
        self.lock().releases.published.clone()
    }

    /// Every run whose failed jobs ran again, by its id, in order.
    pub fn rerun_runs(&self) -> Vec<String> {
        self.lock().releases.reran.clone()
    }
}
