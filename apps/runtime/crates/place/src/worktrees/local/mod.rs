//! Local tasks (packages/runtime/src/workspace/worktrees/local.ts; ADR-091). A task works either in worktrees of its own or
//! Local, in each of its repositories' own checkouts here, where the person works. A Local task's folder is the checkout
//! itself: planned, it waits there until its plan starts; then it takes the checkout, which makes its branch there and checks
//! it out, and holds it until it is settled, when the checkout goes back to the branch it was on. One task holds a checkout at
//! a time. Althar never switches a checkout with changes not committed: it asks the person, and never stashes, resets or
//! cleans.
//!
//! What it removes is only ever a worktree of Althar's own, for its task to work Local instead, and only where nothing in it
//! would go with it (`letting_go`): files git tracks changed, files it doesn't, or commits no branch has keep it where it is,
//! said in the thread.
//!
//! Git is asked first and the record written after, each in its own transaction. A checkout taken as Althar stopped before it
//! said so is found on the task's branch, and is the task's.

mod leaving;
mod letting_go;
mod moving;
mod placing;
mod returning;
mod spots;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use althar_domain::AggregateType;
use althar_git::{Git, GitFailed};
use althar_kit::background::KeyedLock;
use althar_kit::files::TaskRoot;
use althar_record::json::Json;
use althar_record::ledger::Set;
use althar_record::{Fact, Ledger, Writing, fields};
use althar_rt_store::content;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Instance, Lane, ReadError, Reads};
use futures_util::future::BoxFuture;
use rusqlite::Connection;

use super::bring_back::Folders;
use super::on_disk;
use super::room::Room;
use crate::projects::towards::{self, Pointed};
use crate::setups::{Setups, Torn};

pub use moving::{MoveConsent, Moved};
pub use placing::{Agreed, CheckoutConsent, CheckoutSeen, Placed};
pub use returning::{Given, Settling};
pub use spots::{
    Kind, MoveWaiting, Spot, To, checkout_key, checkouts_held, holding, local_tasks_in,
    moves_waiting, settled_holding, spot_by_id, spots_of, tasks_holding,
};

/// What tasks are placed with.
pub struct Parts {
    pub git: Git,
    pub ledger: Ledger,
    pub instance: Instance,
    /// Where Althar keeps its worktrees.
    pub worktree_root: TaskRoot,
    pub room: Room,
    pub folders: Arc<Folders>,
    /// What tears a worktree down before it goes.
    pub setups: Setups,
}

/// Where tasks work: their worktrees and the person's checkouts.
pub struct Local {
    git: Git,
    ledger: Ledger,
    reads: Reads,
    instance: Instance,
    worktree_root: TaskRoot,
    room: Room,
    folders: Arc<Folders>,
    setups: Setups,
    /// One at a time for each checkout: taking it, and giving it back, read again under the lock, so the loop that gives
    /// settled tasks' checkouts back and a task that asks for one never both act on what they read before.
    checkouts: KeyedLock,
}

fn git_failed(failed: GitFailed) -> ActError {
    ReadError::from(failed).into()
}

/// What is said across a task's thread about its checkout, as a folder's going and coming back is said (ADR-056).
struct Said {
    title: String,
    description: Option<String>,
}

impl Said {
    fn new(title: impl Into<String>, description: impl Into<Option<String>>) -> Self {
        Self {
            title: title.into(),
            description: description.into(),
        }
    }

    fn write(&self, writing: &Writing<'_>, spot: &Spot) -> Result<(), ActError> {
        let content = content!(Notice;
            "source" => "runtime", "severity" => "info", "title" => self.title.as_str(),
            "description" => self.description.as_deref(), "role" => "folder"
        );
        let place = At::of(&spot.project_id, &spot.thread_id);
        add_item(writing, &place, &content)?;
        Ok(())
    }
}

/// What a folder's row holds from now on, and the fact of it.
struct Kept {
    set: Set,
    fact: &'static str,
    payload: Option<Json>,
}

impl Local {
    pub fn new(parts: Parts) -> Self {
        Self {
            reads: Reads::new(parts.ledger.store().clone()),
            git: parts.git,
            ledger: parts.ledger,
            instance: parts.instance,
            worktree_root: parts.worktree_root,
            room: parts.room,
            folders: parts.folders,
            setups: parts.setups,
            checkouts: KeyedLock::new(),
        }
    }

    /// Runs `work`, which takes a task's folder away, once its setup is stopped, with nothing setting it up, bringing it back or
    /// removing another of the task's meanwhile.
    pub async fn while_it_goes<'a, T: Send + 'a>(
        &'a self,
        task_id: &str,
        folder_id: &'a str,
        work: impl Future<Output = T> + Send + 'a,
    ) -> T {
        let going = self.setups.while_they_go([folder_id], work);
        self.folders.with_folder(task_id, going).await
    }

    /// Undoes what a worktree's setup started outside it, before it goes.
    pub async fn undo_setup(&self, folder_id: &str) -> Torn {
        self.setups.tear_down(folder_id).await
    }

    async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, ActError> {
        Ok(self.reads.run(Lane::Interactive, read).await?)
    }

    /// Where each of a task's folders would work toward a branch, or its default one, asked of git (`pointed_at`).
    pub async fn pointed_at(
        &self,
        task_id: &str,
        toward: Option<&str>,
    ) -> Result<Vec<Pointed>, ActError> {
        towards::pointed_at(&self.git, self.spots(task_id).await?, toward).await
    }

    /// A task's folders here that it writes in, as they stand now.
    pub async fn spots(&self, task_id: &str) -> Result<Vec<Spot>, ActError> {
        let (device, task) = (self.instance.device_id.clone(), task_id.to_owned());
        let read = move |connection: &Connection| spots_of(connection, &device, &task);
        self.read(read).await
    }

    async fn spot(&self, id: &str) -> Result<Option<Spot>, ActError> {
        let id = id.to_owned();
        self.read(move |connection| spot_by_id(connection, &id))
            .await
    }

    /// The task that holds a repository's checkout here, other than `task_id`, in whichever project added it: one that took
    /// it and hasn't given it back, settled or not.
    pub async fn holder_of(
        &self,
        repository: &Path,
        task_id: &str,
    ) -> Result<Option<Spot>, ActError> {
        self.first_holding(vec![repository.to_owned()], task_id)
            .await
    }

    /// Who works Local now in any of a task's repositories' checkouts, other than it, from any project.
    pub async fn local_taken_for(&self, task_id: &str) -> Result<Option<Spot>, ActError> {
        let spots = self.spots(task_id).await?;
        let repositories = spots.into_iter().map(|spot| spot.repository).collect();
        self.first_holding(repositories, task_id).await
    }

    async fn first_holding(
        &self,
        repositories: Vec<PathBuf>,
        task_id: &str,
    ) -> Result<Option<Spot>, ActError> {
        let (device, task) = (self.instance.device_id.clone(), task_id.to_owned());
        let held = self.read(move |connection| holding(connection, &device, &task));
        let held = held.await?;
        let first = on_disk(move || spots::first_in(held, &repositories));
        Ok(first.await.flatten())
    }

    /// Runs `work` with the checkouts of these repositories held, all in one order, so two that want the same ones never
    /// wait for each other.
    async fn locking<'a, T: Send + 'a>(
        &'a self,
        repositories: Vec<PathBuf>,
        work: impl Future<Output = T> + Send + 'a,
    ) -> T {
        let keys = on_disk(move || spots::keys_of(&repositories)).await;
        self.locked(keys.unwrap_or_default().into(), Box::pin(work))
            .await
    }

    fn locked<'a, T: Send + 'a>(
        &'a self,
        mut keys: std::collections::VecDeque<String>,
        work: BoxFuture<'a, T>,
    ) -> BoxFuture<'a, T> {
        Box::pin(async move {
            let Some(key) = keys.pop_front() else {
                return work.await;
            };
            let inner = self.locked(keys, work);
            self.checkouts.with_lock(&key, inner).await
        })
    }

    /// The checkouts, then the task's folders, held while its folders move between a worktree and its checkout: a worktree
    /// removed for the move, before its row says the task is in the checkout, is never taken for one deleted by hand and
    /// brought back meanwhile.
    async fn locking_for<'a, T: Send + 'a>(
        &'a self,
        task_id: &'a str,
        spots: &[Spot],
        work: impl Future<Output = T> + Send + 'a,
    ) -> T {
        let repositories = spots.iter().map(|spot| spot.repository.clone()).collect();
        self.locking(repositories, self.folders.with_folder(task_id, work))
            .await
    }

    /// The checkouts of a task's repositories here, held while something changes its folders in place, as taking one and
    /// giving one back hold them.
    pub async fn holding_checkouts_of<'a, T: Send + 'a>(
        &'a self,
        task_id: &str,
        work: impl Future<Output = T> + Send + 'a,
    ) -> Result<T, ActError> {
        let spots = self.spots(task_id).await?;
        let repositories = spots.into_iter().map(|spot| spot.repository).collect();
        Ok(self.locking(repositories, work).await)
    }

    /// Keeps where a folder is now, and says `said` of it in its thread with it.
    async fn keep(
        &self,
        spot: &Spot,
        kept: impl FnOnce(&Writing<'_>) -> Result<Kept, ActError> + Send + 'static,
        said: Option<Said>,
    ) -> Result<(), ActError> {
        let (spot, actor) = (spot.clone(), self.instance.system_id.clone());
        let write = move |writing: &Writing<'_>| {
            let Kept { set, fact, payload } = kept(writing)?;
            let revision = writing.change(&spot.id, &set)?;
            writing.record(&Fact {
                project_id: Some(&spot.project_id),
                aggregate_type: AggregateType::Folder,
                aggregate_id: &spot.id,
                revision,
                kind: fact,
                payload: payload.unwrap_or_else(|| fields! {}),
                actor_id: &actor,
                command_id: None,
            })?;
            match said {
                Some(said) => said.write(writing, &spot),
                None => Ok(()),
            }
        };
        self.ledger.write(None, write).await
    }

    async fn say(&self, spot: &Spot, said: Said) -> Result<(), ActError> {
        let spot = spot.clone();
        let write = move |writing: &Writing<'_>| said.write(writing, &spot);
        self.ledger.write(None, write).await
    }

    /// A task's own folder, its repositories' worktrees side by side in it: where its first worktree here already is, so
    /// one made later sits beside it even where the person has since chosen another place for task folders; else under where
    /// task folders go now.
    async fn task_folder_of(&self, spot: &Spot) -> Result<PathBuf, ActError> {
        let (task, device, id) = (
            spot.task_id.clone(),
            self.instance.device_id.clone(),
            spot.id.clone(),
        );
        let read = move |connection: &Connection| {
            let made: Option<String> = first(
                connection,
                "SELECT path FROM folders
                WHERE task_id = ?1 AND device_id = ?2 AND id <> ?3 AND kind IS NULL AND made_by IS NULL AND state <> 'cleaned'
                ORDER BY created_at, rowid LIMIT 1",
                [task, device, id],
                |row| row.get(0),
            )?;
            Ok(made)
        };
        let beside = self.read(read).await?.and_then(|made| {
            let parent = Path::new(&made).parent()?;
            Some(parent.to_owned())
        });
        let own = || {
            let root = &self.worktree_root;
            root.join(&spot.project_slug).join(&spot.task_slug)
        };
        Ok(beside.unwrap_or_else(own))
    }
}
