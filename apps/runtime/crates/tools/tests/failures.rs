//! How a tool's failure is worded for its agent, held to the TypeScript's
//! (packages/runtime/tests/agents/tools/toolVectors.test.ts): the words themselves for a kind of error are the runtime's,
//! given with it.

#[path = "support/mod.rs"]
mod support;

use althar_rules::json::Json;
use althar_tools::catalog::Catalog;
use althar_tools::failure::{Failure, Fault};

#[test]
fn each_failure_is_worded_as_the_typescript_words_it() {
    let catalog = Catalog::althar().unwrap();
    let vectors = support::vectors("failures.json");
    assert!(vectors.len() > 300);
    for vector in vectors {
        let field = |name| (vector.input.field(name).and_then(Json::text)).map(str::to_owned);
        let failure = Failure::Failed(Fault {
            kind: "Error".to_owned(),
            words: field("words"),
            message: field("message"),
            answered: false,
        });
        let tool = catalog.tool(&field("tool").unwrap()).unwrap();
        assert_eq!(
            Some(failure.told(tool).as_str()),
            vector.output.text(),
            "{}",
            vector.name
        );
    }
}
