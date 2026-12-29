//! A small change, as its plan says it, and the short words of its card (packages/runtime/src/workflow/reviews/
//! smallChange.ts): one step on a lighter model, started without the plan's countdown.

use serde_json::{Value, json};

use crate::json::{is_true, parse, text};

/// A task's plan, where it says the task is a small change.
#[derive(Clone, Debug, PartialEq)]
pub struct SmallChange {
    pub implement: Value,
    pub review: Option<Value>,
    /// Its review reads once it merged, as an older explicit configuration said.
    pub after_merge: bool,
}

/// Whether a plan's parameters say its task is a small change.
pub fn small_change_of(parameters: Option<&str>) -> Option<SmallChange> {
    let kept = parse(parameters?);
    let after_merge = is_true(&kept, "reviewAfterMerge");
    // An older after-merge configuration keeps its card; a size said since carries no timing of its own.
    let is_small =
        is_true(&kept, "smallChange") || (kept.get("smallChange").is_none() && after_merge);
    let steps = kept.get("steps").and_then(Value::as_array)?;
    if !is_small {
        return None;
    }
    let named = |key| steps.iter().filter(move |step| text(step, "key") == key);
    Some(SmallChange {
        implement: named("implement")
            .find(|step| !is_true(step, "skipped"))?
            .clone(),
        review: named("review").next().cloned(),
        after_merge,
    })
}

/// Its card's short lines: no countdown, and when its review reads.
pub fn small_change_skips(
    review: Option<&Value>,
    holds: &str,
    after_merge: bool,
) -> Vec<&'static str> {
    let mut lines = vec![if after_merge {
        "no plan"
    } else {
        "no countdown"
    }];
    lines.extend(review.map(|review| match holds {
        "none" if after_merge => "no review",
        "all" if after_merge => "reviewed after it merges",
        _ if after_merge => "reviewed after it merges, major findings only",
        _ if is_true(review, "skipped") => "no review",
        _ => "reviewed before it ships",
    }));
    lines
}

/// What a change is known to be the size of: its files where they were read, else its pull request's numbers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Size {
    pub files: Vec<String>,
    pub additions: Option<f64>,
    pub deletions: Option<f64>,
    pub changed_files: Option<f64>,
}

/// What a change is, in a line, from its size: "1 line in RunMenu.tsx", "3 files".
pub fn changed_words(size: &Size) -> String {
    let one =
        |count: f64, what: &str| format!("{count} {what}{}", if count == 1.0 { "" } else { "s" });
    let lines = (size.additions).map(|added| added + size.deletions.unwrap_or(0.0));
    if let [file] = size.files.as_slice() {
        let lines = lines.map_or_else(|| "A file".to_owned(), |lines| one(lines, "line"));
        return format!("{lines} in {file}");
    }
    let count = match size.files.len() {
        0 => size.changed_files,
        several => Some(several as f64),
    };
    match (count, lines) {
        (Some(count), _) if count > 1.0 => one(count, "file"),
        (_, Some(lines)) if lines > 0.0 => one(lines, "line"),
        _ => "the code".to_owned(),
    }
}

/// How its review before Ship last went, as its attempt has it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pass {
    pub state: String,
    pub ended_at: Option<String>,
    pub verdict: Option<String>,
    /// The person skipped it.
    pub skipped: bool,
    pub findings: i64,
}

/// The step its card says of that review: one skipped or stopped isn't a review done.
pub fn before_ship_step(pass: Option<&Pass>) -> Value {
    let state = pass.map_or("", |pass| pass.state.as_str());
    let done = pass.is_some_and(|pass| state == "succeeded" && pass.verdict.is_some());
    let what = match (pass, state) {
        _ if done => "Reviewed before Ship",
        (None, _) => "Review before Ship",
        (_, "admitted" | "running") => "Reviewing before Ship",
        (_, "held") => "Review waiting",
        (_, "waiting_attention") => "Review needs attention",
        (_, "failed") => "Review failed",
        (Some(pass), "cancelled") if pass.skipped => "Review skipped",
        (_, "succeeded") => "Review ended",
        _ => "Review stopped",
    };
    let at = pass.and_then(|pass| pass.ended_at.as_deref());
    json!({ "key": "review", "what": what, "at": at, "done": done })
}
