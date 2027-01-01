//! Verified copies of a task's folder, for a device to download (`WorkerSnapshots`,
//! packages/runtime/src/api/workerWorkspace/workerSnapshots.ts): each made whole, kept a while on this computer, and read in pieces by
//! the device that asked for it alone, again after it reconnects.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_git::Git;
use althar_kit::background::{Background, Scope};
use althar_kit::errors::FolderSnapshotRefusedWhy as Why;
use althar_rt_store::reads::rows;
use althar_rt_store::{Instance, Lane, ReadError, Reads};
use althar_rt_workers::execution::Execution;
use althar_rt_workers::folder::{Limits, Prepared, prepare_folder};
use althar_rt_workers::new_id;
use althar_rt_workers::runs::checkout::{
    MOST_BUNDLE, MOST_REPOSITORIES, MOST_SET, is_repository_folder,
};
use rusqlite::Connection;

use super::back::WorkBack;
use super::opening::worker_of;
use crate::projects::on_disk;

/// The most copies kept at once, and of one device's.
const MOST: usize = 4;
const MOST_OF_DEVICE: usize = 2;
/// The most of one read at once.
const PIECE: u64 = 128 * 1024;
const KEPT_FOR: Duration = Duration::from_secs(15 * 60);

/// Who asked for a copy: its workspace, its person and its device, as the connection was taken.
pub type Owner = [String; 3];

/// Why no copy was made.
#[derive(Debug)]
pub enum NotMade {
    /// There is no such task on a worker here, or its folders aren't ready.
    NoneSuch,
    Refused(Why),
    /// In the words of what kept it: its worker's, or the copy's here that is behind.
    Said(Why, String),
}

impl<E: std::error::Error> From<E> for NotMade {
    fn from(error: E) -> Self {
        tracing::warn!(%error, "Could not make a copy of a task's folder to download");
        Self::Refused(Why::Unverified)
    }
}

/// A repository of a copy, as the device checks it once it has it.
pub struct Repository {
    pub folder_id: String,
    pub name: String,
    pub bytes: u64,
    pub sha256: [u8; 32],
    pub head: String,
    pub tree: String,
    pub index: String,
}

/// A piece of a repository of a copy.
pub struct Piece {
    pub bytes: Vec<u8>,
    pub next: u64,
    pub is_last: bool,
}

struct Export {
    owner: Owner,
    bundles: HashMap<String, Prepared>,
}

#[derive(Default)]
struct Kept {
    exports: HashMap<String, Export>,
    /// Being made, by who asked.
    making: Vec<Owner>,
}

/// What the copies stand on.
pub struct Parts {
    pub git: Git,
    pub reads: Reads,
    pub instance: Instance,
    pub workers: Execution,
    pub work_back: WorkBack,
    pub background: Background,
    pub scope: Scope,
}

/// Copies of tasks' folders to download. Cloning it shares it.
#[derive(Clone)]
pub struct Snapshots(Arc<Shared>);

struct Shared {
    parts: Parts,
    kept: Mutex<Kept>,
}

/// One being made, counted until it is made or given up.
struct Making {
    of: Arc<Shared>,
    owner: Owner,
}

impl Drop for Making {
    fn drop(&mut self) {
        let mut kept = self.of.kept();
        if let Some(at) = kept.making.iter().position(|one| *one == self.owner) {
            kept.making.remove(at);
        }
    }
}

impl Shared {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

struct Folder {
    id: String,
    name: String,
    path: String,
    is_ready: bool,
}

/// A task's folders here and the worker it is on; none where it has none to copy.
fn folders_of(
    connection: &Connection,
    [project_id, task_id, device_id]: [&str; 3],
) -> Result<Option<Vec<Folder>>, ReadError> {
    let folders = rows(
        connection,
        "SELECT w.id, b.slug, w.path, w.state FROM folders w
      JOIN repository_bindings b ON b.id = w.binding_id
      WHERE w.task_id = ?1 AND w.project_id = ?2
        AND w.device_id = ?3 AND w.access = 'write'
      ORDER BY b.created_at, b.rowid",
        [task_id, project_id, device_id],
        |row| {
            Ok(Folder {
                id: row.get(0)?,
                name: row.get(1)?,
                path: row.get(2)?,
                is_ready: row.get::<_, String>(3)? == "ready",
            })
        },
    )?;
    let names: BTreeSet<&str> = folders.iter().map(|one| one.name.as_str()).collect();
    let is_whole = (1..=MOST_REPOSITORIES).contains(&folders.len())
        && (folders.iter()).all(|one| one.is_ready && is_repository_folder(&one.name))
        && names.len() == folders.len();
    let is_there = is_whole && worker_of(connection, task_id)?.is_some();
    Ok(is_there.then_some(folders))
}

impl Snapshots {
    pub fn new(parts: Parts) -> Self {
        let kept = Mutex::default();
        Self(Arc::new(Shared { parts, kept }))
    }

    /// Makes a copy of a task's folders: brought from its worker first (`from_worker`), or the workspace's copy as it stands.
    pub async fn prepare(
        &self,
        owner: Owner,
        (project_id, task_id): (&str, &str),
        from_worker: bool,
    ) -> Result<(String, Vec<Repository>), NotMade> {
        if owner[0] != self.0.parts.instance.workspace_id {
            return Err(NotMade::NoneSuch);
        }
        let _making = {
            let mut kept = self.0.kept();
            let all = kept.exports.values().map(|export| &export.owner);
            let of_device = all.chain(&kept.making).filter(|one| **one == owner).count();
            if kept.exports.len() + kept.making.len() >= MOST || of_device >= MOST_OF_DEVICE {
                return Err(NotMade::Refused(Why::Downloading));
            }
            kept.making.push(owner.clone());
            Making {
                of: self.0.clone(),
                owner: owner.clone(),
            }
        };
        let (bundles, repositories) = self.made((project_id, task_id), from_worker).await?;
        let id = new_id("snap")?;
        let export = Export { owner, bundles };
        self.0.kept().exports.insert(id.clone(), export);
        let (own, over) = (self.0.clone(), id.clone());
        let Parts {
            background, scope, ..
        } = &self.0.parts;
        background.run(
            "WorkerSnapshots.lets_go",
            scope,
            move |looping| async move {
                looping.sleep(KEPT_FOR).await;
                own.kept().exports.remove(&over);
            },
        );
        Ok((id, repositories))
    }

    async fn made(
        &self,
        (project_id, task_id): (&str, &str),
        from_worker: bool,
    ) -> Result<(HashMap<String, Prepared>, Vec<Repository>), NotMade> {
        let Parts {
            git,
            reads,
            instance,
            workers,
            work_back,
            ..
        } = &self.0.parts;
        let of = [project_id, task_id, &instance.device_id].map(str::to_owned);
        let read = move |connection: &Connection| {
            folders_of(connection, of.each_ref().map(String::as_str))
        };
        let folders = reads.run(Lane::Interactive, read).await?;
        let folders = folders.ok_or(NotMade::NoneSuch)?;
        // Asked of the worker, its work comes into the workspace's copy first, as its branch then is; asked of the workspace, its copy
        // as it stands. A folder there that took with it what wasn't pushed says so.
        if from_worker {
            if let Some(refused) = work_back.from_worker(task_id, None).await? {
                return Err(NotMade::Said(Why::WorkerSaid, refused.words));
            }
            if let Some(behind) = folders.iter().find_map(|one| workers.behind(&one.path)) {
                return Err(NotMade::Said(Why::Behind, behind));
            }
        }
        let mut bundles: Vec<Prepared> = Vec::new();
        let mut left = MOST_SET;
        for folder in &folders {
            let limits = Limits::whole(MOST_BUNDLE.min(left));
            let bundle = prepare_folder(git, folder.path.as_ref(), &limits, true, None).await?;
            left = left.saturating_sub(bundle.checkout.size);
            bundles.push(bundle);
        }
        let mut repositories = Vec::new();
        for (folder, bundle) in folders.iter().zip(&bundles) {
            let path = folder.path.as_ref();
            let head = git.git(path, ["rev-parse", "--verify", "HEAD"]).await?;
            let is_as_it_was = bundle.checkout.head == head
                && bundle.tree == git.tree_of(path).await?
                && bundle.index.as_ref() == Some(&git.git(path, ["write-tree"]).await?);
            if !is_as_it_was {
                return Err(NotMade::Refused(Why::Moved));
            }
            repositories.push(Repository {
                folder_id: folder.id.clone(),
                name: folder.name.clone(),
                bytes: bundle.checkout.size,
                sha256: bundle.checkout.sha256,
                head,
                tree: bundle.tree.clone(),
                index: bundle.index.clone().unwrap_or_default(),
            });
        }
        let ids = folders.into_iter().map(|folder| folder.id);
        Ok((ids.zip(bundles).collect(), repositories))
    }

    /// A piece of a repository of a copy, for who asked for it; none where there is none such, or it ends before `offset`.
    pub async fn read(
        &self,
        owner: &Owner,
        (id, folder_id): (&str, &str),
        offset: u64,
    ) -> Option<Piece> {
        let bundle = {
            let kept = self.0.kept();
            let export = kept.exports.get(id).filter(|one| one.owner == *owner)?;
            export.bundles.get(folder_id)?.clone()
        };
        let size = bundle.checkout.size;
        let length = size
            .checked_sub(offset)
            .filter(|left| *left > 0)?
            .min(PIECE);
        let read = on_disk(move || bundle.range(offset, length as usize)).await;
        let bytes = read.ok()?.ok()?;
        let next = offset + length;
        Some(Piece {
            bytes,
            next,
            is_last: next == size,
        })
    }

    /// Lets go of a copy, for who asked for it.
    pub fn release(&self, owner: &Owner, id: &str) {
        let mut kept = self.0.kept();
        let is_theirs = |export: &Export| export.owner == *owner;
        if kept.exports.get(id).is_some_and(is_theirs) {
            kept.exports.remove(id);
        }
    }
}
