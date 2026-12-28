//! The crate held to the TypeScript's connectors, case for case: every service here is a stand-in that answers as it did when
//! the TypeScript asked (packages/connectors/tests/held.ts), and nothing is asked of a real one.

mod adapters;
mod calls;
mod facts;
mod helpers;
mod http;
mod limits;
mod replay;
mod web;

use adapters::Made;
use althar_connectors::products::product_info;
use calls::Alone;
use facts::Facts;
use helpers::Helpers;
use http::Calls;
use replay::{Case, Play, Stage, cases, held};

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
    match product_info(&case.input.make).and_then(|info| info.make) {
        Some(make) => Made::by(make, stage.options(&case.input.options)),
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
            .trim_start_matches("hosting ");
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
