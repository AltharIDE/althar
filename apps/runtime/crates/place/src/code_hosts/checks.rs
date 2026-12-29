//! How a commit's checks stand in all (`checksOf`, packages/runtime/src/connections/codeHosts/pullRequestWords.ts).

use althar_connectors::model::{Check, CheckState};
use serde::{Deserialize, Serialize};

/// How checks came out together.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    /// The commit has none.
    None,
    Running,
    Passed,
    Failed,
}

/// One check, as a snapshot keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed {
    pub name: String,
    pub state: CheckState,
    pub summary: Option<String>,
}

/// A commit's checks, summed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChecksSum {
    pub sha: String,
    pub outcome: Outcome,
    pub passed: usize,
    pub failed: usize,
    pub running: usize,
    pub total: usize,
    /// Those that failed, by name.
    pub failing: Vec<String>,
    /// Each; none in a sum kept before they were.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list: Option<Vec<Listed>>,
}

/// The checks on the commit `sha`, summed: failed where one failed or was cancelled, once none is still to end.
pub fn checks_of(sha: &str, checks: &[Check]) -> ChecksSum {
    let count = |states: &[CheckState]| {
        let there = checks.iter().filter(|check| states.contains(&check.state));
        there.count()
    };
    let failing: Vec<String> = (checks.iter())
        .filter(|check| check.state == CheckState::Failed)
        .map(|check| check.name.clone())
        .collect();
    let running = count(&[CheckState::Queued, CheckState::Running]);
    let outcome = if checks.is_empty() {
        Outcome::None
    } else if running > 0 {
        Outcome::Running
    } else if count(&[CheckState::Failed, CheckState::Cancelled]) > 0 {
        Outcome::Failed
    } else {
        Outcome::Passed
    };
    let listed = checks.iter().map(|check| Listed {
        name: check.name.clone(),
        state: check.state,
        summary: check.summary.clone(),
    });
    ChecksSum {
        sha: sha.to_owned(),
        outcome,
        passed: count(&[CheckState::Passed]),
        failed: failing.len(),
        running,
        total: checks.len(),
        failing,
        list: Some(listed.collect()),
    }
}
