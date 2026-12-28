//! Bitbucket Data Center, on a company's own server: a code host of pull requests over its REST API (`/rest/api/latest`), signed
//! in with an HTTP access token. A repository is `PROJECT/repo`, or `~user/repo` for a person's own. Its checks are the build
//! statuses of the head; it keeps no logs of its own. Comments come from the pull request's activities, each top-level one
//! with its replies, so every reply finds its thread.

mod access;
mod answers;
mod branches;
mod changes;
mod discussion;
mod hosting;
mod listing;
mod merging;
mod releases;
mod repositories;

use std::sync::{Arc, Mutex};

pub use access::access_bitbucket_data_center;
pub use branches::build_state;
pub use hosting::BITBUCKET_DC_HOSTING;
pub use merging::{at_least, merges_of, strategy_of};

use crate::code_hosts::boxed::{host_calls, release_calls};
use crate::code_hosts::branch_copy::MergeInCopy;
use crate::code_hosts::releases::{Gate, NewTag, Publishing, Release, ReleaseWay, Run, Tag};
use crate::credentials::{AdapterOptions, Credentials};
use crate::errors::{ConnectorFailed, Reason};
use crate::http::{Allowance, Headers, Http, SignedIn, without_trailing_slashes};
use crate::json::Num;
use crate::model::{
    Asked, ChangeRequest, ChangeWords, Check, CodeHost, HostCapabilities, Hosting, MergeRules,
    PULL_REQUEST, Product, PushTarget, Repository,
};
use crate::products::escapes::encode_component;
use crate::secret::Secret;
use crate::shape::Shape;
use answers::Listed;

const PRODUCT: Product = Product::BitbucketDataCenter;

/// How many pages of a hundred activities, or build statuses, are read.
const PAGES: usize = 10;

fn failed(reason: Reason, message: impl Into<String>) -> ConnectorFailed {
    ConnectorFailed::new(PRODUCT, reason, message)
}

/// A repository's project, by its key.
fn key_of(repository: &Repository) -> &str {
    repository.path.first().map_or("", String::as_str)
}

/// Its own name in it.
fn slug_of(repository: &Repository) -> &str {
    repository.path.get(1).map_or("", String::as_str)
}

/// A repository's place under an address: `/projects/PROJECT/repos/repo`.
fn place_of(key: &str, slug: &str) -> String {
    let (key, slug) = (encode_component(key), encode_component(slug));
    format!("/projects/{key}/repos/{slug}")
}

/// Where a server says who a token signs in as, in the headers of its answer: Data Center has no endpoint for it.
fn properties_at(api: &str) -> String {
    format!("{api}/application-properties")
}

/// The name in them.
fn signed_in_as(headers: &Headers) -> Result<String, ConnectorFailed> {
    let name = headers.get("x-ausername");
    name.ok_or_else(|| {
        let message = "Bitbucket signed no one in with the token";
        failed(Reason::Unauthorized, message)
    })
}

/// Who a token signs in as.
struct SignedInUser {
    name: String,
    id: Option<String>,
}

/// A connection to Bitbucket Data Center.
pub struct BitbucketDataCenter {
    /// Data Center's 401 is also its word for an account that may not do something: only a token that signs no one in is
    /// unauthorized.
    http: Arc<Http>,
    credentials: Arc<dyn Credentials>,
    merge_in_copy: Arc<dyn MergeInCopy>,
    api: String,
    /// The server's REST root: build statuses, tags and branches made or deleted have their own APIs, beside the main one.
    rest: String,
    web: String,
    /// The server's version, none where it doesn't say, once asked: read once a launch, as it rarely changes under it.
    version: Mutex<Option<Option<String>>>,
}

impl BitbucketDataCenter {
    /// A connection, from what every adapter is made from.
    pub fn new(options: &AdapterOptions) -> Self {
        let api = without_trailing_slashes(&options.api_url).to_owned();
        let http = Http::new(PRODUCT, options).with_refusals_of(SignedIn {
            at: properties_at(&api),
            said: |headers| signed_in_as(headers).map(drop),
        });
        Self {
            http: Arc::new(http),
            credentials: Arc::clone(&options.credentials),
            merge_in_copy: Arc::clone(&options.merge),
            rest: rest_of(&api).to_owned(),
            web: without_trailing_slashes(&options.web_url).to_owned(),
            version: Mutex::default(),
            api,
        }
    }

    async fn whoami(&self) -> Result<SignedInUser, ConnectorFailed> {
        let headers = self.http.headers(&properties_at(&self.api)).await?;
        Ok(SignedInUser {
            name: signed_in_as(&headers)?,
            id: headers.get("x-auserid"),
        })
    }

    /// Where a repository is in the API.
    fn base(&self, repository: &Repository) -> String {
        let place = place_of(key_of(repository), slug_of(repository));
        format!("{}{place}", self.api)
    }

    /// Where a pull request is.
    fn pull(&self, repository: &Repository, number: Num) -> String {
        format!("{}/pull-requests/{number}", self.base(repository))
    }

    /// Every page of a list by ETag, by `start`, within a bound.
    async fn all<T: Shape>(&self, url: &str) -> Result<Vec<T>, ConnectorFailed> {
        let mut found = Vec::new();
        let mut start = Some(Num(0.0));
        for _ in 0..PAGES {
            let Some(from) = start else { break };
            let at = format!("{url}?limit=100&start={from}");
            let answer: Listed<T> = self.http.cached(&at).await?;
            start = answer.next();
            found.extend(answer.values);
        }
        Ok(found)
    }

    async fn push_target(&self, repository: &Repository) -> Result<PushTarget, ConnectorFailed> {
        let credential = self.credentials.credential().await?;
        // Git takes an HTTP access token as the API does: a bearer header.
        let authorization = credential.authorization();
        Ok(PushTarget {
            url: format!(
                "{}/scm/{}/{}.git",
                self.web,
                key_of(repository).to_lowercase(),
                slug_of(repository)
            ),
            header: Some(Secret::new(format!(
                "Authorization: {}",
                authorization.told()
            ))),
        })
    }
}

/// A server's REST root, from its main API's address: `…/rest` of `…/rest/api/latest`.
fn rest_of(api: &str) -> &str {
    match api.rsplit_once('/') {
        Some((rest, version)) if !version.is_empty() => rest.strip_suffix("/api").unwrap_or(api),
        _ => api,
    }
}

impl CodeHost for BitbucketDataCenter {
    host_calls!();

    fn words(&self) -> ChangeWords {
        PULL_REQUEST
    }

    fn capabilities(&self) -> HostCapabilities {
        HostCapabilities {
            drafts: true,
            check_logs: false,
            threads: true,
            reviews: true,
            pictures: false,
            picture_limit: None,
            reopen: true,
            rerun: false,
        }
    }

    fn hosting(&self) -> &'static Hosting {
        &BITBUCKET_DC_HOSTING
    }

    fn merge_rules<'a>(
        &'a self,
        repository: &'a Repository,
        change: &'a ChangeRequest,
    ) -> Option<Asked<'a, MergeRules>> {
        Some(Box::pin(self.merge_rules(repository, change)))
    }

    fn allowance(&self) -> Option<Allowance> {
        Some(self.http.allowance())
    }
}

release_calls!(BitbucketDataCenter, ReleaseWay::Tag);
