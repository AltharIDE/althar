//! Bitbucket Cloud: a code host of pull requests over its REST API (`api.bitbucket.org/2.0`), signed in with an Atlassian API
//! token and the account's email. A repository is `workspace/repo`. Its checks are the head's commit statuses, Pipelines'
//! among them, whose steps keep logs. Every comment can be replied to, so each starts a thread. Bitbucket has no issues here:
//! Jira is a tracker of its own.

mod access;
mod answers;
mod branches;
mod changes;
mod checks;
mod discussion;
mod hosting;
mod merging;
mod releases;
mod repositories;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

pub use access::access_bitbucket_cloud;
pub use answers::time_as_kept;
pub use checks::status_state;
pub use hosting::BITBUCKET_CLOUD_HOSTING;
pub use merging::{merges_of, strategy_of};
pub use repositories::slug_of;

use crate::code_hosts::boxed::{host_calls, release_calls};
use crate::code_hosts::branch_copy::MergeInCopy;
use crate::code_hosts::releases::{Gate, NewTag, Publishing, Release, ReleaseWay, Run, Tag};
use crate::credentials::{AdapterOptions, Credential, Credentials};
use crate::errors::{ConnectorFailed, Reason};
use crate::http::{Allowance, Http, Page, paged, without_trailing_slashes};
use crate::json::Num;
use crate::model::{
    Asked, ChangeRequest, ChangeWords, Check, CodeHost, HostCapabilities, Hosting, MergeRules,
    PULL_REQUEST, Product, PushTarget, Repository,
};
use crate::products::escapes::{branch_path, encode_component};
use crate::secret::Secret;
use crate::shape::Shape;
use answers::Listed;

const PRODUCT: Product = Product::BitbucketCloud;

/// How many pages of a hundred comments, fifty entries of activity, or five hundred files of a diff are read.
const PAGES: usize = 10;

fn failed(reason: Reason, message: impl Into<String>) -> ConnectorFailed {
    ConnectorFailed::new(PRODUCT, reason, message)
}

/// A repository's path as an address holds it.
fn escaped(path: &[String]) -> String {
    let parts: Vec<String> = path.iter().map(|part| encode_component(part)).collect();
    parts.join("/")
}

/// A connection to Bitbucket Cloud.
pub struct BitbucketCloud {
    http: Arc<Http>,
    credentials: Arc<dyn Credentials>,
    merge_in_copy: Arc<dyn MergeInCopy>,
    api: String,
    web: String,
    /// Said once: membership couldn't be read, as without the token's `read:workspace` it can't.
    membership_unread: AtomicBool,
}

impl BitbucketCloud {
    /// A connection, from what every adapter is made from.
    pub fn new(options: &AdapterOptions) -> Self {
        Self {
            http: Arc::new(Http::new(PRODUCT, options)),
            credentials: Arc::clone(&options.credentials),
            merge_in_copy: Arc::clone(&options.merge),
            api: without_trailing_slashes(&options.api_url).to_owned(),
            web: without_trailing_slashes(&options.web_url).to_owned(),
            membership_unread: AtomicBool::new(false),
        }
    }

    /// Where a repository is in the API, by its path.
    fn repo(&self, path: &[String]) -> String {
        format!("{}/repositories/{}", self.api, escaped(path))
    }

    /// Where a pull request is.
    fn pull(&self, repository: &Repository, number: Num) -> String {
        format!("{}/pullrequests/{number}", self.repo(&repository.path))
    }

    /// Where a branch is.
    fn branch(&self, path: &[String], name: &str) -> String {
        format!("{}/refs/branches/{}", self.repo(path), branch_path(name))
    }

    /// A next page's address, only where it is still Bitbucket's API: the credential goes with it.
    fn on_api(&self, next: Option<String>) -> Option<String> {
        let under = |next: &String| {
            let rest = next.strip_prefix(&self.api);
            rest.is_some_and(|rest| rest.starts_with('/'))
        };
        next.filter(under)
    }

    /// Every page of a list by ETag, by its `next`, within a bound.
    async fn all<T: Shape>(&self, first: String) -> Result<Vec<T>, ConnectorFailed> {
        let mut found = Vec::new();
        let mut at = Some(first);
        for _ in 0..PAGES {
            let Some(from) = at else { break };
            let answer: Listed<T> = self.http.cached(&from).await?;
            found.extend(answer.values);
            at = self.on_api(answer.next);
        }
        Ok(found)
    }

    /// Every page of a list asked anew, by its `next`, as far as `paged` follows.
    async fn pages<T: Shape>(&self, first: String) -> Result<Vec<T>, ConnectorFailed> {
        paged(first, |at: String| async move {
            let answer: Listed<T> = self.http.get(&at).await?;
            Ok(Page {
                items: answer.values,
                next: self.on_api(answer.next),
            })
        })
        .await
    }

    async fn push_target(&self, repository: &Repository) -> Result<PushTarget, ConnectorFailed> {
        let credential = self.credentials.credential().await?;
        // An API token signs git in as Bitbucket's own user for it; an access token, or OAuth's, as `x-token-auth`.
        let user = match &credential {
            Credential::Basic { .. } => "x-bitbucket-api-token-auth",
            _ => "x-token-auth",
        };
        let basic = credential.as_git_user(user);
        Ok(PushTarget {
            url: format!("{}/{}.git", self.web, repository.path.join("/")),
            header: Some(Secret::new(format!("Authorization: {}", basic.told()))),
        })
    }
}

impl CodeHost for BitbucketCloud {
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
            pictures: false,
            picture_limit: None,
            reopen: false,
            rerun: true,
        }
    }

    fn hosting(&self) -> &'static Hosting {
        &BITBUCKET_CLOUD_HOSTING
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

release_calls!(BitbucketCloud, ReleaseWay::Downloads);
