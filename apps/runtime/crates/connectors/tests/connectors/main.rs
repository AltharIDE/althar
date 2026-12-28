//! The crate held to the TypeScript's connectors, case for case: every service here is a stand-in that answers as it did when
//! the TypeScript asked (packages/connectors/tests/held.ts), and nothing is asked of a real one.

mod adapters;
mod calls;
mod copies;
mod facts;
mod helpers;
mod http;
mod limits;
mod replay;
mod reviews;
mod service;
mod web;

use adapters::Made;
use althar_connectors::products::product_info;
use calls::Alone;
use facts::Facts;
use helpers::Helpers;
use http::Calls;
use replay::{Case, Input, Play, Stage, cases, held};
use reviews::Reviews;
use service::Service;

macro_rules! alone {
    ($($name:ident: $file:literal,)*) => {
        $(#[tokio::test(start_paused = true)]
        async fn $name() {
            let cases = cases(include_str!(concat!("../vectors/", $file, ".json")));
            held(&cases, |stage, _| Box::new(Alone(stage.clone()))).await;
        })*
    };
}

alone! {
    reads_links_and_remotes_as_the_typescript_does: "links",
    signs_in_as_the_typescript_does: "signIn",
    narrows_issues_as_the_typescript_does: "issueQuery",
    tells_servers_as_the_typescript_does: "servers",
    signs_a_request_as_the_typescript_does: "products",
}

#[tokio::test(start_paused = true)]
async fn calls_a_service_as_the_typescript_does() {
    let cases = cases(include_str!("../vectors/http.json"));
    held(&cases, |stage, case| -> Box<dyn Play> {
        if case.input.make == "http" {
            Box::new(Calls::new(stage, case))
        } else {
            Box::new(Alone(stage.clone()))
        }
    })
    .await;
}

/// What waits for the adapters: their capabilities, their hosts' own ways, and the trackers' tables of them.
const OWED: [&str; 4] = ["capabilitiesOf", "hostingOf", "findTable", "changeTable"];

#[tokio::test(start_paused = true)]
async fn says_of_each_product_what_the_typescript_does() {
    let mut cases = cases(include_str!("../vectors/productFacts.json"));
    cases.retain(|case| !OWED.contains(&case.input.make.as_str()));
    held(&cases, |_, _| Box::new(Facts)).await;
}

/// Whoever a case is of: a product's adapter, by the product's own name, or what an adapter works out by itself.
fn whoever(stage: &Stage, case: &Case) -> Box<dyn Play> {
    let Input { make, options, .. } = &case.input;
    if let Some(service) = Service::of(stage, make, options) {
        return service;
    }
    match product_info(make).and_then(|info| info.make) {
        Some(make) => Made::by(make, stage.options(options)),
        None => Box::new(Helpers(stage.clone())),
    }
}

macro_rules! adapters {
    ($($name:ident: $file:literal,)*) => {
        $(#[tokio::test(start_paused = true)]
        async fn $name() {
            held(&cases(include_str!(concat!("../vectors/", $file, ".json"))), whoever).await;
        })*
    };
}

adapters! {
    github_does_as_the_typescript_does: "github",
    github_answers_as_the_typescript_does: "githubAnswers",
    turns_jiras_text_as_the_typescript_does: "jiraText",
    discusses_an_issue_as_the_typescript_does: "issueDiscussion",
    checks_a_call_past_the_model_as_the_typescript_does: "api",
    github_says_what_a_merge_needs_as_the_typescript_does: "githubRules",
    gitlab_does_as_the_typescript_does: "gitlab",
    gitlab_answers_as_the_typescript_does: "gitlabAnswers",
    gitlab_says_what_a_merge_needs_as_the_typescript_does: "gitlabRules",
    linear_does_as_the_typescript_does: "linear",
    asks_for_linears_resources_as_the_typescript_does: "linearResources",
    trello_does_as_the_typescript_does: "trello",
    clickup_does_as_the_typescript_does: "clickup",
    the_bitbuckets_do_as_the_typescript_does: "bitbucket",
    bitbucket_cloud_answers_as_the_typescript_does: "bitbucketCloudAnswers",
    the_bitbuckets_say_what_a_merge_needs_as_the_typescript_does: "bitbucketRules",
}

#[tokio::test(start_paused = true)]
async fn posts_a_review_as_the_typescript_does() {
    let cases = cases(include_str!("../vectors/hostReviews.json"));
    held(&cases, |stage, case| Box::new(Reviews::new(stage, case))).await;
}

/// The product a call is of, where its name says one: `accessGitLab`, `hosting gitlab.page`.
fn product_of(call: &str) -> Option<&str> {
    match call {
        "accessBitbucketCloud" => return Some("bitbucket_cloud"),
        "accessBitbucketDataCenter" => return Some("bitbucket_dc"),
        "accessClickUp" => return Some("clickup"),
        "accessGitHub" => return Some("github"),
        "accessGitLab" => return Some("gitlab"),
        "accessJira" => return Some("jira_cloud"),
        "accessLinear" => return Some("linear"),
        "accessTrello" => return Some("trello"),
        _ => {}
    }
    let of = call.strip_prefix("hosting ");
    let of = of.or_else(|| call.strip_prefix("serviceApi "));
    let of = of.unwrap_or(call).split('.').next()?;
    product_info(of).map(|_| of)
}

/// The cases of a file many products share, of those whose adapters stand.
fn standing(file: &str) -> Vec<Case> {
    let stands = |call: &str| {
        let info = product_of(call).and_then(product_info);
        info.is_none_or(|info| info.make.is_some())
    };
    let mut cases = cases(file);
    cases.retain(|case| {
        let steps = &case.input.steps;
        stands(&case.input.make) && steps.iter().all(|step| stands(&step.call))
    });
    assert!(!cases.is_empty(), "no case is of an adapter that stands");
    cases
}

#[tokio::test(start_paused = true)]
async fn releases_as_the_typescript_does() {
    held(&standing(include_str!("../vectors/releases.json")), whoever).await;
}

#[tokio::test(start_paused = true)]
async fn checks_a_connection_as_the_typescript_does() {
    held(&standing(include_str!("../vectors/access.json")), whoever).await;
}

#[tokio::test(start_paused = true)]
async fn does_a_hosts_own_ways_as_the_typescript_does() {
    held(&standing(include_str!("../vectors/hosting.json")), whoever).await;
}

#[tokio::test(start_paused = true)]
async fn attaches_a_file_as_the_typescript_does() {
    held(
        &standing(include_str!("../vectors/issueAttachments.json")),
        whoever,
    )
    .await;
}
