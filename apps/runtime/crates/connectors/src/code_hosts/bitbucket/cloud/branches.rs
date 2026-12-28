//! Branches and commits on Bitbucket Cloud: where a branch is, what is in it, and who made a commit.

use super::BitbucketCloud;
use super::answers::{Commit, User, same_commit};
use crate::code_hosts::mentions::{author_as_committed, author_from, bot_name};
use crate::errors::ConnectorFailed;
use crate::model::{ChangeRequest, Person, Repository};
use crate::products::escapes::encode_component;
use crate::shape::shape;

shape! {
    struct BranchAnswer { target: Commit }

    struct CommitAuthor {
        raw?: String,
        user?: Option<User>,
    }

    /// A commit as Bitbucket reads one: its author as git names them, and the account it links them to, where it does.
    struct CommitAnswer { author: CommitAuthor }
}

impl BitbucketCloud {
    pub(super) async fn branch_head(
        &self,
        repository: &Repository,
        branch: &str,
    ) -> Result<String, ConnectorFailed> {
        let at = self.branch(&repository.path, branch);
        let answer: BranchAnswer = self.http.get(&at).await?;
        Ok(answer.target.hash)
    }

    /// By the account Bitbucket links its author to, an app's user a bot; else as git names them.
    pub(super) async fn made_by(
        &self,
        repository: &Repository,
        sha: &str,
    ) -> Result<Option<Person>, ConnectorFailed> {
        let sha = encode_component(sha);
        let at = format!("{}/commit/{sha}", self.repo(&repository.path));
        let CommitAnswer { author } = self.http.get(&at).await?;
        if let Some(user) = author.user.flatten() {
            return Ok(Some(user.person()));
        }
        Ok(author.raw.map(|raw| {
            let named = author_from(&raw);
            let bot = bot_name(&named.name);
            author_as_committed(named, bot)
        }))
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
            "{}/merge-base/{}..{}",
            self.repo(&repository.path),
            encode_component(head),
            encode_component(sha)
        );
        let base: Commit = self.http.get(&at).await?;
        Ok(same_commit(&base.hash, sha))
    }
}
