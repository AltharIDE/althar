//! What the workers' side asks the runtime of its tasks, and tells it, given once as the runtime starts ([`TaskFolders`]): the store
//! and the code hosts are its, not a worker's. And what a task's folder opens with on its worker.

use std::sync::Arc;

use futures_util::future::BoxFuture;

use super::holds::Opened;
use crate::runs::starts::{Setup, Work};
use crate::runs::state::{TaskFolder, Torn};

/// Where a worker fetches a repository from.
#[derive(Clone, PartialEq, Eq)]
pub struct FetchesFrom {
    /// Its code host's address, as the workspace's connection to it names it; or the remote's own, where no connection knows it.
    pub url: String,
    /// The remote here whose branches say what the host has.
    pub remote: String,
    /// The repository as the host names it.
    pub repository: String,
    /// The host as a person calls it.
    pub host: Option<String>,
    /// The commands that sign a computer's git in to it, in order.
    pub sign_in: Vec<String>,
    /// The sign-in the workspace lends the worker's git for each fetch and check, as git sends it: none, and it fetches with its own.
    pub header: Option<String>,
}

/// The task folders a worker is to keep: its tasks placed there that haven't settled, and the projects whose other task folders there
/// it lets go.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Owned {
    pub project_ids: Vec<String>,
    pub folders: Vec<TaskFolder>,
}

/// What a task's folder on its worker had that the workspace never did, set aside there as it opened again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Aside {
    pub worker_id: String,
    /// The workspace's worktree of the repository, and its folder there, empty for the task's own.
    pub worktree: String,
    pub directory: String,
    /// The ref it is under, in the folder there and, where it came, here too.
    pub at: String,
    /// Else why it didn't come.
    pub came: Result<(), String>,
}

/// A repository of a task that has several.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assigned {
    pub folder_id: String,
    pub worktree: String,
    pub directory: String,
}

/// Said as a folder opens there with its setup, not where it is joined open: its thread shows the setup under way.
pub type Begins = Arc<dyn Fn() -> BoxFuture<'static, ()> + Send + Sync>;

/// What a task's folder on a worker opens with.
#[derive(Clone)]
pub struct Opening {
    pub worker_id: String,
    pub project_id: String,
    pub folder_id: String,
    /// The task's own folder here, the first repository's where it has several.
    pub worktree: String,
    /// The agent it is opened for.
    pub provider_id: String,
    pub tool_port: u16,
    pub setup: Option<Setup>,
    /// What undoes its setup, kept by a worker that keeps the task's folder, and run just before it lets it go.
    pub teardown: Option<Work>,
    pub repositories: Option<Vec<Assigned>>,
    pub begins: Option<Begins>,
}

/// How a task's folder opens on its worker where nothing of the task holds it there, as its lead's start would open it.
pub struct OpensFolder {
    pub opening: Opening,
    /// Keeps what opening it found, as a lead's start keeps it: its setup's outcome.
    pub record: Option<Box<dyn FnOnce(Opened) -> BoxFuture<'static, ()> + Send>>,
    /// It didn't open after all, its setup begun: what was said under way says it stopped.
    pub unfinished: Option<BoxFuture<'static, ()>>,
}

/// How one finds that, once it is needed; or words to show.
pub type HowOpens = BoxFuture<'static, Result<OpensFolder, String>>;

/// The runtime's own end of its workers' task folders.
pub trait TaskFolders: Send + Sync {
    /// Where a worker fetches a worktree's repository from: none where the workspace sends it all.
    fn fetches_from(&self, worktree: &str) -> BoxFuture<'static, Option<FetchesFrom>>;

    /// The task folders a worker is to keep, or why that can't be said.
    fn owned_on(&self, worker_id: &str) -> BoxFuture<'static, Result<Owned, String>>;

    /// How a worktree's task's folder opens on its worker, for a push from there: none where it can't.
    fn opening_on(&self, worktree: &str) -> BoxFuture<'static, Option<Opening>>;

    /// What a task's folder set aside on its worker as it opened again: said in its task's thread.
    fn set_aside(&self, aside: Aside) -> BoxFuture<'static, ()>;

    /// How the teardowns a worker ran as it let task folders go went.
    fn torn(&self, worker_id: &str, torn: Vec<Torn>) -> BoxFuture<'static, ()>;
}
