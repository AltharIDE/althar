//! What Bitbucket Cloud does its own way as a code host: no ref kept for a pull request's head, which is its branch's, no head to
//! hold a merge to, and a pipeline run again whole; and its calls past the model, by REST. Its reviewers are people by their
//! UUIDs, which it replaces as a list.

use serde_json::{Value, json};

use super::{PRODUCT, escaped};
use crate::code_hosts::mentions::mentioned;
use crate::json::Num;
use crate::model::{
    Called, ChangeRequest, HostAllowance, HostCalls, HostWords, Hosting, Repository, answer_of,
    plain_page,
};
use crate::products::escapes::encode_component;
use crate::service_api::{ApiRequest, ServiceApi};
use crate::shape::shape;

/// What Bitbucket Cloud does its own way.
pub static BITBUCKET_CLOUD_HOSTING: Hosting = Hosting {
    service: "Bitbucket",
    cli: None,
    // At least 1,000 an hour.
    allowance: HostAllowance {
        hourly: 1_000,
        per_minute: false,
    },
    change_ref: |_| None,
    refs_kept: false,
    scm: false,
    page: plain_page,
    teams: false,
    branch_checks: true,
    own_verdicts: true,
    pictures: |_, _| false,
    themed_pictures: false,
    merges_at_head: false,
    auto_merges_at_head: false,
    reruns_whole: true,
    git_sign_in: None,
    // A user is mentioned by their nickname, as typed; one picked from Bitbucket's list is by an account id, which isn't read.
    mentions: mentioned,
    // None it knows: a bot that pushed to the pull request is one all the same.
    coding_agents: &[],
    says: HostWords {
        queue_button: "Add to merge queue",
        not_rerun: Some("only a Bitbucket pipeline runs again from Althar, and it isn’t one"),
        token_writes: None,
    },
    calls: &Calls,
};

shape! {
    struct Reviewer { uuid: String }
    struct Reviewed { reviewers: Vec<Reviewer> }
}

fn sending(method: &str, path: String, body: Value) -> ApiRequest {
    ApiRequest {
        method: Some(method.to_owned()),
        path: Some(path),
        body: Some(body),
        ..ApiRequest::default()
    }
}

/// Bitbucket Cloud's calls past the model.
struct Calls;

impl HostCalls for Calls {
    fn change(&self, repository: &Repository, number: Num) -> String {
        let repository = escaped(&repository.path);
        format!("/repositories/{repository}/pullrequests/{number}")
    }

    fn reviewers<'a>(
        &'a self,
        api: &'a dyn ServiceApi,
        at: &'a str,
        reviewers: &'a [String],
        _teams: &'a [String],
    ) -> Called<'a, ApiRequest> {
        Box::pin(async move {
            let read = ApiRequest {
                path: Some(at.to_owned()),
                ..ApiRequest::default()
            };
            let now = api.request(&read).await?;
            let current: Reviewed = answer_of(PRODUCT, &now.body)?;
            let mut all: Vec<&String> = Vec::new();
            let had = current.reviewers.iter().map(|one| &one.uuid);
            for uuid in had.chain(reviewers) {
                if !all.contains(&uuid) {
                    all.push(uuid);
                }
            }
            let all = all.iter().map(|uuid| json!({ "uuid": uuid }));
            let body = json!({ "reviewers": all.collect::<Value>() });
            Ok(sending("PUT", at.to_owned(), body))
        })
    }

    /// A comment, resolved by its own endpoint, and opened again by deleting what resolved it.
    fn resolve<'a>(
        &'a self,
        _api: &'a dyn ServiceApi,
        at: &'a str,
        _url: &'a str,
        thread: &'a str,
        resolved: bool,
    ) -> Called<'a, ApiRequest> {
        let method = if resolved { "POST" } else { "DELETE" };
        let path = format!("{at}/comments/{}/resolve", encode_component(thread));
        let request = sending(method, path, json!({}));
        Box::pin(std::future::ready(Ok(request)))
    }

    fn draft<'a>(
        &'a self,
        _api: &'a dyn ServiceApi,
        at: &'a str,
        _change: &'a ChangeRequest,
    ) -> Called<'a, ApiRequest> {
        let request = sending("PUT", at.to_owned(), json!({ "draft": true }));
        Box::pin(std::future::ready(Ok(request)))
    }
}
