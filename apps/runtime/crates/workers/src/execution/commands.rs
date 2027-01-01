//! What the person runs in a task's folder on its worker, a command or a terminal, and the folder's files as they are there
//! (`startCommand`, `openTerminal`, `readFile`, `putFiles` and `bringRefs`,
//! packages/runtime/src/api/workerWorkspace/execution.ts).

use bytes::Bytes;

use super::Execution;
use super::agents::within;
use super::at_work::Held;
use super::folders::HowOpens;
use super::holds::{Found, Hold, Repository, Uses, Using};
use super::opening::{LOOKS_EVERY, TAKING_UP_FOR};
use crate::folder::copy::home_copy_file;
use crate::runs::commands::{Fronts, Hears, Kind, Managed, Starts};
use crate::runs::files::{FileRead, Ref};
use crate::runs::said::ServerProgram;
use crate::runs::settled::Refused;

/// As many refs as the workspace keeps bringing to a task's folder, the latest: as many as one bring sets.
const CARRIED_REFS: usize = 16;
const NOTHING_OPEN: &str = "This task has nothing open on its worker now.";

/// A repository of a task's on its worker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct At<'a> {
    pub worker_id: &'a str,
    pub project_id: &'a str,
    pub worktree: &'a str,
}

/// A command or a terminal the person runs in a task's folder on its worker.
pub struct Started {
    pub process: Managed,
    /// Where it runs there.
    pub path: String,
    /// Keeps the folder open for it: let go of, it is stopped.
    pub held: Held,
}

/// The size of a terminal, and who hears what it says.
#[derive(Clone)]
pub struct Shows {
    pub cols: u32,
    pub rows: u32,
    pub hears: Hears,
    /// Hears what runs in front of its shell, by name, each time it changes.
    pub fronts: Fronts,
}

/// What a file of a worker's was read as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    pub bytes: Vec<u8>,
    pub sha256: String,
}

/// A part of one: of how many bytes, and which version of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadPart {
    pub bytes: Vec<u8>,
    pub total: u64,
    pub version: String,
}

impl Execution {
    fn at(&self, at: At<'_>) -> Option<Found> {
        self.hold_at(at.worker_id, at.project_id, at.worktree)
    }

    /// Whether what a command serves on a worker can be reached from here.
    pub fn previews(&self, worker_id: &str, project_id: &str) -> bool {
        let listed = self.pool().map(|pool| pool.list(project_id));
        let mut listed = listed.unwrap_or_default().into_iter();
        listed.any(|one| {
            one.worker_id == worker_id && one.capabilities.iter().any(|can| can.managed_preview)
        })
    }

    /// Where a connected worker has each program the person's MCP servers start, as [`Pool::server_programs`] says.
    #[allow(
        clippy::option_option,
        reason = "the three are told apart by whoever asks"
    )]
    pub fn server_programs(&self, worker_id: &str) -> Option<Option<Vec<ServerProgram>>> {
        self.pool().ok()?.server_programs(worker_id)
    }

    /// Whether a task's folder is open on its worker.
    pub fn holds_open(&self, at: At<'_>) -> bool {
        self.at(at).is_some()
    }

    /// Starts something in an open folder. Not in one moving off its worker, but for the push its move takes the task's work by
    /// (`while_moving`).
    pub(super) async fn starts_in(
        &self,
        hold: &std::sync::Arc<Hold>,
        starts: Starts,
        using: Option<Using>,
        while_moving: bool,
    ) -> Result<(Managed, Held), Refused> {
        let _starting = self.starting(hold);
        if !while_moving && self.is_moving(hold) {
            return Err(Refused::new(self.name_of(&hold.worker_id).is_moving()));
        }
        let managed = hold.process.start(starts).await?;
        let running = self.runs_managed(hold, &managed);
        let held = Held::command(self, managed.clone(), running, using, None);
        Ok((managed, held))
    }

    /// The task's folder for the person to run something in: the one open, or one opened for it.
    async fn for_person(
        &self,
        at: At<'_>,
        how: Option<HowOpens>,
    ) -> Result<(Found, Option<Using>), Refused> {
        if let Some(found) = self.at(at) {
            // Open in its lead's own run on an older worker, it lasts as long as that lead; else as long as it runs.
            let using = found
                .hold
                .is_shared
                .then(|| self.uses(&found.hold, Uses::Command));
            return Ok((found, using));
        }
        let Some(how) = how else {
            return Err(Refused::new(format!(
                "{} has nothing of this task open, and Althar couldn’t say how to open it there.",
                self.name_of(at.worker_id).starts()
            )));
        };
        // What the folder opens with, as its lead's start would open it.
        let how = how.await.map_err(Refused::new)?;
        let (using, repository) = self.opens_for(at.worker_id, at.worktree, how).await?;
        let hold = using.hold.clone();
        Ok((Found { hold, repository }, Some(using)))
    }

    /// Starts a command the person runs in a task's folder on its worker, opened for it where nothing of the task holds it: `directory`
    /// is within the repository's there.
    pub async fn starts_command(
        &self,
        at: At<'_>,
        how: Option<HowOpens>,
        starts: Starts,
    ) -> Result<Started, Refused> {
        // Its folder there kept while its stream comes back, as after one run's stream ended: the command waits for it, a reconnect's
        // time, rather than failing on a worker that is only between streams.
        let is_away = || {
            self.at(at)
                .is_some_and(|found| found.hold.process.is_away())
        };
        let until = tokio::time::Instant::now() + TAKING_UP_FOR;
        while is_away() && tokio::time::Instant::now() < until {
            tokio::time::sleep(LOOKS_EVERY).await;
        }
        if is_away() {
            return Err(Refused::new(format!(
                "{} isn’t connected, so this can’t run in the task’s folder there now. Run it again once it’s back.",
                self.name_of(at.worker_id).starts()
            )));
        }
        let (Found { hold, repository }, using) = self.for_person(at, how).await?;
        self.starts_here(&hold, &repository, starts, using).await
    }

    async fn starts_here(
        &self,
        hold: &std::sync::Arc<Hold>,
        repository: &Repository,
        starts: Starts,
        using: Option<Using>,
    ) -> Result<Started, Refused> {
        let directory = within(&repository.directory, &starts.directory);
        let path = within(&hold.process.facts.workspace_path, &directory);
        let starts = Starts {
            directory,
            ..starts
        };
        let (process, held) = self.starts_in(hold, starts, using, false).await?;
        Ok(Started {
            process,
            path,
            held,
        })
    }

    /// Opens a terminal in a task's folder on its worker, in a folder of the repository's there: empty for its root.
    pub async fn opens_terminal(
        &self,
        at: At<'_>,
        how: Option<HowOpens>,
        directory: &str,
        shows: Shows,
    ) -> Result<Started, Refused> {
        let (Found { hold, repository }, using) = self.for_person(at, how).await?;
        let listed = self.pool()?.list(at.project_id).into_iter();
        let mut its = listed.filter(|one| one.worker_id == at.worker_id);
        let has_terminals =
            |one: crate::runs::pool::Connected| one.capabilities.iter().any(|can| can.terminals);
        // Not listed now, as between streams, its start says so itself.
        if its.next().is_some_and(|one| !has_terminals(one)) {
            return Err(Refused::new(format!(
                "Update {} to open terminals in its task folders.",
                self.name_of(at.worker_id).goes()
            )));
        }
        let Shows {
            cols,
            rows,
            hears,
            fronts,
        } = shows;
        let starts = Starts {
            id: crate::new_id("proc").map_err(|error| Refused::new(error.message))?,
            directory: directory.to_owned(),
            kind: Kind::Terminal { cols, rows, fronts },
            hears,
        };
        self.starts_here(&hold, &repository, starts, using).await
    }

    /// A file of a task's as its worker has it now.
    pub async fn reads_file(&self, at: At<'_>, path: &str) -> Result<Read, Refused> {
        let Found { hold, repository } = self.at(at).ok_or_else(|| Refused::new(NOTHING_OPEN))?;
        if hold.process.facts.offers.file_reads {
            let folder_id = repository.folder_id.as_deref().unwrap_or_default();
            let FileRead { bytes, sha256, .. } = hold.process.read_file(path, folder_id).await?;
            return Ok(Read { bytes, sha256 });
        }
        // A worker that doesn't send single files: read from the workspace's copy, as its branch was last pushed.
        let (worktree, of) = (repository.worktree, path.to_owned());
        let read = move || home_copy_file(worktree.as_ref(), &of);
        let read = tokio::task::spawn_blocking(read).await.ok().flatten();
        let copied =
            read.ok_or_else(|| Refused::new(format!("The task has no file at {path}.")))?;
        Ok(Read {
            bytes: copied.bytes,
            sha256: copied.sha256,
        })
    }

    /// A part of one.
    pub async fn reads_part(
        &self,
        at: At<'_>,
        path: &str,
        offset: u64,
        length: usize,
    ) -> Result<Option<ReadPart>, Refused> {
        let Found { hold, repository } = self.at(at).ok_or_else(|| Refused::new(NOTHING_OPEN))?;
        let (process, offers) = (&hold.process, hold.process.facts.offers);
        let folder_id = repository.folder_id.as_deref().unwrap_or_default();
        if offers.file_parts {
            let read = process.read_part(path, offset, length, folder_id).await?;
            return Ok(read.map(|read| ReadPart {
                bytes: read.bytes,
                total: read.total,
                version: read.version,
            }));
        }
        // A worker from before parts sends a file whole, up to its limit, until the workspace has brought it to its own release.
        if !offers.file_reads {
            return Err(Refused::new("Update this worker to show its files."));
        }
        let read = process.read_file(path, folder_id).await?;
        let from = usize::try_from(offset)
            .unwrap_or(usize::MAX)
            .min(read.bytes.len());
        let to = from.saturating_add(length).min(read.bytes.len());
        Ok(Some(ReadPart {
            total: read.bytes.len() as u64,
            bytes: read.bytes[from..to].to_vec(),
            version: read.sha256,
        }))
    }

    /// Puts files in a task's folder on its worker where it is open there, each beneath the folder's `.althar`: `above`, above the
    /// repositories of a task that has several.
    pub async fn puts_files(
        &self,
        at: At<'_>,
        files: Vec<(String, Bytes)>,
        above: bool,
    ) -> Result<(), Refused> {
        let Some(Found { hold, repository }) = self.at(at) else {
            return Ok(());
        };
        let offers = hold.process.facts.offers;
        let update = |to: &str| {
            let name = self.name_of(at.worker_id);
            Err(Refused::new(format!(
                "Update {} to put a canvas’s files {to}.",
                name.goes()
            )))
        };
        if !offers.file_writes {
            return update("in the task’s folder there");
        }
        let above = above && repository.folder_id.is_some();
        if above && !offers.folder_files {
            return update("above the task’s repositories there");
        }
        let folder_id = match above {
            true => "",
            false => repository.folder_id.as_deref().unwrap_or_default(),
        };
        // One at a time, as the worker takes them.
        for (path, bytes) in files {
            hold.process.write_file(&path, bytes, folder_id).await?;
        }
        Ok(())
    }

    /// Brings refs of a task's to its folder on its worker, where it is open there now (true); else as it next opens. They are brought
    /// again each time it does.
    pub async fn brings_refs(&self, at: At<'_>, refs: &[Ref]) -> Result<bool, Refused> {
        let opening = {
            let mut holds = self.holds();
            let kept = holds.carried.entry(at.worktree.to_owned()).or_default();
            for one in refs {
                kept.retain(|kept| kept.name != one.name);
                kept.push(one.clone());
            }
            let over = kept.len().saturating_sub(CARRIED_REFS);
            kept.drain(..over);
            let opening = holds.opening.get(at.worktree).cloned();
            opening.filter(|_| !holds.is_open(at.worktree))
        };
        // Its folder opening there now: once it has, they go into it, as the open may have read what it carries before.
        if let Some(opening) = opening {
            opening.cancelled().await;
        }
        let Some(Found { hold, repository }) = self.at(at) else {
            return Ok(false);
        };
        let Some(stood) = self.stood(&hold, at.worktree) else {
            return Ok(false);
        };
        let have = [stood.base.head];
        self.brings_into(&hold.process, &repository, refs, &have)
            .await?;
        Ok(true)
    }
}
