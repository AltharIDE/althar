//! The release tools, a lead's and the coordinator's alike (`releaseTools`, packages/runtime/src/workflow/pullRequests/
//! coordinatorReleases.ts). What each is, its words and its input, is the catalog's (`althar_tools::catalog`).

use althar_tools::registry::Handlers;

use super::super::tools::{Asked, PullRequestTools, Tools};

/// Those that go in any turn.
pub fn handlers<A>(tools: &PullRequestTools) -> Handlers<A> {
    let [reads, steps, reruns] = std::array::from_fn(|_| tools.clone());
    Handlers::default()
        .with("read_release", move |call| {
            reads
                .clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    let of = (
                        asked.text("tag").unwrap_or_default(),
                        asked.text("repository"),
                    );
                    tools.projects.read_release(asked.project(), of).await
                })
        })
        .with("read_release_steps", move |call| {
            steps
                .clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    let named = asked.text("repository");
                    tools
                        .projects
                        .read_release_steps(asked.project(), named, &tools.worktree_root)
                        .await
                })
        })
        .with("rerun_failed_jobs", move |call| {
            reruns
                .clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    let of = (
                        asked.text("tag").unwrap_or_default(),
                        asked.text("repository"),
                        asked.text("workflow"),
                    );
                    tools.projects.rerun_failed_jobs(asked.project(), of).await
                })
        })
}
