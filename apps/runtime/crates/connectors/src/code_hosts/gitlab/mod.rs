//! GitLab, on gitlab.com or a company's own server: a code host of merge requests over its REST API (`/api/v4`), and a tracker
//! of its issues. A project goes by its id once it is found, so a renamed or moved project keeps working; its path may have any
//! number of groups. GitLab has no draft flag to set: a title that starts "Draft:" makes one, and taking the prefix off marks
//! it ready.

mod access;
mod answers;
mod branches;
mod changes;
mod checks;
mod discussion;
mod find;
mod hosting;
mod issues;
mod listing;
mod merging;
mod releases;
mod repositories;
mod rules;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

pub use access::{access_gitlab, role_of};
pub use answers::NoteAnswer;
pub use answers::ready_title;
pub use checks::job_state;
pub use discussion::verdict_of;
pub use find::{IssueParamsResolved, issue_params_of, issue_states_of};
pub use hosting::{GITLAB_HOSTING, GITLAB_TRACKING};
pub use rules::{GitLabKnown, gitlab_rules_of};

use super::boxed::{host_calls, release_calls, tracker_calls};
use super::branch_copy::MergeInCopy;
use super::releases::{Gate, NewTag, Publishing, Release, ReleaseWay, Run, Tag};
use crate::credentials::{AdapterOptions, Credentials};
use crate::errors::{ConnectorFailed, Reason};
use crate::http::{Allowance, Http, without_trailing_slashes};
use crate::json::Num;
use crate::model::{
    Asked, ChangeRequest, ChangeWords, Check, CodeHost, Comment, HostCapabilities, Hosting,
    MERGE_REQUEST, MergeRules, PictureUpload, Product, Repository,
};
use crate::products::escapes::encode_component;

const PRODUCT: Product = Product::GitLab;

/// GitLab's Developer role: the least that pushes a branch and merges, where the branch allows.
const DEVELOPER: Num = Num(30.0);

/// How big a picture may be, in bytes.
const PICTURE_LIMIT: u64 = 100 * 1024 * 1024;

fn failed(reason: Reason, message: impl Into<String>) -> ConnectorFailed {
    ConnectorFailed::new(PRODUCT, reason, message)
}

fn lock<T>(kept: &Mutex<T>) -> MutexGuard<'_, T> {
    kept.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A connection to GitLab.
pub struct GitLab {
    http: Arc<Http>,
    credentials: Arc<dyn Credentials>,
    merge_in_copy: Arc<dyn MergeInCopy>,
    api: String,
    /// The web address without trailing slashes.
    web: String,
    graphql: String,
    /// Each merge request's size at the head it was counted at: counted again only when the head moves. Those read latest
    /// are last.
    sizes: Mutex<Vec<(String, changes::Size)>>,
}

impl GitLab {
    /// A connection, from what every adapter is made from.
    pub fn new(options: &AdapterOptions) -> Self {
        let api = without_trailing_slashes(&options.api_url).to_owned();
        Self {
            http: Arc::new(Http::new(PRODUCT, options)),
            credentials: Arc::clone(&options.credentials),
            merge_in_copy: Arc::clone(&options.merge),
            graphql: format!("{}/graphql", api.strip_suffix("/v4").unwrap_or(&api)),
            api,
            web: without_trailing_slashes(&options.web_url).to_owned(),
            sizes: Mutex::default(),
        }
    }

    /// Where a project is in the API, by its id.
    fn project(&self, repository: &Repository) -> String {
        format!("{}/projects/{}", self.api, repository.id)
    }

    /// Where one is, by its path.
    fn project_at(&self, path: &str) -> String {
        format!("{}/projects/{}", self.api, encode_component(path))
    }

    /// Where a project's merge request is.
    fn request(&self, repository: &Repository, number: Num) -> String {
        format!("{}/merge_requests/{number}", self.project(repository))
    }

    /// 401 is GitLab's word for an account that may not do something here, while its token still works: forbidden, where it
    /// does.
    async fn may_not<T>(&self, asked: Result<T, ConnectorFailed>) -> Result<T, ConnectorFailed> {
        match asked {
            Err(refused) if refused.status == Some(401) => {
                let account = self.account().await;
                account.map_err(ConnectorFailed::nothing_done)?;
                Err(failed(Reason::Forbidden, refused.message).with_status(401))
            }
            asked => asked,
        }
    }
}

impl CodeHost for GitLab {
    host_calls!();

    fn words(&self) -> ChangeWords {
        MERGE_REQUEST
    }

    fn capabilities(&self) -> HostCapabilities {
        HostCapabilities {
            drafts: true,
            check_logs: true,
            threads: true,
            reviews: true,
            pictures: true,
            picture_limit: Some(PICTURE_LIMIT),
            reopen: true,
            rerun: true,
        }
    }

    fn hosting(&self) -> &'static Hosting {
        &GITLAB_HOSTING
    }

    fn is_protected<'a>(
        &'a self,
        repository: &'a Repository,
        branch: &'a str,
    ) -> Option<Asked<'a, bool>> {
        Some(Box::pin(self.is_protected(repository, branch)))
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
        number: Num,
        comment_id: &'a str,
        body: &'a str,
    ) -> Option<Asked<'a, Comment>> {
        Some(Box::pin(
            self.edit_comment(repository, number, comment_id, body),
        ))
    }
}

release_calls!(GitLab, ReleaseWay::Made);
tracker_calls!(GitLab, &GITLAB_TRACKING);
