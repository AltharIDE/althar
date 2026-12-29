//! Where an agent may run in this runtime so far (`MayRun`): on a project's coordinator's thread, whose turns nothing waits on
//! that isn't here. What follows from the turns of a task's lead, of its reviewers and of its helpers is its runs' and its
//! reviews', a later wave's, so nothing starts on their threads and nothing is said to them: the TypeScript's runtime has
//! them until then.

use althar_rt_read::Connection;
use althar_rt_sessions::sessions::ports::MayRun;
use althar_rt_sessions::stalls::Steps;
use althar_rt_sessions::stalls::watch::GiveUp;
use althar_rt_store::live::LiveEvent;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError, Reads};
use futures_util::future::BoxFuture;

/// Whether tasks' leads run here. Until they do, what is said on a pull request isn't heard: it is left for a runtime whose
/// leads can be told it.
pub const LEADS_RUN: bool = false;

/// The steps of the runs' this runtime has: none, as no run goes on here yet. A thread that stalls is said to in its own words.
pub struct NoSteps;

impl Steps for NoSteps {
    fn needs_person<'a>(&'a self, _: &'a GiveUp) -> BoxFuture<'a, bool> {
        Box::pin(async { false })
    }

    fn heard<'a>(&'a self, _: &'a LiveEvent) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }
}

/// The coordinators.
pub struct Coordinators(pub Reads);

impl MayRun for Coordinators {
    fn may_run<'a>(&'a self, thread_id: &'a str) -> BoxFuture<'a, Result<(), ActError>> {
        Box::pin(async move {
            let id = thread_id.to_owned();
            let read = (self.0).run(Lane::Interactive, move |connection: &Connection| {
                let sql = "SELECT kind FROM threads WHERE id = ?1";
                let kind = first(connection, sql, [&id], |row| row.get::<_, String>(0))?;
                kind.ok_or_else(|| ReadError::not_found("thread", &id))
            });
            if read.await? != "coordinator" {
                return Err(ActError::owed("the sessions of a task's agents"));
            }
            Ok(())
        })
    }
}
