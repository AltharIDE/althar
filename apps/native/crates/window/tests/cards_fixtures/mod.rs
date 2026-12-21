//! What the cards' tests share: the cards the runtime puts in a thread (the renderer's `tests/fixtures.ts`' `items.draft`
//! and `items.changes`), and a log of what a card's presses went to.
#![allow(dead_code)]

use std::cell::RefCell;

use althar_contract::{IssueChangesCard, IssueDraftCard};
use serde_json::{Value, json};

/// What the presses went to, in order.
#[derive(Default)]
pub struct Pressed(pub RefCell<Vec<String>>);

impl Pressed {
    pub fn note(&self, line: String) {
        self.0.borrow_mut().push(line);
    }

    pub fn lines(&self) -> Vec<String> {
        self.0.borrow().clone()
    }
}

fn over(mut base: Value, with: Value) -> Value {
    for (key, value) in with.as_object().unwrap() {
        base[key] = value.clone();
    }
    base
}

/// A draft the coordinator made, waiting on the person.
pub fn draft(with: Value) -> IssueDraftCard {
    serde_json::from_value(over(
        json!({
            "draftId": "idr_1", "product": "linear", "tracker": "Linear", "container": "Kestrel",
            "title": "Refunds skip the rate limiter", "body": "Charges go through it; **refunds** don’t.",
            "labels": ["payments"], "priority": null, "state": "pending", "error": null, "issue": null,
        }),
        with,
    ))
    .expect("a draft the wire has")
}

/// Changes the coordinator proposed to two issues on Linear, waiting on the person.
pub fn changes(with: Value) -> IssueChangesCard {
    serde_json::from_value(over(
        json!({
            "changesId": "ich_1", "note": null, "state": "pending", "error": null, "direct": false,
            "issues": [
                {
                    "product": "linear", "tracker": "Linear", "key": "DEV-67", "url": "https://linear.app/m/issue/DEV-67",
                    "title": "Refunds skip the rate limiter", "changes": [{ "field": "status", "to": "Done" }],
                    "applied": null, "error": null,
                },
                {
                    "product": "linear", "tracker": "Linear", "key": "DEV-142", "url": "https://linear.app/m/issue/DEV-142",
                    "title": "Nightly export is slow", "changes": [{ "field": "priority", "to": "Low" }],
                    "applied": null, "error": null,
                },
            ],
        }),
        with,
    ))
    .expect("changes the wire has")
}
