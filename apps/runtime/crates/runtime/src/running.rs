//! Where an agent may run (`MayRun`): on a thread of the record, whoever's it is, a project's coordinator's, a task's lead's, its
//! reviewers' or its helpers'.

use althar_rt_read::Connection;
use althar_rt_sessions::sessions::ports::MayRun;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError, Reads};
use futures_util::future::BoxFuture;

/// Whether tasks' leads run here. Where they don't, a run waits for its place, and what is said on a pull request isn't heard:
/// both are left for a runtime whose leads run.
pub const LEADS_RUN: bool = true;

/// Every thread there is.
pub struct Leading(pub Reads);

impl MayRun for Leading {
    fn may_run<'a>(&'a self, thread_id: &'a str) -> BoxFuture<'a, Result<(), ActError>> {
        Box::pin(async move {
            let id = thread_id.to_owned();
            let there = (self.0).run(Lane::Interactive, move |connection: &Connection| {
                let of = "SELECT id FROM threads WHERE id = ?1";
                let there = first(connection, of, [&id], |row| row.get::<_, String>(0))?;
                there.ok_or_else(|| ReadError::not_found("thread", &id))
            });
            there.await?;
            Ok(())
        })
    }
}
