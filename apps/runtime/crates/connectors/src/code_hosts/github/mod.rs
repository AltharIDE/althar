//! GitHub, and GitHub Enterprise Server: a code host over its REST API (and GraphQL for what REST can't do, such as marking a
//! draft ready, resolving a thread and its merge queue), and a tracker of its issues. An instance's API is at `/api/v3`, its
//! GraphQL at `/api/graphql`.

mod access;
mod answers;
mod branches;
mod changes;
mod checks;
mod discussion;
mod find;
mod hosting;
mod issue_changes;
mod issues;
mod listing;
mod queue;
mod queue_state;
mod releases;
mod repositories;
mod rules;

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use url::Url;

pub use access::{access_github, expiry_of};
pub use checks::{check_run_state, tail};
pub use find::{IssueSearchResolved, issue_search_of, statuses_of};
pub use hosting::{GITHUB_HOSTING, GITHUB_TRACKING};
pub use listing::search_of;
pub use queue_state::left_queue_of;
pub use rules::{Known, PullRules, RulesetRule, Rulesets, merge_rules_of, rulesets_of};

use super::boxed::{host_calls, release_calls, tracker_calls};
use super::branch_copy::MergeInCopy;
use super::releases::{Gate, NewTag, Publishing, Release, ReleaseWay, Run, Tag};
use crate::credentials::{AdapterOptions, Credentials};
use crate::errors::{ConnectorFailed, Reason};
use crate::http::{Allowance, Http, host_of, without_trailing_slashes};
use crate::json::Num;
use crate::model::{
    Annotation, Artifact, Asked, ChangeRequest, ChangeWords, Check, CodeHost, Comment,
    HostCapabilities, Hosting, ListedChange, MergeRules, PULL_REQUEST, PictureUpload, Product,
    Repository, RepositoryReach, Step, WorkflowFile,
};
use crate::products::escapes::encode_component;

const PRODUCT: Product = Product::GitHub;

/// What every call to GitHub's API carries: its media type, and the version of the API it is written against.
const HEADERS: &[(&str, &str)] = &[
    ("accept", "application/vnd.github+json"),
    ("x-github-api-version", "2022-11-28"),
];

/// How big a picture may be, in bytes.
const PICTURE_LIMIT: u64 = 10_000_000;

fn lock<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

fn failed(reason: Reason, message: impl Into<String>) -> ConnectorFailed {
    ConnectorFailed::new(PRODUCT, reason, message)
}

/// Something GitHub said, and when.
#[derive(Clone, Copy, Debug)]
struct Heard<T> {
    at: i64,
    said: T,
}

impl<T> Heard<T> {
    /// It while it is no older than it is kept.
    fn within(self, now: i64, kept: i64) -> Option<T> {
        (now - self.at < kept).then_some(self.said)
    }
}

/// A connection to GitHub. What it keeps is its own, so an answer never crosses hosts or credentials.
pub struct GitHub {
    http: Http,
    credentials: Arc<dyn Credentials>,
    merge_in_copy: Arc<dyn MergeInCopy>,
    api: String,
    /// The web address without trailing slashes.
    web: String,
    /// Enterprise Server: its API is under its own address, at /api/v3.
    server: bool,
    graphql: String,
    /// The web address's host.
    host: Option<String>,
    /// Where a picture for a conversation is uploaded: GitHub's uploads host, beside its own (github.com's, or a ghe.com
    /// tenant's), as its own CLI attaches one (gh 2.99, --attach). Enterprise Server takes none.
    uploads: Option<String>,
    /// Listings by their search.
    listings: Mutex<HashMap<String, Heard<crate::model::ChangeList>>>,
    /// Whether each `owner/name branch` merges through a merge queue, as GitHub last said.
    queues: Mutex<HashMap<String, Heard<bool>>>,
    /// The build each removal from a queue was judged on, once found: it never changes. The oldest goes first.
    removed_builds: Mutex<Vec<(String, String)>>,
    /// Whether an author can write to a repository.
    permissions: Mutex<HashMap<String, Heard<bool>>>,
    warned_permissions: AtomicBool,
    /// Whether this server knows `refUpdateRule`: false once it said it doesn't, as an older Enterprise Server does.
    reads_rule: AtomicBool,
    /// Whether each `owner/name branch` must be up to date before merging, as its classic protection last said.
    stricts: Mutex<HashMap<String, Heard<Option<bool>>>>,
}

impl GitHub {
    /// A connection, from what every adapter is made from.
    pub fn new(options: &AdapterOptions) -> Self {
        let api = without_trailing_slashes(&options.api_url).to_owned();
        let server = api.ends_with("/api/v3");
        let graphql = match api.strip_suffix("/v3") {
            Some(root) if server => format!("{root}/graphql"),
            _ => format!("{api}/graphql"),
        };
        let host = Url::parse(&options.web_url).ok().map(|url| host_of(&url));
        let uploads = host.as_ref().filter(|_| !server);
        let uploads = uploads.map(|host| format!("https://uploads.{host}/user-attachments/assets"));
        Self {
            // GitHub leaves a 304 out of what it counts against the account.
            http: Http::new(PRODUCT, options)
                .with_headers(HEADERS)
                .free_when_unchanged(),
            credentials: Arc::clone(&options.credentials),
            merge_in_copy: Arc::clone(&options.merge),
            api,
            web: without_trailing_slashes(&options.web_url).to_owned(),
            server,
            graphql,
            host,
            uploads,
            listings: Mutex::default(),
            queues: Mutex::default(),
            removed_builds: Mutex::default(),
            permissions: Mutex::default(),
            warned_permissions: AtomicBool::new(false),
            reads_rule: AtomicBool::new(true),
            stricts: Mutex::default(),
        }
    }

    /// Where a repository is in the API.
    fn repo(&self, path: &[impl AsRef<str>]) -> String {
        format!("{}{}", self.api, repo_path(path))
    }

    /// Where a repository's pull request is.
    fn pull(&self, repository: &Repository, number: Num) -> String {
        format!("{}/pulls/{number}", self.repo(&repository.path))
    }
}

/// A repository's path in the API, under its root.
fn repo_path(path: &[impl AsRef<str>]) -> String {
    let parts = path.iter().map(|part| encode_component(part.as_ref()));
    format!("/repos/{}", parts.collect::<Vec<_>>().join("/"))
}

impl CodeHost for GitHub {
    host_calls!();

    fn words(&self) -> ChangeWords {
        PULL_REQUEST
    }

    fn capabilities(&self) -> HostCapabilities {
        HostCapabilities {
            drafts: true,
            check_logs: true,
            threads: true,
            reviews: true,
            pictures: self.uploads.is_some(),
            picture_limit: Some(PICTURE_LIMIT),
            reopen: true,
            rerun: true,
        }
    }

    fn hosting(&self) -> &'static Hosting {
        &GITHUB_HOSTING
    }

    fn merge_rules<'a>(
        &'a self,
        repository: &'a Repository,
        change: &'a ChangeRequest,
    ) -> Option<Asked<'a, MergeRules>> {
        Some(Box::pin(self.merge_rules(repository, change)))
    }

    fn open_changes<'a>(
        &'a self,
        repository: &'a Repository,
    ) -> Option<Asked<'a, Vec<ListedChange>>> {
        Some(Box::pin(self.open_changes(repository)))
    }

    fn allowance(&self) -> Option<Allowance> {
        Some(self.http.allowance())
    }

    fn merge_without_queue<'a>(
        &'a self,
        repository: &'a Repository,
        change: &'a ChangeRequest,
    ) -> Option<Asked<'a, ChangeRequest>> {
        Some(Box::pin(self.merge_without_queue(repository, change)))
    }

    fn made_from<'a>(
        &'a self,
        repository: &'a Repository,
        change: &'a ChangeRequest,
        from: &'a str,
        base: Option<&'a str>,
    ) -> Option<Asked<'a, bool>> {
        Some(Box::pin(self.made_from(repository, change, from, base)))
    }

    fn check_annotations<'a>(
        &'a self,
        repository: &'a Repository,
        check: &'a Check,
    ) -> Option<Asked<'a, Vec<Annotation>>> {
        Some(Box::pin(self.check_annotations(repository, check)))
    }

    fn check_steps<'a>(
        &'a self,
        repository: &'a Repository,
        check: &'a Check,
    ) -> Option<Asked<'a, Option<Vec<Step>>>> {
        Some(Box::pin(self.check_steps(repository, check)))
    }

    fn check_workflow<'a>(
        &'a self,
        repository: &'a Repository,
        check: &'a Check,
    ) -> Option<Asked<'a, Option<WorkflowFile>>> {
        Some(Box::pin(self.check_workflow(repository, check)))
    }

    fn check_artifacts<'a>(
        &'a self,
        repository: &'a Repository,
        check: &'a Check,
    ) -> Option<Asked<'a, Vec<Artifact>>> {
        Some(Box::pin(self.check_artifacts(repository, check)))
    }

    fn check_artifact<'a>(
        &'a self,
        repository: &'a Repository,
        id: &'a str,
        max_bytes: usize,
    ) -> Option<Asked<'a, Vec<u8>>> {
        Some(Box::pin(self.check_artifact(repository, id, max_bytes)))
    }

    fn check_report<'a>(
        &'a self,
        repository: &'a Repository,
        check: &'a Check,
    ) -> Option<Asked<'a, Option<String>>> {
        Some(Box::pin(self.check_report(repository, check)))
    }

    fn reach(&self) -> Option<Asked<'_, RepositoryReach>> {
        Some(Box::pin(self.reach()))
    }

    fn upload_picture<'a>(
        &'a self,
        repository: &'a Repository,
        picture: &'a PictureUpload,
    ) -> Option<Asked<'a, String>> {
        Some(Box::pin(self.upload_picture(repository, picture)))
    }

    fn edit_comment<'a>(
        &'a self,
        repository: &'a Repository,
        _number: Num,
        comment_id: &'a str,
        body: &'a str,
    ) -> Option<Asked<'a, Comment>> {
        Some(Box::pin(self.edit_comment(repository, comment_id, body)))
    }
}

release_calls!(GitHub, ReleaseWay::Draft);
tracker_calls!(GitHub, &GITHUB_TRACKING);
