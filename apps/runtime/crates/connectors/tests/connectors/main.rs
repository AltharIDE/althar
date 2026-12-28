//! The crate held to the TypeScript's connectors, case for case: every service here is a stand-in that answers as it did when
//! the TypeScript asked (packages/connectors/tests/held.ts), and nothing is asked of a real one.

mod adapters;
mod calls;
mod facts;
mod helpers;
mod http;
mod limits;
mod replay;
mod service;
mod web;

use adapters::Made;
use althar_connectors::products::product_info;
use calls::Alone;
use facts::Facts;
use helpers::Helpers;
use http::Calls;
use replay::{Case, Input, Play, Stage, cases, held};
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
}

/// The products whose adapters stand: the cases of the others wait for theirs.
const STANDS: [&str; 1] = ["github"];

/// The cases of a file many products share, of those whose adapters stand.
fn standing(file: &str) -> Vec<Case> {
    let mut cases = cases(file);
    cases.retain(|case| {
        let of = case.input.make.to_lowercase();
        let of = of
            .trim_start_matches("access")
            .trim_start_matches("hosting ")
            .trim_start_matches("serviceapi ");
        STANDS
            .iter()
            .any(|product| of.split('.').next() == Some(*product))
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
