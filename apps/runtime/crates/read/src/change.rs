//! A pull request as Althar last saw it (`changeOf`, packages/runtime/src/connections/codeHosts/changeSnapshot.ts): its
//! external link's snapshot, in the contract's shape.

use althar_wire::generated::ChecksSummaryListItem;
use serde_json::{Map, Value, json};

use crate::json::{decoded, is_true, text, text_or_null};
use crate::merge_needs::{needs_of, rules_of};

/// The product a code host or tracker is (`productInfo`, packages/connectors), by a snapshot's word for it.
pub const PRODUCTS: [&str; 9] = [
    "github",
    "gitlab",
    "bitbucket_cloud",
    "bitbucket_dc",
    "linear",
    "jira_cloud",
    "jira_dc",
    "trello",
    "clickup",
];

/// A key's number, or null (`number`).
pub fn number(value: &Value, key: &str) -> Value {
    value
        .get(key)
        .filter(|found| found.is_number())
        .cloned()
        .unwrap_or(Value::Null)
}

fn count(value: &Value, key: &str) -> Value {
    match number(value, key) {
        Value::Null => json!(0),
        found => found,
    }
}

/// `changeOf`, as JSON of the contract's `ChangeSummary`; none where it isn't one.
pub fn change_of(value: &Value, product: &str, listening: bool) -> Option<Map<String, Value>> {
    let state = text(value, "state");
    let n = number(value, "number");
    if n.is_null() || !PRODUCTS.contains(&product) || !["open", "merged", "closed"].contains(&state)
    {
        return None;
    }
    let null = Value::Null;
    let words = value.get("words").unwrap_or(&null);
    let word = |key, or: &str| text_or_null(words, key).unwrap_or_else(|| or.to_owned());
    let texts = |value: Option<&Value>| -> Vec<String> {
        let list = value.and_then(Value::as_array);
        list.into_iter()
            .flatten()
            .filter_map(|one| one.as_str().map(ToOwned::to_owned))
            .collect()
    };
    let checks = value.get("checks").filter(|checks| !checks.is_null());
    let checks = checks.map(|checks| {
        let outcome = text(checks, "outcome");
        let list = checks.get("list").cloned().unwrap_or_else(|| json!([]));
        let runs = list.as_array().map(Vec::as_slice);
        let reads = runs.is_some_and(|runs| {
            runs.iter().all(|run| decoded::<ChecksSummaryListItem>(Some(run)).is_some())
        });
        json!({
            "outcome": if ["running", "passed", "failed"].contains(&outcome) { outcome } else { "none" },
            "passed": count(checks, "passed"),
            "failed": count(checks, "failed"),
            "running": count(checks, "running"),
            "total": count(checks, "total"),
            "failing": texts(checks.get("failing")),
            "list": if reads { list } else { json!([]) },
        })
    });
    let mut change = json!({
        "product": product,
        "number": n,
        "title": text(value, "title"),
        "url": text(value, "url"),
        "state": state,
        "draft": is_true(value, "draft"),
        "noun": word("noun", "pull request"),
        "short": word("short", "PR"),
        "prefix": word("prefix", "#"),
        "repository": texts(value.get("repository")).join("/"),
        "slug": null,
        "additions": number(value, "additions"),
        "deletions": number(value, "deletions"),
        "changedFiles": number(value, "changedFiles"),
        "checks": checks,
        "target": text_or_null(value, "target"),
        "conflicts": value.get("conflicts").filter(|conflicts| conflicts.is_boolean()),
        "queued": is_true(value, "queued").then_some(true),
        "head": text_or_null(value, "headSha"),
        "listening": listening,
        "localHead": null,
        "maintainerEdit": is_true(value, "maintainerEdit").then_some(true),
        "unpushed": 0,
        "diverged": null,
    });
    let said = change.as_object_mut()?;
    // Those its host, or Althar, said nothing of aren't on it.
    for key in ["target", "conflicts", "queued", "maintainerEdit"] {
        if said.get(key).is_some_and(Value::is_null) {
            said.shift_remove(key);
        }
    }
    let mut said = std::mem::take(said);
    // What merging it needs, as its host last said, with what Althar knows of it; what is left to push is counted later.
    if state == "open"
        && let Some(rules) = rules_of(value.get("rules"))
    {
        let needs = needs_of(&said, &rules);
        said.insert("needs".to_owned(), needs.into());
        if let Some(can) = rules.can_bypass_queue {
            said.insert("canBypassQueue".to_owned(), can.into());
        }
    }
    Some(said)
}
