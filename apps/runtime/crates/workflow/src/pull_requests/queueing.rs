//! The tools of the merge line, a lead's and the coordinator's alike (ADR-097; packages/runtime/src/coordinator/mergeLine.ts):
//! what they do is the line's ([`crate::line`]).

use althar_rt_place::code_hosts::read_checks::named_pull;
use althar_tools::registry::Handlers;

use super::tools::{Asked, PullRequestTools, Tools};

/// The tools done here, with what each answers.
pub fn handlers<A>(tools: &PullRequestTools) -> Handlers<A> {
    let [merges, leaves] = std::array::from_fn(|_| tools.clone());
    Handlers::default()
        .with("merge_pull_request", move |call| {
            merges
                .clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    tools.line.merge(&asked.access, &asked.given).await
                })
        })
        .with("leave_queue", move |call| {
            leaves
                .clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    let named = named_pull(&asked.given).unwrap_or_default();
                    let of = (asked.project(), asked.access.thread_id.as_str());
                    tools.line.leave(of, &named).await
                })
        })
}
