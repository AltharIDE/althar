//! How a pull request went, for its card on a task's Outputs (packages/runtime/src/read/queries/checksWent.ts): how many
//! pushes it took, and how many of them were fixes. Worked out from what Althar heard of it at each head and when its lead
//! was asked for changes, and said only while its checks pass on its head.
//!
//! A push is a head Althar saw. A fix is a push after a head that was sent back: its checks failed there and never passed,
//! a reviewer asked for changes there and didn't approve it after, or its lead was asked for changes while it stood.

use serde_json::{Value, json};

use crate::json::{parse, text_or_none};

/// What was heard of a pull request at one of its heads.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    sha: String,
    at: String,
    said: Said,
}

#[derive(Clone, Debug, PartialEq)]
enum Said {
    /// The head itself: pushed, or its checks running.
    Seen,
    /// Its checks finished: whether they passed, and whether one that counts failed, not only been cancelled.
    Checks {
        passed: bool,
        failed: bool,
    },
    Review {
        author: String,
        verdict: String,
    },
}

/// One observation of a pull request's link; none where it says nothing of its heads.
pub fn heard_of(kind: &str, payload: &str, at: &str) -> Option<Heard> {
    let kept = parse(payload);
    let own = |key| text_or_none(&kept, key).map(str::to_owned);
    let said = match kind {
        "pushed" | "checks_running" => Said::Seen,
        "checks" => {
            // One kept before failures were counted counts as failed.
            let failed = match kept.get("failed") {
                None => 1.0,
                Some(failed) => failed.as_f64()?,
            };
            match text_or_none(&kept, "outcome")? {
                outcome @ ("passed" | "failed") => {
                    let passed = outcome == "passed";
                    let failed = !passed && failed > 0.0;
                    Said::Checks { passed, failed }
                }
                _ => Said::Seen,
            }
        }
        "review" => {
            let (author, verdict) = (own("author")?, own("verdict")?);
            Said::Review { author, verdict }
        }
        _ => return None,
    };
    Some(Heard {
        sha: own("sha")?,
        at: at.to_owned(),
        said,
    })
}

/// Whether a review step's report sent the change back to its lead: changes asked, with findings, before any merge.
pub fn review_asked(content: &str) -> bool {
    let report = parse(content);
    let findings = report.get("findings").and_then(Value::as_array);
    text_or_none(&report, "verdict") == Some("changes_requested")
        && findings.is_some_and(|findings| !findings.is_empty())
        && !report.get("afterMerge").is_some_and(Value::is_object)
}

#[derive(Default)]
struct Head<'a> {
    sha: &'a str,
    /// When Althar first saw it.
    since: &'a str,
    failed: bool,
    passed: bool,
    /// Each reviewer's last word on it: whether they asked for changes.
    reviewers: Vec<(&'a str, bool)>,
    asked: bool,
}

/// How it went, from what was heard of it, in order, and when its lead was asked for changes, at `head`.
pub fn checks_went_of(heard: &[Heard], asked: &[String], head: Option<&str>) -> Option<Value> {
    let head = head?;
    let last = (heard.iter().rev()).find_map(|one| match one.said {
        Said::Checks { passed, .. } if one.sha == head => Some(passed),
        _ => None,
    });
    if last != Some(true) {
        return None;
    }
    let mut heads: Vec<Head<'_>> = Vec::new();
    for one in heard {
        let known = heads.iter().position(|head| head.sha == one.sha);
        let at = known.unwrap_or_else(|| {
            heads.push(Head {
                sha: &one.sha,
                since: &one.at,
                ..Head::default()
            });
            heads.len() - 1
        });
        let its = &mut heads[at];
        match &one.said {
            Said::Seen => {}
            Said::Checks { passed, failed } => {
                its.passed |= passed;
                its.failed |= failed;
            }
            // A comment alone asks nothing; an approval after an ask for changes answers it without a push.
            Said::Review { author, verdict } => {
                if ["approved", "changes_requested"].contains(&verdict.as_str()) {
                    its.reviewers.retain(|(of, _)| of != author);
                    let asks = verdict == "changes_requested";
                    its.reviewers.push((author, asks));
                }
            }
        }
    }
    // An ask goes to the head that stood when it was made: the first, made before Althar saw any.
    for at in asked {
        let stood = heads.iter().rposition(|one| one.since <= at.as_str());
        heads[stood.unwrap_or(0)].asked = true;
    }
    let sent_back = heads.iter().filter(|its| {
        let objected = its.reviewers.iter().any(|(_, asks)| *asks);
        its.sha != head && ((its.failed && !its.passed) || its.asked || objected)
    });
    Some(json!({ "pushes": heads.len(), "fixes": sent_back.count() }))
}
