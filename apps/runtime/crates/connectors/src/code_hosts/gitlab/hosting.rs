//! What GitLab does its own way: as a code host, its CLI's sign-in, a rate limit its headers say by the minute, a merge
//! request's head kept at `refs/merge-requests/<n>/head`, checks read at a commit, and auto-merge held to a head, and its calls
//! past the model, by REST; and as a tracker, what of an issue it changes and finds by.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde_json::{Value, json};

use super::PRODUCT;
use super::issues::ISSUE_CREATES;
use crate::code_hosts::mentions::mentioned;
use crate::json::{Fields, Num, as_number};
use crate::model::{
    Assignees, Called, ChangeRequest, FindBy, HostAllowance, HostCalls, HostCli, HostWords,
    Hosting, IssueField, IssueFilter, Repository, TrackerCapabilities, answer_of, cant_take,
    plain_page,
};
use crate::products::escapes::encode_component;
use crate::service_api::{ApiRequest, ServiceApi};
use crate::shape::{Shape as _, shape};

/// What GitLab does as a tracker: several people to an issue.
pub static GITLAB_TRACKING: LazyLock<TrackerCapabilities> = LazyLock::new(|| {
    // Its issues list narrows by each it has. It has no priority or project of an issue's own, and its epics and iterations are
    // paid tiers'.
    let searched = [
        IssueFilter::Text,
        IssueFilter::Labels,
        IssueFilter::Status,
        IssueFilter::Milestone,
        IssueFilter::Assignee,
        IssueFilter::UpdatedSince,
        IssueFilter::Keys,
    ];
    let gaps = [
        (
            IssueField::Project,
            "a GitLab issue’s project is where it lives: moving it is GitLab’s own Move",
        ),
        (
            IssueField::Cycle,
            "GitLab’s iterations are a group’s, on its paid tiers: Althar can’t set one yet",
        ),
        (
            IssueField::Parent,
            "GitLab’s epics are a group’s, on its paid tiers: Althar can’t set one yet",
        ),
    ];
    TrackerCapabilities {
        links: false,
        starts: false,
        changes: vec![
            IssueField::Status,
            IssueField::Close,
            IssueField::Assignee,
            IssueField::Labels,
            IssueField::Milestone,
            IssueField::Estimate,
            IssueField::Type,
            IssueField::Due,
            IssueField::Title,
            IssueField::Description,
        ],
        creates: ISSUE_CREATES.to_vec(),
        assignees: Assignees::Many,
        finds: BTreeMap::from(searched.map(|filter| (filter, FindBy::Search))),
        repositories: true,
        gaps: BTreeMap::from(gaps.map(|(field, why)| (field, why.to_owned()))),
    }
});

/// What GitLab does its own way as a code host.
pub static GITLAB_HOSTING: Hosting = Hosting {
    service: "GitLab",
    cli: Some(HostCli {
        tool: "glab",
        tokens: None,
    }),
    // Set by its administrator, and by the minute on gitlab.com: one request a second stands in.
    allowance: HostAllowance {
        hourly: 3_600,
        per_minute: true,
    },
    change_ref: |number| Some(format!("refs/merge-requests/{number}/head")),
    refs_kept: true,
    scm: false,
    page: plain_page,
    teams: false,
    branch_checks: false,
    own_verdicts: true,
    pictures: |_, _| true,
    themed_pictures: false,
    merges_at_head: true,
    auto_merges_at_head: true,
    reruns_whole: false,
    git_sign_in: Some(&["glab auth login"]),
    // A user, a bot's too, is mentioned by its username.
    mentions: mentioned,
    // Claude in a project's pipeline answers `@claude` on a merge request with a push.
    coding_agents: &["claude"],
    says: HostWords {
        queue_button: "Set to auto-merge",
        not_rerun: Some("only a pipeline's job runs again from Althar, and it isn't one"),
        token_writes: None,
    },
    calls: &Calls,
};

shape! {
    struct Reviewer { id: Num }
    struct Reviewed { reviewers: Vec<Reviewer> }
}

althar_kit::js::patterns! {
    /// Someone's numeric id.
    DIGITS = new(r"^\d+$");
    /// A title that says it is a draft.
    DRAFT = any_case(r"^draft:");
}

/// A change to a merge request, as GitLab takes it.
fn putting(path: String, body: Value) -> ApiRequest {
    ApiRequest {
        method: Some("PUT".to_owned()),
        path: Some(path),
        body: Some(body),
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

/// GitLab's calls past the model.
struct Calls;

impl HostCalls for Calls {
    fn change(&self, repository: &Repository, number: Num) -> String {
        let project = encode_component(&repository.id);
        format!("/projects/{project}/merge_requests/{number}")
    }

    /// Its reviewers are people by their numeric ids, which it replaces as a list.
    fn reviewers<'a>(
        &'a self,
        api: &'a dyn ServiceApi,
        at: &'a str,
        reviewers: &'a [String],
        _teams: &'a [String],
    ) -> Called<'a, ApiRequest> {
        Box::pin(async move {
            if reviewers.iter().any(|one| !DIGITS.test(one)) {
                let why = "GitLab reviewers are numeric user IDs; read /users with code_host_api to resolve names.";
                return Err(cant_take(PRODUCT, why).into());
            }
            let now = api.request(&reading(at.to_owned())).await?;
            let current: Reviewed = answer_of(PRODUCT, &now.body)?;
            let mut ids: Vec<Value> = Vec::new();
            let had = current.reviewers.iter().map(|one| one.id.value());
            for id in had.chain(reviewers.iter().map(|one| as_number(one))) {
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
            Ok(putting(at.to_owned(), json!({ "reviewer_ids": ids })))
        })
    }

    fn resolve<'a>(
        &'a self,
        _api: &'a dyn ServiceApi,
        at: &'a str,
        _url: &'a str,
        thread: &'a str,
        resolved: bool,
    ) -> Called<'a, ApiRequest> {
        let path = format!("{at}/discussions/{}", encode_component(thread));
        let request = putting(path, json!({ "resolved": resolved }));
        Box::pin(std::future::ready(Ok(request)))
    }

    /// A draft is one whose title says so.
    fn draft<'a>(
        &'a self,
        _api: &'a dyn ServiceApi,
        at: &'a str,
        change: &'a ChangeRequest,
    ) -> Called<'a, ApiRequest> {
        let title = if DRAFT.test(&change.title) {
            change.title.clone()
        } else {
            format!("Draft: {}", change.title)
        };
        let request = putting(at.to_owned(), json!({ "title": title }));
        Box::pin(std::future::ready(Ok(request)))
    }

    /// Its search across every merge request the account can see, paged by its own link or a full page.
    fn search<'a>(
        &'a self,
        api: &'a dyn ServiceApi,
        query: &'a str,
        page: u32,
        limit: u32,
    ) -> Option<Called<'a, Fields>> {
        Some(Box::pin(async move {
            let q = encode_component(query);
            let at = format!(
                "/merge_requests?scope=all&state=all&search={q}&per_page={limit}&page={page}&order_by=updated_at&sort=desc"
            );
            let result = api.request(&reading(at)).await?;
            let items: Vec<Fields> = answer_of(PRODUCT, &result.body)?;
            let full = Num::from(items.len()) == Num::from(limit);
            let next = (result.next.is_some() || full).then(|| page + 1);
            let items = items.into_iter().map(Value::Object);
            let answer = json!({ "items": items.collect::<Value>(), "next_page": next });
            Ok(Fields::fits(&answer).unwrap_or_default())
        }))
    }
}
