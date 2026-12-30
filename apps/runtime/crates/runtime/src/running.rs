//! Where an agent may run in this runtime so far (`MayRun`): on a project's coordinator's thread, and on a task's own, where
//! its lead works. What follows from the turns of its reviewers and of its helpers is a later wave's, so nothing starts on
//! their threads and nothing is said to them: the TypeScript's runtime has them until then.

use althar_rt_read::Connection;
use althar_rt_sessions::sessions::ports::MayRun;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError, Reads};
use futures_util::future::BoxFuture;

/// Whether tasks' leads run here. Where they don't, a run waits for its place, and what is said on a pull request isn't heard:
/// both are left for a runtime whose leads run.
pub const LEADS_RUN: bool = true;

/// The coordinators, and the tasks' leads.
pub struct Leading(pub Reads);

impl MayRun for Leading {
    fn may_run<'a>(&'a self, thread_id: &'a str) -> BoxFuture<'a, Result<(), ActError>> {
        Box::pin(async move {
            let id = thread_id.to_owned();
            let kind = (self.0).run(Lane::Interactive, move |connection: &Connection| {
                let sql = "SELECT kind FROM threads WHERE id = ?1";
                let kind = first(connection, sql, [&id], |row| row.get::<_, String>(0))?;
                kind.ok_or_else(|| ReadError::not_found("thread", &id))
            });
            let kind = kind.await?;
            let leads = LEADS_RUN && kind == "task";
            if !leads && kind != "coordinator" {
                return Err(ActError::owed(
                    "the sessions of a task's reviewers and helpers",
                ));
            }
            Ok(())
        })
    }
}
