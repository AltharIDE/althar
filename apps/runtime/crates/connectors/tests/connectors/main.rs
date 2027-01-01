//! The crate held to the TypeScript's connectors, case for case: every service here is a stand-in that answers as it did when
//! the TypeScript asked (packages/connectors/tests/held.ts), and nothing is asked of a real one.

mod adapters;
mod calls;
mod contract;
mod copies;
mod facts;
mod fakes;
mod helpers;
mod http;
mod limits;
mod replay;
mod reviews;
mod service;
mod tokens;
mod web;

use adapters::Made;
use althar_connectors::products::product_info;
use calls::Alone;
use facts::Facts;
use fakes::Fake;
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

#[tokio::test(start_paused = true)]
async fn says_of_each_product_what_the_typescript_does() {
    let cases = cases(include_str!("../vectors/productFacts.json"));
    held(&cases, |stage, _| Box::new(Facts(stage.clone()))).await;
}

/// Whoever a case is of: a product's adapter, by the product's own name, or what an adapter works out by itself.
fn whoever(stage: &Stage, case: &Case) -> Box<dyn Play> {
    let Input { make, options, .. } = &case.input;
    if let Some(service) = Service::of(stage, make, options) {
        return service;
    }
    if make == "fake" {
        return Fake::of(options);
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
    jira_does_as_the_typescript_does: "jira",
    the_bitbuckets_do_as_the_typescript_does: "bitbucket",
    bitbucket_cloud_answers_as_the_typescript_does: "bitbucketCloudAnswers",
    the_bitbuckets_say_what_a_merge_needs_as_the_typescript_does: "bitbucketRules",
    releases_as_the_typescript_does: "releases",
    says_what_was_done_and_not_read_as_the_typescript_does: "onceDone",
    checks_a_connection_as_the_typescript_does: "access",
    does_a_hosts_own_ways_as_the_typescript_does: "hosting",
    attaches_a_file_as_the_typescript_does: "issueAttachments",
    every_adapter_passes_what_the_typescripts_do: "contract.adapters",
    the_fake_passes_what_the_typescripts_does: "contract.fake",
    the_fake_has_pull_requests_as_the_typescripts_does: "fakeChanges",
    the_fake_has_checks_as_the_typescripts_does: "fakeChecks",
    the_fake_has_issues_as_the_typescripts_does: "fakeIssues",
    the_fake_finds_issues_as_the_typescripts_does: "fakeFind",
    the_fake_lists_as_the_typescripts_does: "fakeListing",
    the_fake_releases_as_the_typescripts_does: "fakeReleases",
    the_fake_brings_a_branch_up_to_date_as_the_typescripts_does: "branchUpdate",
}

#[tokio::test(start_paused = true)]
async fn posts_a_review_as_the_typescript_does() {
    let cases = cases(include_str!("../vectors/hostReviews.json"));
    held(&cases, |stage, case| Box::new(Reviews::new(stage, case))).await;
}
