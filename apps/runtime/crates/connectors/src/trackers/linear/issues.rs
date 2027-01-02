//! Linear's issues as they are read, found, listed and commented on, and the teams they are filed in.

use althar_kit::js::compare_plain;
use serde_json::json;

use super::answers::{
    Assigned, CommentAnswer, Commented, Comments, Connection, Done, ISSUE_FIELDS, IssueAnswer,
    Issues, Linked, Nodes, OfIssue, OfViewer, Teams, VIEWER, Viewer,
};
use super::filter::{filter_of, key_of, key_parts_of};
use super::{Linear, MOST, PRODUCT, rejected};
use crate::errors::ConnectorFailed;
use crate::http::paged;
use crate::json::fields;
use crate::model::{
    Account, Container, Issue, IssueComment, IssuePage, IssueQuery, Mine, NewLink, cant_find,
};
use crate::shape::shape;

/// How many of the account's issues are listed where it isn't said.
const MINE: usize = 50;

shape! {
    struct Team { id: String, key: String, name: String }
}

impl Linear {
    /// A token reaches one workspace: who it is there, and which, as its links name it.
    pub(super) async fn account(&self) -> Result<Account, ConnectorFailed> {
        let query = format!("query {{ {VIEWER} }}");
        let me: Viewer = self.http.graphql(&self.url, &query, json!({})).await?;
        Ok(me.account())
    }

    /// An issue by its key or id, as Linear has it now.
    pub(super) async fn issue(&self, reference: &str) -> Result<Issue, ConnectorFailed> {
        let query =
            format!("query($id: String!) {{ issue(id: $id) {{ ...IssueFields }} }} {ISSUE_FIELDS}");
        let which = json!({ "id": key_of(reference) });
        let OfIssue(issue) = self
            .http
            .graphql::<OfIssue<IssueAnswer>>(&self.url, &query, which)
            .await?;
        Ok(issue.issue())
    }

    pub(super) async fn mine(&self, which: &Mine) -> Result<Vec<Issue>, ConnectorFailed> {
        let query = format!(
            r#"query($first: Int!) {{
            viewer {{ assignedIssues(first: $first, orderBy: updatedAt, filter: {{ state: {{ type: {{ nin: ["completed", "canceled"] }} }} }}) {{
              nodes {{ ...IssueFields }}
            }} }}
          }} {ISSUE_FIELDS}"#
        );
        let first = json!({ "first": which.limit.unwrap_or(MINE) });
        let OfViewer(Assigned(Nodes(issues))) = self
            .http
            .graphql::<OfViewer<Assigned<Nodes<Vec<IssueAnswer>>>>>(&self.url, &query, first)
            .await?;
        Ok(issues.into_iter().map(IssueAnswer::issue).collect())
    }

    /// Keys none of which is Linear's (`#12`) find nothing, unasked.
    pub(super) async fn find(&self, query: &IssueQuery) -> Result<IssuePage, ConnectorFailed> {
        let strange = |parent: &&String| key_parts_of(parent).is_none();
        if let Some(parent) = query.parent.as_ref().filter(strange) {
            let why = "A parent is a Linear issue's key, such as MER-231";
            return Err(cant_find(PRODUCT, format!("{why}: {parent} isn't one")));
        }
        let Some(filter) = filter_of(query) else {
            return Ok(IssuePage {
                issues: Vec::new(),
                next: None,
            });
        };
        let asked = format!(
            "query($first: Int!, $after: String, $filter: IssueFilter) {{
            issues(first: $first, after: $after, orderBy: updatedAt, filter: $filter) {{ nodes {{ ...IssueFields }} pageInfo {{ hasNextPage endCursor }} }}
          }} {ISSUE_FIELDS}"
        );
        let variables = fields([
            ("first", Some(json!(query.limit.min(MOST)))),
            ("after", query.cursor.as_ref().map(|cursor| json!(cursor))),
            ("filter", Some(filter)),
        ]);
        let Issues(page) = self
            .http
            .graphql::<Issues<Connection<IssueAnswer>>>(&self.url, &asked, variables)
            .await?;
        Ok(IssuePage {
            next: page.next(),
            issues: page.nodes.into_iter().map(IssueAnswer::issue).collect(),
        })
    }

    /// Its latest, as Linear lists them newest first, put back in the order they were written.
    pub(super) async fn comments(
        &self,
        issue: &Issue,
        limit: usize,
    ) -> Result<Vec<IssueComment>, ConnectorFailed> {
        let query = "query($id: String!, $first: Int!) { issue(id: $id) { comments(first: $first, orderBy: createdAt) { nodes { body createdAt user { id name displayName } } } } }";
        let which = json!({ "id": issue.id, "first": limit.min(MOST) });
        let OfIssue(Comments(Nodes(mut comments))) = self
            .http
            .graphql::<OfIssue<Comments<Nodes<Vec<CommentAnswer>>>>>(&self.url, query, which)
            .await?;
        comments.sort_by(|a, b| compare_plain(&a.created_at, &b.created_at));
        Ok(comments.into_iter().map(CommentAnswer::comment).collect())
    }

    /// Linear says whether it took each: one it says it didn't is refused, never taken as done.
    pub(super) async fn comment(&self, issue: &Issue, body: &str) -> Result<(), ConnectorFailed> {
        let query = "mutation($issueId: String!, $body: String!) { commentCreate(input: { issueId: $issueId, body: $body }) { success } }";
        let said = json!({ "issueId": issue.id, "body": body });
        let posted = self.http.graphql(&self.url, query, said);
        let Commented::<Done>(Done { success }) = posted.await?;
        let refused = || rejected("Linear did not post the comment");
        success.then_some(()).ok_or_else(refused)
    }

    pub(super) async fn link(&self, issue: &Issue, link: &NewLink) -> Result<(), ConnectorFailed> {
        let query = "mutation($issueId: String!, $url: String!, $title: String) { attachmentLinkURL(issueId: $issueId, url: $url, title: $title) { success } }";
        let what = json!({ "issueId": issue.id, "url": link.url, "title": link.title });
        let linked = self.http.graphql(&self.url, query, what);
        let Linked::<Done>(Done { success }) = linked.await?;
        let refused = || rejected("Linear did not link it");
        success.then_some(()).ok_or_else(refused)
    }

    /// A team is where a Linear issue is filed.
    pub(super) async fn containers(&self) -> Result<Vec<Container>, ConnectorFailed> {
        let teams: Vec<Team> = paged(None, |after: Option<String>| async move {
            let query = "query($after: String) { teams(first: 100, after: $after) { nodes { id key name } pageInfo { hasNextPage endCursor } } }";
            let from = json!({ "after": after });
            let page = self.http.graphql(&self.url, query, from);
            let Teams::<Connection<Team>>(page) = page.await?;
            Ok(page.into())
        })
        .await?;
        let container = |team: Team| Container {
            id: team.id,
            key: Some(team.key),
            name: team.name,
        };
        Ok(teams.into_iter().map(container).collect())
    }
}
