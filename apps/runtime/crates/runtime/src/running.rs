//! Where an agent may run in this runtime so far (`MayRun`): on a project's coordinator's thread, on a task's own, where its
//! lead works, on its review's and on its helpers'. What follows from the turns of a review after its merge is a later wave's,
//! so nothing starts on its thread and nothing is said to it: the TypeScript's runtime has it until then.

use althar_rt_read::Connection;
use althar_rt_sessions::sessions::ports::{MayRun, runs_here};
use althar_rt_store::{ActError, Lane, ReadError, Reads};
use futures_util::future::BoxFuture;

/// Whether tasks' leads run here. Where they don't, a run waits for its place, and what is said on a pull request isn't heard:
/// both are left for a runtime whose leads run.
pub const LEADS_RUN: bool = true;

/// The coordinators, and the tasks' leads, reviewers and helpers.
pub struct Leading(pub Reads);

impl MayRun for Leading {
    fn may_run<'a>(&'a self, thread_id: &'a str) -> BoxFuture<'a, Result<(), ActError>> {
        Box::pin(async move {
            let id = thread_id.to_owned();
            let here = (self.0).run(Lane::Interactive, move |connection: &Connection| {
                let here = runs_here(connection, &id)?;
                here.ok_or_else(|| ReadError::not_found("thread", &id))
            });
            if !here.await? {
                return Err(ActError::owed(
                    "the sessions of a task's review after a merge",
                ));
            }
            Ok(())
        })
    }
}
