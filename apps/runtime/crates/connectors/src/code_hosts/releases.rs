//! Releases on a code host (ADR-081, "A release"): the tag a release is cut from, the release itself as each host has one,
//! and the CI runs on the tag, with what each waits on before it may go on. Each host releases its own way, and where it can't
//! do something it says so in its own words, with the host's own page for the person's press (ADR-082): never a no-op that
//! looks done.

use althar_kit::js::slice_to;
use serde::{Deserialize, Serialize};

use crate::errors::{ConnectorFailed, Reason};
use crate::json::Num;
use crate::model::{Asked, CheckState, Product, Repository, words};

words! {
    /// How a host releases.
    ReleaseWay {
        /// GitHub drafts a release, and publishing makes it public.
        Draft = "draft",
        /// GitLab has no drafts, so making the release is publishing it.
        Made = "made",
        /// Bitbucket Cloud has no releases: the tag is the release, and publishing puts its files in Downloads.
        Downloads = "downloads",
        /// Bitbucket Data Center has neither: the tag is the release, and the repository's own CI does the rest.
        Tag = "tag",
    }

    /// Where a release stands.
    ReleaseState {
        /// Made and not published, as only GitHub has them.
        Draft = "draft",
        /// Out, for everyone who can see the repository.
        Published = "published",
        /// The host has no releases, and the tag is there.
        Tagged = "tagged",
    }

    /// What a run waits on before it goes on.
    GateKind {
        /// GitHub's environment with required reviewers.
        Environment = "environment",
        /// GitLab's deployment approval.
        Deployment = "deployment",
        /// GitLab's manual job.
        ManualJob = "manual_job",
        /// Bitbucket Pipelines' manual step.
        ManualStep = "manual_step",
    }
}

/// A tag on the host: its name, the commit it is on (an annotated tag's, peeled), and its page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tag {
    /// Its name.
    pub name: String,
    /// The commit it is on.
    pub commit: String,
    /// Its page.
    pub url: Option<String>,
}

/// One of a release's files: a GitHub asset, a GitLab release's link, a file in Bitbucket Cloud's Downloads.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReleaseFile {
    /// Its name.
    pub name: String,
    /// How big it is, in bytes.
    pub size: Option<Num>,
    /// Where it is.
    pub url: Option<String>,
}

/// A release as the host has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Release {
    /// The host's own id.
    pub id: String,
    /// Its tag.
    pub tag: String,
    /// Its name.
    pub name: Option<String>,
    /// Where it stands.
    pub state: ReleaseState,
    /// Its page.
    pub url: Option<String>,
    /// Its files.
    pub files: Vec<ReleaseFile>,
}

/// A file to put in a release where the host takes its files from Althar: Bitbucket Cloud's Downloads.
#[derive(Clone, PartialEq, Eq)]
pub struct ReleaseUpload {
    /// Its name.
    pub name: String,
    /// Its bytes.
    pub bytes: Vec<u8>,
    /// Its type.
    pub media_type: String,
}

/// What a release is published with, where the host takes it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Publishing {
    /// Its name.
    pub name: Option<String>,
    /// What it says.
    pub notes: Option<String>,
    /// Its files.
    pub files: Option<Vec<ReleaseUpload>>,
}

/// Something a run waits on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gate {
    /// The host's own id for it: an environment's, a deployment's, a job's, a step's.
    pub id: String,
    /// Its name, as the host shows it: `release`, a job's name.
    pub name: String,
    /// What it is.
    pub kind: GateKind,
    /// Whether the connected account may give it through the API. False where only the person can, on the host: an environment
    /// whose reviewers leave the account out (or that stops its own approver), and every manual step on Bitbucket Cloud,
    /// which has no API to run one.
    pub approvable: bool,
    /// Where the person gives it on the host.
    pub url: Option<String>,
}

/// A CI run on a branch or a tag: a GitHub Actions workflow run, a GitLab pipeline, a Bitbucket pipeline; on Bitbucket Data
/// Center, a build another service reported on the commit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    /// The host's own id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// The branch or tag it ran on.
    #[serde(rename = "ref")]
    pub reference: String,
    /// The commit.
    pub sha: Option<String>,
    /// Where it stands.
    pub state: CheckState,
    /// Its page.
    pub url: Option<String>,
    /// What it waits on now, before it goes on: empty where nothing does.
    pub gates: Vec<Gate>,
}

/// A tag to make.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewTag {
    /// Its name.
    pub name: String,
    /// The commit it goes on.
    pub commit: String,
    /// Whether one there already moves, which the person must have asked for: people and CI may have read it where it was.
    #[serde(rename = "move", default)]
    pub moves: bool,
}

/// What a code host offers Althar for releases (ADR-081, "A release").
pub trait HostReleases: Send + Sync {
    /// How it releases.
    fn releasing(&self) -> ReleaseWay;

    /// The commit a branch, a tag or a commit is at now, as the host reads it: refused as `not_found` where there is none.
    fn commit_of<'a>(&'a self, repository: &'a Repository, reference: &'a str)
    -> Asked<'a, String>;

    /// A tag, or null where the repository has none by that name.
    fn tag<'a>(&'a self, repository: &'a Repository, name: &'a str) -> Asked<'a, Option<Tag>>;

    /// Makes a tag on a commit, because the person said to. One already on that commit is left as it is. One on another commit
    /// is refused (`tag_taken`) unless it says to move.
    fn push_tag<'a>(&'a self, repository: &'a Repository, tag: &'a NewTag) -> Asked<'a, Tag>;

    /// Deletes a tag, because the person said to. One already gone is nothing to do.
    fn delete_tag<'a>(&'a self, repository: &'a Repository, name: &'a str) -> Asked<'a, ()>;

    /// The release of a tag as the host has it, a draft included; null where there is none (on Bitbucket, no tag).
    fn release<'a>(
        &'a self,
        repository: &'a Repository,
        tag: &'a str,
    ) -> Asked<'a, Option<Release>>;

    /// Publishes a tag's release as the host does, because the person said to: GitHub's draft made public; GitLab's release
    /// made, with `name` and `notes`; on Bitbucket Cloud, `files` put in Downloads, each one not there already. Read back
    /// after. One published already is left as it is. Refused on Bitbucket Data Center (`no_releases`), and on GitHub where
    /// there is no draft yet.
    fn publish_release<'a>(
        &'a self,
        repository: &'a Repository,
        tag: &'a str,
        release: &'a Publishing,
    ) -> Asked<'a, Release>;

    /// The newest CI runs on a branch or a tag, newest first, each with what it waits on now.
    fn runs<'a>(&'a self, repository: &'a Repository, reference: &'a str) -> Asked<'a, Vec<Run>>;

    /// Gives what a run waits on, because the person said to: approves GitHub's environment or GitLab's deployment, plays
    /// GitLab's manual job. Refused where the account can't (`not_approvable`), and where only the person can
    /// (`only_on_the_host`): each with the host's own page. The run read back after.
    fn approve_run<'a>(
        &'a self,
        repository: &'a Repository,
        run: &'a Run,
        gate: &'a Gate,
    ) -> Asked<'a, Run>;

    /// Runs a run's failed jobs again, as for ones that may have failed by chance: GitHub's and GitLab's failed jobs,
    /// Bitbucket Cloud's pipeline whole, on the same commit. True where the host began them again. Refused on Bitbucket Data
    /// Center, whose builds are another service's.
    fn rerun_failed<'a>(&'a self, repository: &'a Repository, run: &'a Run) -> Asked<'a, bool>;
}

fn page(label: &str, url: Option<&str>) -> String {
    url.map(|url| format!(" {label}: {url}"))
        .unwrap_or_default()
}

/// A tag that is on another commit already, and wasn't asked to move.
pub fn tag_taken(product: Product, name: &str, commit: &str) -> ConnectorFailed {
    let message = format!(
        "{name} is on {} already. Moving a tag must be asked for: people and CI may have read it there.",
        slice_to(commit, 8)
    );
    ConnectorFailed::new(product, Reason::Rejected, message)
}

/// A run's gate the connected account may not give: whoever may gives it on the host.
pub fn not_approvable(product: Product, gate: &Gate) -> ConnectorFailed {
    let message = format!(
        "The connected account can’t approve {}: one of its reviewers approves it on the host.{}",
        gate.name,
        page("Its button", gate.url.as_deref())
    );
    ConnectorFailed::new(product, Reason::Forbidden, message)
}

/// A run that is another service's, as every build is on Bitbucket Data Center: approved where it runs.
pub fn another_services(product: Product, run: &Run) -> ConnectorFailed {
    let message = format!(
        "{} is built by another service (Jenkins, Bamboo or the like), not by Bitbucket Data Center, so only it can approve it.{}",
        run.name,
        page("Its page", run.url.as_deref())
    );
    ConnectorFailed::new(product, Reason::Forbidden, message)
}

/// A gate only the person can give, on the host: Bitbucket Cloud's manual step, which no API runs.
pub fn only_on_the_host(product: Product, gate: &Gate) -> ConnectorFailed {
    let message = format!(
        "Bitbucket has no API to run the manual step {}: the person runs it from the pipeline’s page.{}",
        gate.name,
        page("Its button", gate.url.as_deref())
    );
    ConnectorFailed::new(product, Reason::Rejected, message)
}

/// A release on a host that has none to publish: Bitbucket Data Center, where the tag is the release.
pub fn no_releases(product: Product) -> ConnectorFailed {
    let message = "Bitbucket Data Center has no releases: the tag is the release, and the repository’s own CI does the rest.";
    ConnectorFailed::new(product, Reason::Rejected, message)
}

/// Bitbucket Cloud's publishing with nothing to put in Downloads.
pub fn no_files(product: Product) -> ConnectorFailed {
    let message = "Bitbucket Cloud has no releases: publishing puts the release’s files in Downloads, so it needs the files.";
    ConnectorFailed::new(product, Reason::Rejected, message)
}

/// A draft that isn't there yet, on a host whose releases are drafted first (GitHub).
pub fn no_draft(product: Product, tag: &str) -> ConnectorFailed {
    let message = format!(
        "There is no draft release of {tag} yet: the release’s run makes it, once it is approved and done."
    );
    ConnectorFailed::new(product, Reason::NotFound, message)
}
