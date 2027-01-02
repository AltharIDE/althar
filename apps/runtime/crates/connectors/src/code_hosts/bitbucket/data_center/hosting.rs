//! What Bitbucket Data Center does its own way as a code host: a pull request's head kept at `refs/pull-requests/<n>/from`, `scm/`
//! before a repository's path in its HTTPS addresses, its pages a project's or a person's, and auto-merge that takes no
//! version; and its calls past the model, by REST, each write carrying the version it read. Its reviewers are people by their
//! names, which it replaces as a list.

use serde_json::{Value, json};

use super::{PRODUCT, key_of, place_of, slug_of};
use crate::code_hosts::mentions::{mentioned, mentioned_quoted};
use crate::errors::ConnectorFailed;
use crate::json::Num;
use crate::model::{
    Called, ChangeRequest, HostAllowance, HostCalls, HostWords, Hosting, Repository,
    RepositoryPage, answer_of,
};
use crate::products::escapes::encode_component;
use crate::service_api::{ApiRequest, ServiceApi};
use crate::shape::shape;

/// What Bitbucket Data Center does its own way.
pub static BITBUCKET_DC_HOSTING: Hosting = Hosting {
    service: "Bitbucket",
    cli: None,
    // Its administrator's, taken as Bitbucket Cloud's.
    allowance: HostAllowance {
        hourly: 1_000,
        per_minute: false,
    },
    change_ref: |number| Some(format!("refs/pull-requests/{number}/from")),
    refs_kept: false,
    scm: true,
    page: page_of,
    teams: false,
    branch_checks: true,
    own_verdicts: true,
    pictures: |_, _| false,
    themed_pictures: false,
    merges_at_head: true,
    auto_merges_at_head: false,
    reruns_whole: false,
    git_sign_in: None,
    // A user is mentioned by their name, quoted where it has more than a handle's letters: `@jane` or `@"jane.doe"`.
    mentions: |body, login| mentioned(body, login) || mentioned_quoted(body, login),
    // None it knows: a bot that pushed to the pull request is one all the same.
    coding_agents: &[],
    says: HostWords {
        queue_button: "Add to merge queue",
        not_rerun: None,
        token_writes: None,
    },
    calls: &Calls,
};

/// A repository's page: a project's, or a person's own.
fn page_of(base: &str, path: &[String]) -> RepositoryPage {
    let scm = path
        .first()
        .is_some_and(|first| first.to_lowercase() == "scm");
    let mut path = path.iter().skip(usize::from(scm)).cloned();
    let (key, slug) = (
        path.next().unwrap_or_default(),
        path.next().unwrap_or_default(),
    );
    let url = match key.strip_prefix('~') {
        Some(person) => format!("{base}/users/{person}/repos/{slug}"),
        None => format!("{base}/projects/{}/repos/{slug}", key.to_uppercase()),
    };
    RepositoryPage {
        path: vec![key, slug],
        url,
    }
}

shape! {
    struct Named { name: String }
    struct Reviewer { user: Named }
    struct Reviewed { version: Num, reviewers: Vec<Reviewer> }
    struct Version { version: Num }
}

fn putting(path: String, body: Value) -> ApiRequest {
    ApiRequest {
        method: Some("PUT".to_owned()),
        path: Some(path),
        body: Some(body),
        ..ApiRequest::default()
    }
}

/// What is at a path now.
async fn now_at(api: &dyn ServiceApi, path: &str) -> Result<Value, ConnectorFailed> {
    let read = ApiRequest {
        path: Some(path.to_owned()),
        ..ApiRequest::default()
    };
    Ok(api.request(&read).await?.body)
}

/// Bitbucket Data Center's calls past the model.
struct Calls;

impl HostCalls for Calls {
    fn change(&self, repository: &Repository, number: Num) -> String {
        let place = place_of(key_of(repository), slug_of(repository));
        format!("{place}/pull-requests/{number}")
    }

    fn reviewers<'a>(
        &'a self,
        api: &'a dyn ServiceApi,
        at: &'a str,
        reviewers: &'a [String],
        _teams: &'a [String],
    ) -> Called<'a, ApiRequest> {
        Box::pin(async move {
            let current: Reviewed = answer_of(PRODUCT, &now_at(api, at).await?)?;
            let mut all: Vec<&String> = Vec::new();
            let had = current.reviewers.iter().map(|one| &one.user.name);
            for name in had.chain(reviewers) {
                if !all.contains(&name) {
                    all.push(name);
                }
            }
            let all = all.iter().map(|name| json!({ "user": { "name": name } }));
            let body = json!({
                "version": current.version,
                "reviewers": all.collect::<Value>(),
            });
            Ok(putting(at.to_owned(), body))
        })
    }

    /// A comment's state, at the version it was read.
    fn resolve<'a>(
        &'a self,
        api: &'a dyn ServiceApi,
        at: &'a str,
        _url: &'a str,
        thread: &'a str,
        resolved: bool,
    ) -> Called<'a, ApiRequest> {
        Box::pin(async move {
            let path = format!("{at}/comments/{}", encode_component(thread));
            let Version { version } = answer_of(PRODUCT, &now_at(api, &path).await?)?;
            let state = if resolved { "RESOLVED" } else { "OPEN" };
            Ok(putting(path, json!({ "version": version, "state": state })))
        })
    }

    fn draft<'a>(
        &'a self,
        api: &'a dyn ServiceApi,
        at: &'a str,
        _change: &'a ChangeRequest,
    ) -> Called<'a, ApiRequest> {
        Box::pin(async move {
            let Version { version } = answer_of(PRODUCT, &now_at(api, at).await?)?;
            let body = json!({ "version": version, "draft": true });
            Ok(putting(at.to_owned(), body))
        })
    }
}
