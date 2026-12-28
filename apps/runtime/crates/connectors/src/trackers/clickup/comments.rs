//! What is said on a ClickUp task: its latest comments, and those Althar posts, a pull request's link among them.

use serde_json::{Value, json};

use super::answers::{User, moment_of, said};
use super::{ClickUp, named};
use crate::errors::ConnectorFailed;
use crate::model::{Issue, IssueComment, NewLink};
use crate::products::escapes::encode_component;
use crate::shape::shape;

/// How many of a task's latest comments are read for a pull request's link already there.
const LINK_SEEN: usize = 100;

/// How many a page of comments holds.
const PAGE: usize = 25;

shape! {
    struct CommentAnswer {
        id: String,
        comment_text?: Option<String>,
        user?: Option<User>,
        date: String,
    }

    struct Comments { comments: Vec<CommentAnswer> }
}

impl CommentAnswer {
    fn comment(&self) -> IssueComment {
        IssueComment {
            author: self.user.iter().flatten().next().map(User::person),
            body: said(&self.comment_text).cloned().unwrap_or_default(),
            at: moment_of(Some(&self.date)).unwrap_or_else(|| self.date.clone()),
        }
    }
}

impl ClickUp {
    /// A task's comments, newest first, to a bound: ClickUp gives them a page at a time, each from the oldest of the one before.
    async fn latest_comments(
        &self,
        issue: &Issue,
        limit: usize,
    ) -> Result<Vec<CommentAnswer>, ConnectorFailed> {
        let at = format!("/task/{}/comment", named(&issue.id, "task")?);
        let mut comments: Vec<CommentAnswer> = Vec::new();
        let mut from = String::new();
        while comments.len() < limit {
            let Comments { comments: page } = self.get(&format!("{at}{from}")).await?;
            let next = page.last().filter(|_| page.len() >= PAGE).map(|oldest| {
                let (date, id) = (encode_component(&oldest.date), encode_component(&oldest.id));
                format!("?start={date}&start_id={id}")
            });
            comments.extend(page);
            match next {
                Some(next) => from = next,
                None => break,
            }
        }
        comments.truncate(limit);
        Ok(comments)
    }

    pub(super) async fn comments(
        &self,
        issue: &Issue,
        limit: usize,
    ) -> Result<Vec<IssueComment>, ConnectorFailed> {
        if limit < 1 {
            return Ok(Vec::new());
        }
        let comments = self.latest_comments(issue, limit).await?;
        Ok(comments.iter().rev().map(CommentAnswer::comment).collect())
    }

    pub(super) async fn comment(&self, issue: &Issue, body: &str) -> Result<(), ConnectorFailed> {
        let at = format!("/task/{}/comment", named(&issue.id, "task")?);
        let said = json!({ "comment_text": body, "notify_all": false });
        self.call::<Value>("POST", &at, Some(&said)).await?;
        Ok(())
    }

    /// A comment with the link, since ClickUp has none to attach: one already among its latest comments is left as it is.
    pub(super) async fn link(&self, issue: &Issue, link: &NewLink) -> Result<(), ConnectorFailed> {
        let seen = self.latest_comments(issue, LINK_SEEN).await?;
        let mut words = seen
            .iter()
            .filter_map(|comment| said(&comment.comment_text));
        if words.any(|words| words.contains(&link.url)) {
            return Ok(());
        }
        let NewLink { url, title } = link;
        if title.is_empty() {
            return self.comment(issue, url).await;
        }
        self.comment(issue, &format!("{title}\n{url}")).await
    }
}
