//! What GitHub does its own way: as a code host, its CLI's sign-in, its 5,000 requests an hour, a pull request's head kept at
//! `refs/pull/<n>/head`, teams among reviewers, no verdict from a pull request's own author, and `<picture>` drawn in a
//! description, and its calls past the model, by REST, and GraphQL for a review thread and a draft, which REST can't do; and
//! as a tracker, what of an issue it changes and finds by.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde_json::{Value, json};
use url::Url;

use super::{PRODUCT, repo_path};
use crate::code_hosts::mentions::mentioned;
use crate::http::{host_of, without_trailing_slashes};
use crate::json::{Fields, Num};
use crate::model::{
    Assignees, Called, ChangeRequest, FindBy, HostAllowance, HostCalls, HostCli, HostWords,
    Hosting, IssueField, IssueFilter, Repository, TrackerCapabilities, answer_of, cant_take,
    plain_page,
};
use crate::products::escapes::encode_component;
use crate::service_api::{ApiRequest, ServiceApi};
use crate::shape::{Shape as _, shape};

/// How many of a search's matches GitHub gives, however it is paged.
const SEARCHED: u32 = 1000;

/// What GitHub is as a tracker: it has no links, nor a status of its own for work under way; it changes all but the fields
/// GitHub's issues haven't (`no_field`), files one with its people, milestone and type, and takes several people on an issue.
pub static GITHUB_TRACKING: LazyLock<TrackerCapabilities> = LazyLock::new(|| {
    // Its issue search narrows by each it has; issues by number Althar reads one by one. It has no priority or cycle.
    let searched = [
        IssueFilter::Text,
        IssueFilter::Labels,
        IssueFilter::Status,
        IssueFilter::Project,
        IssueFilter::Milestone,
        IssueFilter::Assignee,
        IssueFilter::Parent,
        IssueFilter::UpdatedSince,
    ];
    let mut finds = BTreeMap::from(searched.map(|filter| (filter, FindBy::Search)));
    finds.insert(IssueFilter::Keys, FindBy::After);
    TrackerCapabilities {
        links: false,
        starts: false,
        changes: vec![
            IssueField::Status,
            IssueField::Close,
            IssueField::Assignee,
            IssueField::Labels,
            IssueField::Project,
            IssueField::Milestone,
            IssueField::Parent,
            IssueField::Type,
            IssueField::Title,
            IssueField::Description,
        ],
        creates: vec![
            IssueField::Assignee,
            IssueField::Milestone,
            IssueField::Type,
        ],
        assignees: Assignees::Many,
        finds,
        repositories: true,
        gaps: BTreeMap::from([(
            IssueField::Due,
            "GitHub’s issues have no due date".to_owned(),
        )]),
    }
});

/// Whether an API's address is an Enterprise Server's.
pub(super) fn is_server(api_url: &str) -> bool {
    without_trailing_slashes(api_url).ends_with("/api/v3")
}

/// Where a picture for a conversation is uploaded: GitHub's uploads host, beside its own (github.com's, or a ghe.com
/// tenant's), as its own CLI attaches one (gh 2.99, --attach). Enterprise Server takes none.
pub(super) fn uploads_of(api_url: &str, web_url: &str) -> Option<String> {
    let host = Url::parse(web_url).ok().map(|url| host_of(&url));
    let host = host.filter(|_| !is_server(api_url))?;
    Some(format!("https://uploads.{host}/user-attachments/assets"))
}

/// What GitHub does its own way as a code host.
pub static GITHUB_HOSTING: Hosting = Hosting {
    service: "GitHub",
    // A token gh signed in with is its OAuth app's, which no other way in gives.
    cli: Some(HostCli {
        tool: "gh",
        tokens: Some("gho_"),
    }),
    allowance: HostAllowance {
        hourly: 5_000,
        per_minute: false,
    },
    change_ref: |number| Some(format!("refs/pull/{number}/head")),
    refs_kept: true,
    scm: false,
    page: plain_page,
    teams: true,
    branch_checks: true,
    own_verdicts: false,
    pictures: |api_url, web_url| uploads_of(api_url, web_url).is_some(),
    themed_pictures: true,
    merges_at_head: true,
    // Its auto-merge checks the head only as it is turned on: a later push by a writer leaves it on, so it merges that head.
    auto_merges_at_head: false,
    reruns_whole: false,
    git_sign_in: Some(&["gh auth login", "gh auth setup-git"]),
    mentions,
    // Asked by `@claude`, `@copilot`, `@codex`, `@cursor` and the like on a pull request, these push a fix to it.
    coding_agents: &[
        "claude[bot]",
        "Copilot",
        "copilot-swe-agent[bot]",
        "codex",
        "chatgpt-codex-connector[bot]",
        "cursor[bot]",
        "devin-ai-integration[bot]",
        "google-labs-jules[bot]",
    ],
    says: HostWords {
        queue_button: "Merge when ready",
        not_rerun: Some(
            "only a GitHub Actions job runs again from Althar, and it comes from another service",
        ),
        token_writes: Some(|owner| {
            format!("a fine-grained token’s Contents: Read and write, made for {owner}")
        }),
    },
    calls: &Calls,
};

/// An app is mentioned by its name, its login without `[bot]`: `@claude` asks `claude[bot]`.
fn mentions(body: &str, login: &str) -> bool {
    let ends = login.len().checked_sub("[bot]".len());
    let app = ends.and_then(|at| Some((login.get(..at)?, login.get(at..)?)));
    let app = app.filter(|(_, end)| end.eq_ignore_ascii_case("[bot]"));
    mentioned(body, app.map_or(login, |(name, _)| name))
}

shape! {
    struct Page { url: String }
    struct ThreadIn { pull("pullRequest"): Page }
    struct ThreadAnswer { node: Option<ThreadIn> }

    struct NodeId { node_id: String }

    struct SearchAnswer {
        total_count: Num,
        incomplete_results: bool,
        items: Vec<Fields>,
    }
}

/// A GraphQL query and what it is asked with.
fn asking(query: String, id: &str) -> ApiRequest {
    let variables = Fields::from_iter([("id".to_owned(), json!(id))]);
    ApiRequest {
        query: Some(query),
        variables: Some(variables),
        ..ApiRequest::default()
    }
}

/// A GET.
fn reading(path: String) -> ApiRequest {
    ApiRequest {
        path: Some(path),
        ..ApiRequest::default()
    }
}

/// GitHub's calls past the model.
struct Calls;

impl HostCalls for Calls {
    fn change(&self, repository: &Repository, number: Num) -> String {
        format!("{}/pulls/{number}", repo_path(&repository.path))
    }

    fn reviewers<'a>(
        &'a self,
        _api: &'a dyn ServiceApi,
        at: &'a str,
        reviewers: &'a [String],
        teams: &'a [String],
    ) -> Called<'a, ApiRequest> {
        let request = ApiRequest {
            method: Some("POST".to_owned()),
            path: Some(format!("{at}/requested_reviewers")),
            body: Some(json!({ "reviewers": reviewers, "team_reviewers": teams })),
            ..ApiRequest::default()
        };
        Box::pin(std::future::ready(Ok(request)))
    }

    fn resolve<'a>(
        &'a self,
        api: &'a dyn ServiceApi,
        _at: &'a str,
        url: &'a str,
        thread: &'a str,
        resolved: bool,
    ) -> Called<'a, ApiRequest> {
        Box::pin(async move {
            let whose = "query($id: ID!) { node(id: $id) { ... on PullRequestReviewThread { pullRequest { url } } } }";
            let target = api.request(&asking(whose.to_owned(), thread)).await?;
            let target: ThreadAnswer = answer_of(PRODUCT, &target.body)?;
            let own = target
                .node
                .is_some_and(|node| node.pull.url.to_lowercase() == url.to_lowercase());
            if !own {
                let why = "That review thread belongs to another pull request.";
                return Err(cant_take(PRODUCT, why).into());
            }
            let does = if resolved { "resolve" } else { "unresolve" };
            let query = format!(
                "mutation($id: ID!) {{ result: {does}ReviewThread(input: {{ threadId: $id }}) {{ thread {{ id isResolved }} }} }}"
            );
            Ok(asking(query, thread))
        })
    }

    fn draft<'a>(
        &'a self,
        api: &'a dyn ServiceApi,
        at: &'a str,
        _change: &'a ChangeRequest,
    ) -> Called<'a, ApiRequest> {
        Box::pin(async move {
            let raw = api.request(&reading(at.to_owned())).await?;
            let NodeId { node_id } = answer_of(PRODUCT, &raw.body)?;
            let query = "mutation($id: ID!) { result: convertPullRequestToDraft(input: { pullRequestId: $id }) { pullRequest { id isDraft } } }";
            Ok(asking(query.to_owned(), &node_id))
        })
    }

    /// Its issue search, narrowed to pull requests; it gives a thousand matches at most, so a larger search is split by dates.
    fn search<'a>(
        &'a self,
        api: &'a dyn ServiceApi,
        query: &'a str,
        page: u32,
        limit: u32,
    ) -> Option<Called<'a, Fields>> {
        Some(Box::pin(async move {
            if page.saturating_sub(1).saturating_mul(limit) >= SEARCHED {
                let why = "GitHub Search returns at most 1000 matches per query. Split by created or updated dates and search each range.";
                return Err(cant_take(PRODUCT, why).into());
            }
            let q = encode_component(&format!("is:pr {query}"));
            let at = format!(
                "/search/issues?q={q}&sort=updated&order=desc&per_page={limit}&page={page}"
            );
            let result = api.request(&reading(at)).await?;
            let found: SearchAnswer = answer_of(PRODUCT, &result.body)?;
            let read = page.saturating_mul(limit);
            let more = Num::from(read) < found.total_count;
            let next = (more && read < SEARCHED).then(|| page + 1);
            let partition = found.total_count > Num::from(SEARCHED) || found.incomplete_results;
            let items = found.items.into_iter().map(Value::Object);
            let answer = json!({
                "total_count": found.total_count,
                "incomplete_results": found.incomplete_results,
                "items": items.collect::<Value>(),
                "next_page": next,
                "window_exhausted": more && read >= SEARCHED,
                "partition_required": partition,
            });
            Ok(Fields::fits(&answer).unwrap_or_default())
        }))
    }
}
