//! Jira's issues as they are read and found: one by its key, the account's own, or what a query's JQL finds; and who the
//! account is.

use althar_kit::js::trim;

use super::answers::{
    FIELDS, IssueAnswer, Named, Text, User, account_of, iso_of, markdown_of, person_of, taken_as,
};
use super::jql::{Found, jira_key_of, jql_for, keys_of, none_is_jiras, quoted};
use super::{JIRA_TRACKING, Jira, issue_path};
use crate::errors::{ConnectorFailed, Reason};
use crate::http::together;
use crate::json::Num;
use crate::model::{
    Account, Asked, Issue, IssueComment, IssueFilter, IssuePage, IssueQuery, IssueState, Mine,
    Priority, cant_find, whole_at,
};
use crate::products::escapes::encode_component;
use crate::shape::shape;

/// How many of the account's issues are listed where it isn't said.
const MINE: usize = 50;

shape! {
    /// A page of a search: Cloud's says the token to read on from, and whether it is the last; Data Center's where it starts, of
    /// how many.
    struct SearchAnswer {
        issues: Vec<IssueAnswer>,
        next("nextPageToken")?: Option<String>,
        last("isLast")?: bool,
        start("startAt")?: Num,
        total?: Num,
    }

    struct CommentAnswer { author?: Option<User>, body?: Option<Text>, created: String }

    /// A page of an issue's comments, each its author, its body as the edition writes it, and when it was written.
    struct Comments { comments: Vec<CommentAnswer> }
}

const NONE: IssuePage = IssuePage {
    issues: Vec::new(),
    next: None,
};

impl Jira {
    pub(super) async fn account(&self) -> Result<Account, ConnectorFailed> {
        let user: User = self.get("/myself").await?;
        Ok(account_of(&user))
    }

    /// An issue by its key; as typed (proj-123) it is the key: Jira's keys are upper case.
    pub(super) async fn issue(&self, reference: &str) -> Result<Issue, ConnectorFailed> {
        let path = issue_path(&trim(reference).to_uppercase());
        let answer = self.get(&format!("{path}?fields={FIELDS}")).await?;
        Ok(self.issue_of(answer))
    }

    /// A page of the issues a search's JQL finds, to a limit, by each edition's search, from where the page before stopped:
    /// Cloud's by the token it gave, Data Center's by the offset of the next.
    async fn search(
        &self,
        jql: &str,
        limit: usize,
        cursor: Option<&str>,
    ) -> Result<IssuePage, ConnectorFailed> {
        let start = cursor.map_or(0, whole_at);
        let from = match cursor {
            Some(cursor) if self.cloud => format!("&nextPageToken={}", encode_component(cursor)),
            _ if self.cloud || start == 0 => String::new(),
            _ => format!("&startAt={start}"),
        };
        let at = if self.cloud { "search/jql" } else { "search" };
        let jql = encode_component(jql);
        let answer: SearchAnswer = self
            .get(&format!(
                "/{at}?jql={jql}&maxResults={limit}&fields={FIELDS}{from}"
            ))
            .await?;
        let next = if self.cloud {
            answer.next.flatten().filter(|_| answer.last != Some(true))
        } else {
            let read = answer.issues.len();
            let to = answer.start.unwrap_or_else(|| Num::from(start)).0 + Num::from(read).0;
            let more = read > 0 && answer.total.is_some_and(|total| to < total.0);
            more.then(|| Num(to).to_string())
        };
        let issues = answer.issues.into_iter();
        Ok(IssuePage {
            issues: issues.map(|issue| self.issue_of(issue)).collect(),
            next,
        })
    }

    /// The people a name finds, by Cloud's account id or Data Center's user name.
    async fn people_named(&self, name: &str) -> Result<Vec<String>, ConnectorFailed> {
        let name = encode_component(name);
        let path = if self.cloud {
            format!("/user/search?query={name}&maxResults=10")
        } else {
            format!("/user/search?username={name}")
        };
        let users: Vec<User> = self.get(&path).await?;
        Ok(users.iter().map(taken_as).cloned().collect())
    }

    /// The site's priorities, as it lists them.
    pub(super) async fn priorities(&self) -> Result<Vec<Named>, ConnectorFailed> {
        self.get("/priority").await
    }

    /// The keys there are issues of, among those named, each read on its own.
    async fn there(&self, keys: &[String]) -> Result<Vec<String>, ConnectorFailed> {
        let mut asking: Vec<Asked<'_, Option<String>>> = Vec::new();
        for key in keys {
            asking.push(Box::pin(async move {
                match self.issue(key).await {
                    Err(refused) if refused.reason == Reason::NotFound => Ok(None),
                    issue => issue.map(|issue| Some(issue.key)),
                }
            }));
        }
        Ok(together(4, asking).await?.into_iter().flatten().collect())
    }

    /// A page of what a query's JQL finds. Jira refuses a search naming a key it hasn't: each is read on its own, and those it
    /// has searched for again.
    async fn found(&self, query: &IssueQuery, found: &Found) -> Result<IssuePage, ConnectorFailed> {
        let Some(jql) = jql_for(query, found) else {
            return Ok(NONE);
        };
        let cursor = query.cursor.as_deref();
        let keys = keys_of(query);
        match self.search(&jql, query.limit, cursor).await {
            Err(refused)
                if !keys.is_empty()
                    && refused.reason == Reason::Rejected
                    && refused.status == Some(400) =>
            {
                let there = self.there(&keys).await?;
                if there.is_empty() {
                    return Ok(NONE);
                }
                let again = IssueQuery {
                    keys: Some(there),
                    ..query.clone()
                };
                match jql_for(&again, found) {
                    None => Ok(NONE),
                    Some(jql) => self.search(&jql, query.limit, cursor).await,
                }
            }
            page => page,
        }
    }

    /// A page of what a query finds, by JQL, from where the page before stopped. Jira's status categories are three: a backlog
    /// is told from to do, and cancelled from done, after its search, so a page can hold fewer.
    pub(super) async fn find(&self, query: &IssueQuery) -> Result<IssuePage, ConnectorFailed> {
        if let Some(refused) = JIRA_TRACKING.unfindable(query).first() {
            let why = if *refused == IssueFilter::Project {
                "A Jira project is where its issues live: find in it as the container".to_owned()
            } else {
                format!("Jira can't narrow a search by {refused}")
            };
            return Err(cant_find(self.product(), why));
        }
        let strange = |parent: &&String| jira_key_of(parent).is_none();
        if let Some(parent) = query.parent.as_ref().filter(strange) {
            let why =
                format!("A parent is a Jira issue's key, such as PROJ-123: {parent} isn't one");
            return Err(cant_find(self.product(), why));
        }
        if none_is_jiras(query) {
            return Ok(NONE);
        }
        let someone = query.assignee.iter().flatten().next();
        let named = someone.map(|named| trim(named));
        let named = named.map(|named| named.strip_prefix('@').unwrap_or(named));
        let people = match named {
            None | Some("") => Vec::new(),
            Some(named) => self.people_named(named).await?,
        };
        let mut levels = query.priority.iter().flatten();
        let priorities = if levels.any(|level| *level != Priority::None) {
            let priorities = self.priorities().await?.into_iter();
            priorities.map(|one| one.name).collect()
        } else {
            Vec::new()
        };
        let mut page = self.found(query, &Found { people, priorities }).await?;
        if query.status.is_some() || query.updated_since.is_some() {
            let after = IssueQuery {
                status: query.status.clone(),
                updated_since: query.updated_since.clone(),
                ..IssueQuery::of(IssueState::All, query.limit)
            };
            page.issues.retain(|issue| after.matches(issue, None));
        }
        Ok(page)
    }

    pub(super) async fn mine(&self, which: &Mine) -> Result<Vec<Issue>, ConnectorFailed> {
        let on = which.container.as_ref();
        let on = on.map(|project| format!(" AND project = {}", quoted(project)));
        let jql = format!(
            "assignee = currentUser() AND statusCategory != Done{} ORDER BY updated DESC",
            on.unwrap_or_default()
        );
        let page = self.search(&jql, which.limit.unwrap_or(MINE), None).await?;
        Ok(page.issues)
    }

    /// The latest first, as Jira pages them, so the latest are those within the limit; then oldest first.
    pub(super) async fn comments(
        &self,
        issue: &Issue,
        limit: usize,
    ) -> Result<Vec<IssueComment>, ConnectorFailed> {
        let path = issue_path(&issue.reference);
        let Comments { comments } = self
            .get(&format!(
                "{path}/comment?orderBy=-created&maxResults={limit}"
            ))
            .await?;
        let comment = |comment: CommentAnswer| IssueComment {
            author: comment.author.iter().flatten().next().map(person_of),
            body: markdown_of(comment.body.iter().flatten().next()),
            at: iso_of(&comment.created),
        };
        Ok(comments.into_iter().rev().map(comment).collect())
    }
}
