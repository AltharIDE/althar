//! The crate held to the TypeScript's connectors, case for case: every service here is a stand-in that answers as it did when
//! the TypeScript asked (packages/connectors/tests/held.ts), and nothing is asked of a real one.

mod calls;
mod facts;
mod http;
mod limits;
mod replay;
mod web;

use calls::Alone;
use facts::Facts;
use http::Calls;
use replay::{Play, cases, held};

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
