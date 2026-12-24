//! The links in what the person said, where they pasted them (`renderer/shared/shared.test.ts`, "links").

use althar_contract::Unfurl;
use althar_window::shared::thread::pasted::{Pasted, key_of, pasted_in};
use serde_json::json;

fn issue() -> Unfurl {
    serde_json::from_value(json!({
        "kind": "issue", "product": "linear", "key": "KES-231", "title": "Charge once",
        "url": "https://linear.app/m/issue/KES-231/charge-once",
        "pasted": "https://linear.app/m/issue/KES-231",
        "status": { "category": "started", "name": "In Progress" }, "priority": null, "container": null,
    }))
    .unwrap()
}

/// Unfurled before the runtime kept what was pasted: known by its own address.
fn pull() -> Unfurl {
    serde_json::from_value(json!({
        "kind": "change", "product": "github", "key": "PR #1206", "title": "Rate-limit charges",
        "url": "https://github.com/m/a/pull/1206", "state": "merged", "repository": "m/a",
    }))
    .unwrap()
}

#[test]
fn are_found_where_they_were_pasted_without_the_punctuation_after_them() {
    let links = [issue(), pull()];
    let said = "Do https://linear.app/m/issue/KES-231, like https://github.com/m/a/pull/1206.";
    assert_eq!(
        pasted_in(said, &links),
        [
            Pasted::Words("Do "),
            Pasted::Link(&links[0]),
            Pasted::Words(", like "),
            Pasted::Link(&links[1]),
            Pasted::Words("."),
        ]
    );
    assert_eq!(
        pasted_in("https://github.com/m/a/pull/1206", &links),
        [Pasted::Link(&links[1])]
    );
}

#[test]
fn are_found_each_time_they_were_pasted() {
    let links = [issue()];
    let said = "https://linear.app/m/issue/KES-231 again https://linear.app/m/issue/KES-231";
    let link = Pasted::Link(&links[0]);
    assert_eq!(
        pasted_in(said, &links),
        [link, Pasted::Words(" again "), link]
    );
}

#[test]
fn leave_an_address_that_did_not_unfurl_as_it_was_written_even_one_that_starts_like_one_that_did() {
    let said = "Not https://linear.app/m/issue/KES-2310 or https://example.com/x, nor this.";
    assert_eq!(pasted_in(said, &[issue()]), [Pasted::Words(said)]);
    assert_eq!(
        pasted_in("Nothing linked", &[]),
        [Pasted::Words("Nothing linked")]
    );
}

#[test]
fn read_as_their_key_a_pull_requests_as_its_number() {
    assert_eq!(key_of(&issue()), "KES-231");
    assert_eq!(key_of(&pull()), "#1206");
}
