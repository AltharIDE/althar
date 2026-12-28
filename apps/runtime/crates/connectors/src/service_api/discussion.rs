//! An issue's whole discussion, past the few comments the model reads: its pages, whose a comment is, and the calls that
//! edit one or answer it.

use serde::Serialize;
use serde_json::{Value, json};
use url::Url;

use super::{ApiRequest, ServiceApi};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::{Fields, Num, fields, number_in};
use crate::model::Product;
use crate::products::escapes::encode_component;
use crate::shape::{Shape, shape};
use crate::trackers::jira::text::{AdfNode, adf_of, markdown_of_adf, wiki_of};

althar_kit::js::patterns! {
    /// An issue of a repository: `owner/name#12`.
    ISSUE = new(r"^(.+)#(\d+)$");
    /// A comment's time, in milliseconds.
    TIME = new(r"^\d+$");
}

/// The issue a discussion is of.
#[derive(Clone, Copy, Debug)]
pub struct DiscussedIssue<'a> {
    /// The service's id for it.
    pub id: &'a str,
    /// What people call it.
    pub reference: &'a str,
}

impl<'a> DiscussedIssue<'a> {
    /// Its repository and its number, where its reference names them.
    fn parts(&self) -> (&'a str, &'a str) {
        let mut parts = self.reference.split('#');
        let mut part = || parts.next().unwrap_or_default();
        (part(), part())
    }
}

/// A page of a discussion.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct IssueDiscussion {
    /// Its comments as the service has them.
    pub comments: Vec<Fields>,
    /// What the next page is asked for with; none after the last.
    pub next: Option<String>,
}

shape! {
    struct PageInfo {
        has_next_page("hasNextPage"): bool,
        end_cursor("endCursor"): Option<String>,
    }
    struct Page { nodes: Vec<Fields>, page_info("pageInfo"): PageInfo }
    struct Discussed { comments: Page }
    struct LinearPage { issue: Discussed }
    struct Thread { id: String, individual_note: bool, notes: Vec<Fields> }
    struct JiraPage { comments: Vec<Fields>, start_at("startAt"): Num, total: Num }
    struct ClickUpPage { comments: Vec<Fields> }
    struct LinearIssue { id: String }
    struct LinearComment { issue: Option<LinearIssue> }
    struct LinearTarget { comment: LinearComment }
    struct GitHubTarget { issue_url: String }
}

/// The largest whole number JavaScript counts to exactly.
const MAX_SAFE: f64 = 9_007_199_254_740_991.0;

fn invalid(product: Product, message: &str) -> ConnectorFailed {
    ConnectorFailed::new(product, Reason::InvalidResponse, message)
}

fn rejected(product: Product, message: &str) -> ConnectorFailed {
    ConnectorFailed::new(product, Reason::Rejected, message)
}

fn decoded<S: Shape>(product: Product, value: &Value) -> Result<S, ConnectorFailed> {
    S::fits(value)
        .ok_or_else(|| invalid(product, "The service returned an invalid discussion page."))
}

/// The page a cursor names by its number.
fn number_page(product: Product, cursor: Option<&str>, first: u32) -> Result<Num, ConnectorFailed> {
    let first = f64::from(first);
    let page = match cursor {
        None => first,
        // An empty one is `Number('')`.
        Some("") => 0.0,
        Some(cursor) => number_in(cursor).unwrap_or(f64::NAN),
    };
    let whole = page.fract() == 0.0 && page.abs() <= MAX_SAFE;
    let page = (whole && page >= first).then_some(Num(page));
    page.ok_or_else(|| rejected(product, "Invalid discussion cursor."))
}

fn get(path: String) -> ApiRequest {
    ApiRequest {
        path: Some(path),
        ..ApiRequest::default()
    }
}

fn graphql(query: &str, variables: Value) -> ApiRequest {
    ApiRequest {
        query: Some(query.to_owned()),
        variables: variables.as_object().cloned(),
        ..ApiRequest::default()
    }
}

fn sent(method: &str, path: String, body: Value) -> ApiRequest {
    ApiRequest {
        method: Some(method.to_owned()),
        path: Some(path),
        body: Some(body),
        ..ApiRequest::default()
    }
}

fn text<'a>(fields: Option<&'a Fields>, name: &str) -> Option<&'a str> {
    fields?.get(name)?.as_str()
}

/// The service's comments, unabridged, with ids and an explicit continuation.
pub async fn read_issue_discussion(
    product: Product,
    api: &dyn ServiceApi,
    issue: DiscussedIssue<'_>,
    cursor: Option<&str>,
    limit: Option<Num>,
) -> Result<IssueDiscussion, ConnectorFailed> {
    let limit = Num(limit.map_or(50.0, |limit| limit.0).clamp(1.0, 100.0));
    let reading = Reading {
        product,
        api,
        issue,
        cursor,
        limit,
    };
    match product {
        Product::Linear => reading.linear().await,
        Product::GitHub => reading.github().await,
        Product::GitLab => reading.gitlab().await,
        Product::JiraCloud | Product::JiraDataCenter => reading.jira().await,
        Product::Trello => reading.trello().await,
        Product::ClickUp => reading.clickup().await,
        _ => Err(rejected(
            product,
            "This connection has no issue discussion API.",
        )),
    }
}

/// A page of a discussion, being read.
struct Reading<'a> {
    product: Product,
    api: &'a dyn ServiceApi,
    issue: DiscussedIssue<'a>,
    cursor: Option<&'a str>,
    limit: Num,
}

impl Reading<'_> {
    /// The page after this one, where the service says there is one or this one is full.
    fn after(&self, page: Num, linked: Option<String>, count: usize) -> Option<String> {
        let more = linked.is_some() || Num::from(count) == self.limit;
        more.then(|| Num(page.0 + 1.0).to_string())
    }

    /// The issue's repository and its number, which its reference has to say.
    fn repository(&self) -> Result<(&str, &str), ConnectorFailed> {
        let [_, repository, number] = ISSUE.exec::<3>(self.issue.reference).unwrap_or_default();
        repository.zip(number).ok_or_else(|| {
            let why = "An issue reference needs its repository and number.";
            rejected(self.product, why)
        })
    }

    async fn linear(&self) -> Result<IssueDiscussion, ConnectorFailed> {
        let query = "query($id: String!, $first: Int!, $after: String) { issue(id: $id) { comments(first: $first, after: $after, orderBy: createdAt) { nodes { id body createdAt updatedAt url user { id name displayName } parent { id } } pageInfo { hasNextPage endCursor } } } }";
        let variables = json!({ "id": self.issue.id, "first": self.limit, "after": self.cursor });
        let answer = self.api.request(&graphql(query, variables)).await?;
        let page: LinearPage = decoded(self.product, &answer.body)?;
        let Page { nodes, page_info } = page.issue.comments;
        let end = page_info.end_cursor;
        let stuck = end.is_none() || end.as_deref() == self.cursor;
        if page_info.has_next_page && stuck {
            let why = "The discussion has more comments but its continuation did not advance.";
            return Err(invalid(self.product, why));
        }
        Ok(IssueDiscussion {
            comments: nodes,
            next: end.filter(|_| page_info.has_next_page),
        })
    }

    async fn github(&self) -> Result<IssueDiscussion, ConnectorFailed> {
        let (repository, number) = self.repository()?;
        let page = number_page(self.product, self.cursor, 1)?;
        let limit = self.limit;
        let path =
            format!("/repos/{repository}/issues/{number}/comments?per_page={limit}&page={page}");
        let answer = self.api.request(&get(path)).await?;
        let comments: Vec<Fields> = decoded(self.product, &answer.body)?;
        let next = self.after(page, answer.next, comments.len());
        Ok(IssueDiscussion { comments, next })
    }

    async fn gitlab(&self) -> Result<IssueDiscussion, ConnectorFailed> {
        let (repository, number) = self.repository()?;
        let page = number_page(self.product, self.cursor, 1)?;
        let (repository, limit) = (encode_component(repository), self.limit);
        let path = format!(
            "/projects/{repository}/issues/{number}/discussions?per_page={limit}&page={page}"
        );
        let answer = self.api.request(&get(path)).await?;
        let threads: Vec<Thread> = decoded(self.product, &answer.body)?;
        let next = self.after(page, answer.next, threads.len());
        let mut comments = Vec::new();
        for thread in threads {
            let id = (!thread.individual_note).then_some(thread.id);
            comments.extend(thread.notes.into_iter().map(|mut note| {
                note.insert("threadId".to_owned(), json!(id));
                note
            }));
        }
        Ok(IssueDiscussion { comments, next })
    }

    async fn jira(&self) -> Result<IssueDiscussion, ConnectorFailed> {
        let start = number_page(self.product, self.cursor, 0)?;
        let (issue, limit) = (encode_component(self.issue.reference), self.limit);
        let path =
            format!("/issue/{issue}/comment?orderBy=created&startAt={start}&maxResults={limit}");
        let answer = self.api.request(&get(path)).await?;
        let page: JiraPage = decoded(self.product, &answer.body)?;
        if page.comments.is_empty() && page.start_at < page.total {
            let why = "Jira returned an empty discussion page before its reported end.";
            return Err(invalid(self.product, why));
        }
        let end = Num(page.start_at.0 + Num::from(page.comments.len()).0);
        let mut comments = page.comments;
        if self.product == Product::JiraCloud {
            for comment in &mut comments {
                if let Some(body) = comment.get_mut("body")
                    && let Some(adf) = AdfNode::fits(body)
                {
                    *body = json!(markdown_of_adf(&adf));
                }
            }
        }
        Ok(IssueDiscussion {
            comments,
            next: (end < page.total).then(|| end.to_string()),
        })
    }

    async fn trello(&self) -> Result<IssueDiscussion, ConnectorFailed> {
        let (card, limit) = (encode_component(self.issue.id), self.limit);
        let before = self.cursor.map(encode_component);
        let before = before
            .map(|before| format!("&before={before}"))
            .unwrap_or_default();
        let path = format!(
            "/cards/{card}/actions?filter=commentCard&limit={limit}&memberCreator=true{before}"
        );
        let answer = self.api.request(&get(path)).await?;
        let comments: Vec<Fields> = decoded(self.product, &answer.body)?;
        let full = Num::from(comments.len()) == limit;
        let next = text(comments.last(), "id")
            .filter(|_| full)
            .map(str::to_owned);
        Ok(IssueDiscussion { comments, next })
    }

    /// Newest first, a page of 25 at a time; the next page starts from the oldest of this one, by its date and id.
    async fn clickup(&self) -> Result<IssueDiscussion, ConnectorFailed> {
        let from = match self.cursor {
            None => String::new(),
            Some(cursor) => {
                let mut parts = cursor.split(':');
                let date = parts.next().filter(|date| TIME.test(date));
                let from = date
                    .zip(parts.next())
                    .ok_or_else(|| rejected(self.product, "Invalid discussion cursor."))?;
                format!("?start={}&start_id={}", from.0, encode_component(from.1))
            }
        };
        let path = format!("/task/{}/comment{from}", encode_component(self.issue.id));
        let answer = self.api.request(&get(path)).await?;
        let ClickUpPage { comments } = decoded(self.product, &answer.body)?;
        let last = comments.last().filter(|_| comments.len() >= 25);
        let next = text(last, "date").zip(text(last, "id"));
        let next = next.map(|(date, id)| format!("{date}:{id}"));
        Ok(IssueDiscussion { comments, next })
    }
}

/// Whether a comment is the issue's, before it is edited or replied to: Linear's and GitHub's are written to by the
/// comment's id alone, so each is read first, and its issue compared. The others' are taken as named.
pub async fn comment_on_issue(
    product: Product,
    api: &dyn ServiceApi,
    issue: DiscussedIssue<'_>,
    comment: &str,
) -> Result<bool, ConnectorFailed> {
    if product == Product::Linear {
        let query = "query($id: String!) { comment(id: $id) { id issue { id } parent { id } } }";
        let target = api
            .request(&graphql(query, json!({ "id": comment })))
            .await?;
        let target: LinearTarget = decoded(product, &target.body)?;
        return Ok(target.comment.issue.is_some_and(|of| of.id == issue.id));
    }
    if product == Product::GitHub {
        let (repository, number) = issue.parts();
        let path = format!(
            "/repos/{repository}/issues/comments/{}",
            encode_component(comment)
        );
        let target = api.request(&get(path)).await?;
        let target: GitHubTarget = decoded(product, &target.body)?;
        // An address that doesn't read says nothing of whose the comment is.
        let of = Url::parse(&target.issue_url)
            .map_err(|_| invalid(product, "The service returned an invalid discussion page."))?;
        let own = format!("/repos/{repository}/issues/{number}").to_lowercase();
        return Ok(of.path().to_lowercase().ends_with(&own));
    }
    Ok(true)
}

/// The call that edits the comment `id`, or that answers `parent`: editing addresses a stable comment id; replies use
/// Linear's root comment or GitLab's discussion id.
pub fn issue_comment_request(
    product: Product,
    issue: DiscussedIssue<'_>,
    body: &str,
    id: Option<&str>,
    parent: Option<&str>,
) -> Result<ApiRequest, ConnectorFailed> {
    if product == Product::Linear {
        return Ok(match id {
            None => {
                let input = fields([
                    ("issueId", Some(json!(issue.id))),
                    ("body", Some(json!(body))),
                    ("parentId", parent.map(|parent| json!(parent))),
                ]);
                let query = "mutation($input: CommentCreateInput!) { result: commentCreate(input: $input) { success comment { id body url parent { id } } } }";
                graphql(query, json!({ "input": input }))
            }
            Some(id) => {
                let query = "mutation($id: String!, $input: CommentUpdateInput!) { result: commentUpdate(id: $id, input: $input) { success comment { id body url } } }";
                graphql(query, json!({ "id": id, "input": { "body": body } }))
            }
        });
    }
    let (repository, number) = issue.parts();
    let project = encode_component(repository);
    if let Some(parent) = parent {
        if product != Product::GitLab {
            let why =
                "This tracker does not have native threaded issue comments; use comment_on_issue.";
            return Err(rejected(product, why));
        }
        let thread = encode_component(parent);
        let path = format!("/projects/{project}/issues/{number}/discussions/{thread}/notes");
        return Ok(sent("POST", path, json!({ "body": body })));
    }
    let id = id.ok_or_else(|| rejected(product, "Name the comment to edit by its ID."))?;
    let id = encode_component(id);
    let same = json!({ "body": body });
    match product {
        Product::GitHub => {
            let path = format!("/repos/{repository}/issues/comments/{id}");
            Ok(sent("PATCH", path, same))
        }
        Product::GitLab => {
            let path = format!("/projects/{project}/issues/{number}/notes/{id}");
            Ok(sent("PUT", path, same))
        }
        Product::JiraCloud | Product::JiraDataCenter => {
            let written = if product == Product::JiraCloud {
                adf_of(body)
            } else {
                json!(wiki_of(body))
            };
            let path = format!("/issue/{}/comment/{id}", encode_component(issue.reference));
            Ok(sent("PUT", path, json!({ "body": written })))
        }
        Product::Trello => {
            let path = format!(
                "/cards/{}/actions/{id}/comments",
                encode_component(issue.id)
            );
            Ok(sent("PUT", path, json!({ "text": body })))
        }
        Product::ClickUp => {
            let path = format!("/comment/{id}");
            Ok(sent("PUT", path, json!({ "comment_text": body })))
        }
        _ => Err(rejected(
            product,
            "This connection has no issue comment API.",
        )),
    }
}
