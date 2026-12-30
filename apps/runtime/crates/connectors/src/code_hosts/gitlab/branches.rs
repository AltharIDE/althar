//! Branches and commits on GitLab: where a branch is, what is in it, and who made a commit.

use super::GitLab;
use crate::code_hosts::mentions::{Author, author_as_committed, bot_name};
use crate::errors::ConnectorFailed;
use crate::model::{ChangeRequest, Person, Repository};
use crate::products::escapes::encode_component;
use crate::shape::shape;

shape! {
    pub(super) struct CommitId { id: String }

    struct BranchAnswer { commit: CommitId }

    struct ProtectionAnswer { protected?: bool }

    /// A commit as GitLab reads one: its author as git names them, which GitLab links to no account here.
    struct CommitAnswer { author_name: String, author_email: String }
}

althar_kit::js::patterns! {
    /// The addresses GitLab gives its bots, which commit as themselves: a project's or a group's access token
    /// (`project_12_bot_3f9a@noreply.gitlab.com`, `project12_bot2@noreply…`) and a service account
    /// (`service_account_…@noreply…`).
    BOT_ADDRESS = any_case(r"^(?:(?:project|group)_?\d+_bot\w*|service_account\w*)@noreply\.");
}

impl GitLab {
    pub(super) async fn branch_head(
        &self,
        repository: &Repository,
        branch: &str,
    ) -> Result<String, ConnectorFailed> {
        let branch = encode_component(branch);
        let at = format!("{}/repository/branches/{branch}", self.project(repository));
        let answer: BranchAnswer = self.http.get(&at).await?;
        Ok(answer.commit.id)
    }

    pub(super) async fn is_protected(
        &self,
        repository: &Repository,
        branch: &str,
    ) -> Result<bool, ConnectorFailed> {
        let branch = encode_component(branch);
        let at = format!("{}/repository/branches/{branch}", self.project(repository));
        let answer: ProtectionAnswer = self.http.get(&at).await?;
        Ok(answer.protected == Some(true))
    }

    /// Its author as git names them: a bot where its address is one GitLab gives its bots.
    pub(super) async fn made_by(
        &self,
        repository: &Repository,
        sha: &str,
    ) -> Result<Option<Person>, ConnectorFailed> {
        let sha = encode_component(sha);
        let at = format!("{}/repository/commits/{sha}", self.project(repository));
        let made: CommitAnswer = self.http.get(&at).await?;
        let bot = BOT_ADDRESS.test(&made.author_email) || bot_name(&made.author_name);
        let author = Author {
            name: made.author_name,
            email: made.author_email,
        };
        Ok(Some(author_as_committed(author, bot)))
    }

    /// The commit is in the branch where it is where the two meet.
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
            "{}/repository/merge_base?refs[]={}&refs[]={}",
            self.project(repository),
            encode_component(head),
            encode_component(sha)
        );
        let base: CommitId = self.http.get(&at).await?;
        Ok(base.id == sha)
    }
}
