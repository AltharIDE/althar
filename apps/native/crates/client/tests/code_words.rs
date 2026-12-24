//! Every code a workspace refuses with, by every reason, is said as the contract's `codeWords` says it: `refusals.json`
//! is what that says (`scripts/refusals.ts`).

use althar_client::code_words;
use althar_contract::ErrorCode;
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
struct Case {
    code: Value,
    says: Option<String>,
}

#[test]
fn says_every_refusal_as_the_window_does() {
    let cases: Vec<Case> = serde_json::from_str(include_str!("refusals.json")).expect("the cases");
    let wrong: Vec<String> = (cases.iter())
        .filter_map(|case| {
            let code: ErrorCode = serde_json::from_value(case.code.clone()).expect("a code");
            let said = code_words(&code);
            (said != case.says)
                .then(|| format!("{}\n  is  {:?}\n  not {said:?}", case.code, case.says))
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "{} of {}:\n{}",
        wrong.len(),
        cases.len(),
        wrong.join("\n")
    );
}
