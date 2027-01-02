//! What an agent reads of its project's tasks (packages/runtime/src/coordinator/coordinator.ts): `list_tasks`,
//! `find_tasks` and `read_task`. A lead or a reviewer is told more of each than the coordinator is: which is its own, where
//! each works, and what an open one changes now.

mod listing;
mod pull_request_words;
mod pull_requests;
mod read_one;
mod waits;

#[cfg(test)]
mod vectors;

use althar_rt_sessions::briefs::news::ModelNames;
use althar_rt_store::ActError;
use futures_util::future::BoxFuture;

use self::pull_request_words::PullRequests;

pub(super) use listing::{find_tasks, list_tasks};
pub(super) use read_one::read_task;

/// What the agents and the models each offers are called, as the runtime the tools are served in knows it.
pub trait Named: Send + Sync {
    /// An agent, by its id where there is none such.
    fn agent(&self, id: &str) -> String;

    /// The agents by name and the models each offers.
    fn models(&self) -> BoxFuture<'_, Result<ModelNames, ActError>>;
}

/// How a draft that has no plan reads: the coordinator calls propose_plan, or says it didn't plan.
const NO_PLAN_YET: &str = "drafted, no plan yet (call propose_plan)";

/// What of a task says where it stands.
struct Stands<'a> {
    state: &'a str,
    /// How its latest run stands.
    run: Option<&'a str>,
    /// A plan of it is proposed or accepted.
    planned: bool,
}

/// A task's pull requests as it is told of: a done one was settled as merged, so no repository of it is left out.
fn as_settled(state: &str, seen: Option<PullRequests>) -> Option<PullRequests> {
    seen.map(|seen| PullRequests {
        unmerged: if state == "done" { 0 } else { seen.unmerged },
        ..seen
    })
}

/// Where a task stands, in a word or two, as list_tasks says it: planned, ready, finished once its pull requests merged
/// (ADR-034), or its state. `found` is its pull requests, as settled.
fn standing_of(task: &Stands<'_>, found: Option<&PullRequests>) -> String {
    let done = task.state == "done" && found.is_none_or(|found| found.unshipped == 0);
    // Whose pull requests are all merged (or closed, as far as Althar can tell) is finished, whatever its last run said; not
    // one with commits after them in none yet (ADR-034).
    let merged = found.is_some_and(|found| match task.state {
        _ if done => found.has_merged(),
        "open" | "done" => found.is_finished(),
        _ => false,
    });
    match task.state {
        // Only a draft with a plan is planned: a bare one is no plan, whatever its countdown might say.
        "draft" if task.planned => "planned",
        "draft" => NO_PLAN_YET,
        _ if merged => "finished, merged",
        _ if done => "finished",
        _ if task.run == Some("succeeded") => "ready",
        state => state,
    }
    .to_owned()
}

/// A sentence's first letter as a capital.
fn upper(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().map(|first| first.to_uppercase().to_string());
    first.unwrap_or_default() + letters.as_str()
}
