//! What the person's work runs on this computer, as the layers above this one start it: agents' sessions, what a project or
//! a task launches, terminals. Here is what this layer and a task's course ask of it, and tell it: that what it runs for
//! goes, or is over (`LeftBehind`, `Sessions`, `Launches`, `Terminals` in the TypeScript).

use std::collections::HashSet;

use althar_record::rusqlite::Connection;
use althar_rt_store::reads::{ReadError, rows};
use futures_util::future::BoxFuture;

/// Held while nothing may start for a task: let go of, its agents may start again.
pub type Quiet = Box<dyn Send + Sync>;

/// What runs for the person's work. None of it fails: what can't be stopped is logged, or said in its task's thread.
pub trait Going: Send + Sync {
    /// Stops all of a project's that is removed: the agents on `threads`, and what it launched and had open.
    fn project_removed(&self, project_id: String, threads: Vec<String>) -> BoxFuture<'static, ()>;

    /// A task is over, as its record says now: what it launched stops, and its agents, `at_once` or, in the background, once
    /// their turns end, and then whatever they left running. It may be told of one it was told of before.
    fn task_settled(
        &self,
        project_id: String,
        task_id: String,
        at_once: bool,
    ) -> BoxFuture<'static, ()>;

    /// The tasks with something of theirs still at work: an agent, in a turn or not, or what settling them is stopping.
    fn at_work(&self) -> HashSet<String>;

    /// Whether the agent on a thread is in a turn.
    fn at_turn(&self, thread_id: &str) -> bool;

    /// A thread's task works in another folder now: its agent's next turn starts afresh there.
    fn moved(&self, thread_id: String) -> BoxFuture<'static, ()>;

    /// Whether something runs from a settled task's folders: a program started since `settled_at`, or an agent in a turn or
    /// with something of its own running behind it.
    fn runs_from(&self, task_id: &str, settled_at: &str) -> bool;

    /// A task's folders are to go: its idle agents stop, and none starts for it while what this gives is held. None where one
    /// is at work.
    fn keep_quiet(&self, task_id: String) -> BoxFuture<'static, Option<Quiet>>;

    /// A task's folders go now, looked at for the last time: what still runs from them stops, and the terminals open in them
    /// close.
    fn folders_go(&self, project_id: String, task_id: String) -> BoxFuture<'static, ()>;

    /// A task's folders are gone, every one of them, and the record says so: what its lead kept to run from them goes with
    /// them, as it ran what was on its branch (`dropCleanedUp`). What couldn't be dropped is logged.
    fn folders_gone(&self, task_id: String) -> BoxFuture<'static, ()>;
}

/// A runtime that starts nothing has nothing to stop.
#[derive(Clone, Copy, Debug, Default)]
pub struct NothingGoes;

fn at_once<T: Send + 'static>(what: T) -> BoxFuture<'static, T> {
    Box::pin(std::future::ready(what))
}

impl Going for NothingGoes {
    fn project_removed(&self, _: String, _: Vec<String>) -> BoxFuture<'static, ()> {
        at_once(())
    }

    fn task_settled(&self, _: String, _: String, _: bool) -> BoxFuture<'static, ()> {
        at_once(())
    }

    fn at_work(&self) -> HashSet<String> {
        HashSet::new()
    }

    fn at_turn(&self, _: &str) -> bool {
        false
    }

    fn moved(&self, _: String) -> BoxFuture<'static, ()> {
        at_once(())
    }

    fn runs_from(&self, _: &str, _: &str) -> bool {
        false
    }

    fn keep_quiet(&self, _: String) -> BoxFuture<'static, Option<Quiet>> {
        at_once(Some(Box::new(())))
    }

    fn folders_go(&self, _: String, _: String) -> BoxFuture<'static, ()> {
        at_once(())
    }

    fn folders_gone(&self, _: String) -> BoxFuture<'static, ()> {
        at_once(())
    }
}

/// The tasks with an agent the record has going. Nothing here stops an agent yet, or knows one by itself, so where the
/// record has one, a task's folders and its checkout stay as they are: what answers [`Going::at_work`] and
/// [`Going::keep_quiet`] by the sessions themselves takes this one's place.
pub fn agents_on_record(connection: &Connection) -> Result<HashSet<String>, ReadError> {
    let sql = "SELECT DISTINCT t.task_id FROM provider_sessions s JOIN threads t ON t.id = s.thread_id
        WHERE s.state IN ('starting', 'active', 'waiting_approval', 'cancelling') AND t.task_id IS NOT NULL";
    let tasks: Vec<String> = rows(connection, sql, [], |row| row.get(0))?;
    Ok(tasks.into_iter().collect())
}
