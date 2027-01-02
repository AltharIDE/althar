//! Branches and commits on Bitbucket Data Center: where a branch is, what is in it, who made a commit, and the builds other
//! services reported on one.

use serde_json::Value;

use super::answers::{Listed, UserAnswer};
use super::{BitbucketDataCenter, PRODUCT, failed};
use crate::code_hosts::mentions::{Author, author_as_committed, bot_name};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::Num;
use crate::model::{ChangeRequest, Check, CheckState, Person, Repository, not_our_build};
use crate::products::escapes::encode_component;
use crate::shape::shape;

shape! {
    struct BranchAnswer {
        display("displayId"): String,
        latest("latestCommit"): String,
    }

    struct CommitAuthor {
        name: String,
        email("emailAddress")?: Option<String>,
        id?: Num,
        display("displayName")?: Option<String>,
        kind("type")?: String,
    }

    /// A commit as Data Center reads one: its author as git names them, with the user it links them to beside, where it does
    /// (`id`, `type`).
    struct CommitAnswer { author: CommitAuthor }

    pub(super) struct BuildAnswer {
        key: String,
        name?: Option<String>,
        state: String,
        url?: Option<String>,
        description?: Option<String>,
    }
}

/// A build's state.
pub fn build_state(state: &str) -> CheckState {
    match state {
        "SUCCESSFUL" => CheckState::Passed,
        "FAILED" => CheckState::Failed,
        "INPROGRESS" => CheckState::Running,
        "CANCELLED" => CheckState::Cancelled,
        _ => CheckState::Neutral,
    }
}

impl BitbucketDataCenter {
    pub(super) async fn branch_head(
        &self,
        repository: &Repository,
        branch: &str,
    ) -> Result<String, ConnectorFailed> {
        let at = format!(
            "{}/branches?filterText={}&limit=100",
            self.base(repository),
            encode_component(branch)
        );
        let answer: Listed<BranchAnswer> = self.http.get(&at).await?;
        let found = answer.values.into_iter().find(|one| one.display == branch);
        let missing = || failed(Reason::NotFound, format!("No branch {branch}"));
        found.map(|found| found.latest).ok_or_else(missing)
    }

    /// By the user Data Center links its author to, a service account a bot; else as git names them.
    pub(super) async fn made_by(
        &self,
        repository: &Repository,
        sha: &str,
    ) -> Result<Option<Person>, ConnectorFailed> {
        let sha = encode_component(sha);
        let at = format!("{}/commits/{sha}", self.base(repository));
        let CommitAnswer { author } = self.http.get(&at).await?;
        Ok(Some(match author.id {
            None => {
                let bot = bot_name(&author.name);
                let author = Author {
                    name: author.name,
                    email: author.email.flatten().unwrap_or_default(),
                };
                author_as_committed(author, bot)
            }
            Some(id) => {
                let user = UserAnswer {
                    id,
                    name: author.name,
                    display: author.display,
                    kind: author.kind,
                };
                user.person()
            }
        }))
    }

    /// No commit of `sha` that the branch lacks: it is in the branch already.
    pub(super) async fn contains(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
        sha: &str,
    ) -> Result<bool, ConnectorFailed> {
        let Some(head) = &change.head_sha else {
            return Ok(false);
        };
        let at = format!(
            "{}/commits?since={}&until={}&limit=1",
            self.base(repository),
            encode_component(head),
            encode_component(sha)
        );
        let answer: Listed<Value> = self.http.get(&at).await?;
        Ok(answer.values.is_empty())
    }

    /// The builds another service reported on a commit.
    pub(super) async fn builds(&self, sha: &str) -> Result<Vec<BuildAnswer>, ConnectorFailed> {
        let sha = encode_component(sha);
        let at = format!("{}/build-status/latest/commits/{sha}", self.rest);
        self.all(&at).await
    }

    pub(super) async fn checks(
        &self,
        _repository: &Repository,
        sha: &str,
        _strict: bool,
    ) -> Result<Vec<Check>, ConnectorFailed> {
        let check = |build: BuildAnswer| Check {
            id: format!("status:{}", build.key),
            name: build.name.flatten().unwrap_or(build.key),
            state: build_state(&build.state),
            url: build.url.flatten(),
            workflow: None,
            started_at: None,
            completed_at: None,
            summary: build.description.flatten().filter(|said| !said.is_empty()),
        };
        Ok(self.builds(sha).await?.into_iter().map(check).collect())
    }

    /// A build's log is the build server's, which Althar isn't signed in to.
    pub(super) async fn check_log(
        &self,
        _repository: &Repository,
        _check: &Check,
        _whole: bool,
    ) -> Result<Option<String>, ConnectorFailed> {
        Ok(None)
    }

    pub(super) async fn rerun(
        &self,
        _repository: &Repository,
        check: &Check,
    ) -> Result<bool, ConnectorFailed> {
        Err(not_our_build(PRODUCT, &check.name, check.url.as_deref()))
    }
}
