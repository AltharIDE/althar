//! The files and folders the person sends with a message (packages/runtime/src/sessions/input/sentFiles.ts, ADR-064): each
//! by the grant the app's main process gave for it as it was dropped, pasted or picked, so the window never names a path;
//! or one Althar copied before, as when a message waiting its turn is taken back and sent again. Each is measured and
//! copied before the command that records the message runs, so no file is copied inside its transaction, into the folder
//! its thread's agent starts from: a task's worktree, or the folder holding its several, or the coordinator's folder,
//! outside its copies of the repositories, which are made fresh for each turn. There, under `.althar/attachments`, every
//! agent reads it as it reads the task's own files, its sandbox unchanged; git ignores it, and it goes with the folder.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use althar_agents::connection::PromptFile;
use althar_kit::attachments::{
    Budget, FILE_BYTES, FOLDER_ENTRIES, MESSAGE_BYTES, MESSAGE_FILES, Measured, Unsent,
    attachments_in, clean_up, copy_name, copy_to, extension_of, measure, media_type_of, words_of,
};
use althar_kit::errors::{ErrorCode, FileRefusal};
use althar_record::rusqlite::Connection;
use althar_rt_store::reads::{Lane, first, rows};
use althar_rt_store::{ActError, ReadError, Reads};

/// A file or folder sent with a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SentFile {
    /// By the grant the app gave for it.
    Grant(String),
    /// By the id of the copy Althar keeps already.
    Kept(String),
}

/// A file or folder the person sent, copied, for its message to record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputFile {
    pub name: String,
    pub folder: bool,
    pub media_type: Option<String>,
    pub bytes: u64,
    /// How many files a folder has.
    pub entries: Option<u64>,
    /// Where its copy is.
    pub path: String,
}

/// A copy's id, as a message's item names it: its input's, and its place among the input's files.
pub fn kept_id(input_id: &str, position: i64) -> String {
    format!("{input_id}:{position}")
}

/// Where a coordinator's folder is, by its project's slug.
pub type CoordinatorFolderOf = Arc<dyn Fn(&str) -> PathBuf + Send + Sync>;

/// The path a grant names, to read; none for one that isn't there any more.
pub type Granted = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// A message's files, read and checked, each one kept before or one to copy.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CheckedFiles(Vec<Found>);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Found {
    Kept(InputFile),
    New {
        source: PathBuf,
        name: String,
        bytes: u64,
    },
}

/// The files of the inputs a turn delivers, each input's in order, and how many of its copies aren't there any more, which
/// the turn says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TurnFiles {
    pub files: HashMap<String, Vec<PromptFile>>,
    pub gone: HashMap<String, usize>,
}

fn refused(why: FileRefusal, name: Option<&str>) -> ActError {
    // Each by its name, where its words name it.
    let named = matches!(
        why,
        FileRefusal::TooLarge
            | FileRefusal::TooManyFiles
            | FileRefusal::Unreadable
            | FileRefusal::Missing
    );
    let name = name.filter(|name| named && !name.is_empty());
    let name = name.map(str::to_owned);
    ErrorCode::FileRefused { why, name }.into()
}

fn unsent(why: Unsent, name: &str) -> ActError {
    let why = match why {
        Unsent::TooLarge => FileRefusal::TooLarge,
        Unsent::TooManyFiles => FileRefusal::TooManyFiles,
        Unsent::Unreadable => FileRefusal::Unreadable,
    };
    refused(why, Some(name))
}

/// A name not yet taken in a message's folder: the file's own, or with a number before its extension.
fn free_name(name: &str, taken: &mut HashSet<String>) -> String {
    let extension = extension_of(name);
    let stem = &name[..name.len() - extension.len()];
    let mut candidate = name.to_owned();
    let mut n = 2;
    while !taken.insert(candidate.to_lowercase()) {
        candidate = format!("{stem} {n}{extension}");
        n += 1;
    }
    candidate
}

/// A file as a turn links it: by its copy's path, a small text file with its words, read now.
fn linked(file: InputFile) -> PromptFile {
    let words = (!file.folder)
        .then(|| words_of(Path::new(&file.path), file.bytes))
        .flatten();
    PromptFile {
        path: file.path,
        name: file.name,
        mime_type: file.media_type,
        bytes: file.bytes,
        folder: file.folder,
        text: words,
    }
}

/// A file of an input's, as the record has it: its columns from `at` on, `name, kind, media_type, bytes, entries, path`.
fn file_in(
    row: &althar_record::rusqlite::Row<'_>,
    at: usize,
) -> althar_record::rusqlite::Result<InputFile> {
    let count = |number: i64| u64::try_from(number).unwrap_or(0);
    Ok(InputFile {
        name: row.get(at)?,
        folder: row.get::<_, String>(at + 1)? == "folder",
        media_type: row.get(at + 2)?,
        bytes: count(row.get(at + 3)?),
        entries: row.get::<_, Option<i64>>(at + 4)?.map(count),
        path: row.get(at + 5)?,
    })
}

/// Where a thread's agent starts, before the disk is asked whether it is there.
enum Starts {
    /// The coordinator's folder, by its project's slug.
    Coordinator(String),
    /// A task's worktrees that are ready on this computer.
    Worktrees(Vec<PathBuf>),
}

fn starts_of(
    connection: &Connection,
    thread_id: &str,
    device_id: &str,
) -> Result<(String, Starts), ReadError> {
    let thread: Option<(String, String, String)> = first(
        connection,
        "SELECT t.kind, t.project_id, p.slug FROM threads t JOIN projects p ON p.id = t.project_id WHERE t.id = ?1",
        [thread_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let Some((kind, project_id, slug)) = thread else {
        return Err(ReadError::not_found("thread", thread_id));
    };
    if kind == "coordinator" {
        return Ok((project_id, Starts::Coordinator(slug)));
    }
    let worktrees = rows(
        connection,
        "SELECT w.path FROM threads t
      JOIN folders w ON w.task_id = t.task_id AND w.device_id = ?2 AND w.state = 'ready'
      JOIN repository_bindings b ON b.id = w.binding_id
      WHERE t.id = ?1 ORDER BY b.created_at, b.rowid",
        [thread_id, device_id],
        |row| Ok(PathBuf::from(row.get::<_, String>(0)?)),
    )?;
    Ok((project_id, Starts::Worktrees(worktrees)))
}

/// What keeps and reads the files sent with messages.
#[derive(Clone)]
pub struct SentFiles {
    pub reads: Reads,
    /// This computer, whose folders are here.
    pub device_id: String,
    pub coordinator_folder: CoordinatorFolderOf,
    pub granted: Granted,
}

/// Runs what waits on the disk off the threads that answer; none where it ended early, as the log says.
async fn on_disk<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let done = tokio::task::spawn_blocking(work).await;
    done.inspect_err(|error| tracing::warn!(%error, "A message's files weren't read to the end"))
        .ok()
}

/// What of a message was copied, by the folder made for it, taken away where the message is refused.
struct Copies {
    folder: Option<PathBuf>,
    done: bool,
}

impl Drop for Copies {
    fn drop(&mut self) {
        if let Some(folder) = self.folder.as_ref().filter(|_| !self.done) {
            clean_up(folder, "what was copied for a message refused");
        }
    }
}

/// Copies a message's files into its thread's folder, in their order.
fn copy(found: Vec<Found>, folder: &Path, own: &str) -> Result<Vec<InputFile>, ActError> {
    let fresh = found.iter().any(|one| matches!(one, Found::New { .. }));
    let mut copies = Copies {
        folder: None,
        done: false,
    };
    if fresh {
        let kept = attachments_in(folder).map_err(|error| {
            tracing::warn!(%error, "Could not make the folder a message's files are copied to");
            refused(FileRefusal::Unreadable, None)
        })?;
        copies.folder = Some(kept.join(own));
    }
    let mut taken = HashSet::new();
    // What is copied is counted again as it is, against the limits: what was measured may have grown since.
    let mut copied_bytes = 0;
    let mut files = Vec::with_capacity(found.len());
    for one in found {
        let (source, name) = match one {
            Found::Kept(kept) => {
                files.push(kept);
                continue;
            }
            Found::New { source, name, .. } => (source, name),
        };
        let into = copies.folder.as_deref().unwrap_or(folder);
        let target = into.join(free_name(&name, &mut taken));
        let room = MESSAGE_BYTES.saturating_sub(copied_bytes);
        let budget = Budget {
            bytes: FILE_BYTES.min(room),
            entries: FOLDER_ENTRIES,
        };
        let copied: Measured = match copy_to(&source, &target, budget) {
            Err(error) => {
                tracing::warn!(%error, "Could not copy a file sent with a message");
                return Err(refused(FileRefusal::Unreadable, Some(&name)));
            }
            Ok(Err(Unsent::TooLarge)) if room < FILE_BYTES => {
                return Err(refused(FileRefusal::TooMuch, None));
            }
            Ok(Err(why)) => return Err(unsent(why, &name)),
            Ok(Ok(copied)) => copied,
        };
        copied_bytes += copied.bytes();
        let kind = media_type_of(&name).filter(|_| !copied.is_folder());
        files.push(InputFile {
            media_type: kind.map(str::to_owned),
            folder: copied.is_folder(),
            bytes: copied.bytes(),
            entries: copied.entries(),
            path: target.to_string_lossy().into_owned(),
            name,
        });
    }
    copies.done = true;
    Ok(files)
}

impl SentFiles {
    /// The project of a thread, and the folder its agent starts from, where the copies go: the coordinator's; a task's one
    /// worktree, or the folder that holds its several, where they are ready on this computer; else none.
    pub async fn agent_folder_of(
        &self,
        thread_id: &str,
    ) -> Result<(String, Option<PathBuf>), ReadError> {
        let (thread, device) = (thread_id.to_owned(), self.device_id.clone());
        let read = self.reads.run(Lane::Interactive, move |connection| {
            starts_of(connection, &thread, &device)
        });
        let (project_id, starts) = read.await?;
        let worktrees = match starts {
            Starts::Coordinator(slug) => {
                return Ok((project_id, Some((self.coordinator_folder)(&slug))));
            }
            Starts::Worktrees(worktrees) => worktrees,
        };
        let folder = on_disk(move || {
            let first = worktrees.first().filter(|first| first.exists())?;
            if worktrees.len() == 1 {
                Some(first.clone())
            } else {
                first.parent().map(Path::to_owned)
            }
        });
        Ok((project_id, folder.await.flatten()))
    }

    /// Reads and checks the files sent with a message to a thread, in their order, copying nothing: refused whole where one
    /// can't be sent, before anything is done for it, such as bringing its task's folder back.
    pub async fn check(
        &self,
        thread_id: &str,
        files: Vec<SentFile>,
    ) -> Result<CheckedFiles, ActError> {
        if files.len() > MESSAGE_FILES {
            return Err(refused(FileRefusal::TooMany, None));
        }
        let thread = thread_id.to_owned();
        let asked = files.clone();
        let read = self.reads.run(Lane::Interactive, move |connection| {
            let project: Option<String> = first(
                connection,
                "SELECT project_id FROM threads WHERE id = ?1",
                [&thread],
                |row| row.get(0),
            )?;
            let project = project.ok_or_else(|| ReadError::not_found("thread", &thread))?;
            let kept = |file: &SentFile| {
                let SentFile::Kept(id) = file else {
                    return Ok(None);
                };
                let mut parts = id.split(':');
                let input = parts.next().unwrap_or_default();
                let position = parts.next().and_then(|one| one.parse::<i64>().ok());
                first(
                    connection,
                    "SELECT name, kind, media_type, bytes, entries, path FROM user_input_files
            WHERE project_id = ?1 AND user_input_id = ?2 AND position = ?3",
                    (&project, input, position),
                    |row| file_in(row, 0),
                )
            };
            asked.iter().map(kept).collect::<Result<Vec<_>, _>>()
        });
        let kept = read.await?;
        let granted = Arc::clone(&self.granted);
        let check = move || {
            let mut found = Vec::with_capacity(files.len());
            for (file, kept) in files.into_iter().zip(kept) {
                found.push(match file {
                    SentFile::Kept(_) => {
                        let name = kept.as_ref().map(|kept| kept.name.clone());
                        let there = kept.filter(|kept| Path::new(&kept.path).exists());
                        let missing = || refused(FileRefusal::Missing, name.as_deref());
                        Found::Kept(there.ok_or_else(missing)?)
                    }
                    SentFile::Grant(grant) => {
                        let source =
                            granted(&grant).ok_or_else(|| refused(FileRefusal::Missing, None))?;
                        let name = copy_name(&source);
                        let source = PathBuf::from(source);
                        let measured = measure(&source).map_err(|why| unsent(why, &name))?;
                        Found::New {
                            source,
                            name,
                            bytes: measured.bytes(),
                        }
                    }
                });
            }
            let total: u64 = (found.iter())
                .map(|one| match one {
                    Found::Kept(_) => 0,
                    Found::New { bytes, .. } => *bytes,
                })
                .sum();
            if total > MESSAGE_BYTES {
                return Err(refused(FileRefusal::TooMuch, None));
            }
            Ok(CheckedFiles(found))
        };
        let checked = on_disk(check).await;
        checked.unwrap_or_else(|| Err(refused(FileRefusal::Unreadable, None)))
    }

    /// Copies a message's checked files into the folder its thread's agent starts from, in their order: refused where there
    /// is none here, or where one can't be copied, and what was copied for it goes.
    pub async fn copy(
        &self,
        thread_id: &str,
        CheckedFiles(found): CheckedFiles,
    ) -> Result<Vec<InputFile>, ActError> {
        if found.is_empty() {
            return Ok(Vec::new());
        }
        let (_, folder) = self.agent_folder_of(thread_id).await?;
        let Some(folder) = folder else {
            return Err(refused(FileRefusal::Nowhere, None));
        };
        let mut own = [0_u8; 6];
        if let Err(error) = getrandom::fill(&mut own) {
            tracing::warn!(%error, "Could not name the folder a message's files are copied to");
            return Err(refused(FileRefusal::Unreadable, None));
        }
        let own: String = own.iter().map(|byte| format!("{byte:02x}")).collect();
        let copied = on_disk(move || copy(found, &folder, &own)).await;
        copied.unwrap_or_else(|| Err(refused(FileRefusal::Unreadable, None)))
    }

    /// Reads, checks and copies the files sent with a message to a thread, in their order; refused whole where one can't be
    /// sent.
    pub async fn keep(
        &self,
        thread_id: &str,
        files: Vec<SentFile>,
    ) -> Result<Vec<InputFile>, ActError> {
        if files.is_empty() {
            return Ok(Vec::new());
        }
        let checked = self.check(thread_id, files).await?;
        self.copy(thread_id, checked).await
    }

    /// The files sent with each input, for a turn that delivers them.
    pub async fn for_turn(&self, input_ids: &[String]) -> Result<TurnFiles, ReadError> {
        if input_ids.is_empty() {
            return Ok(TurnFiles::default());
        }
        let ids = serde_json::to_string(input_ids)
            .map_err(|error| ReadError::unreadable("the inputs of a turn", error))?;
        let read = self.reads.run(Lane::Interactive, move |connection| {
            rows(
                connection,
                "SELECT user_input_id, name, kind, media_type, bytes, entries, path FROM user_input_files
      WHERE user_input_id IN (SELECT value FROM json_each(?1)) ORDER BY user_input_id, position",
                [ids],
                |row| Ok((row.get::<_, String>(0)?, file_in(row, 1)?)),
            )
        });
        let found = read.await?;
        let link = move || {
            let mut turn = TurnFiles::default();
            for (input, file) in found {
                if Path::new(&file.path).exists() {
                    turn.files.entry(input).or_default().push(linked(file));
                } else {
                    *turn.gone.entry(input).or_default() += 1;
                }
            }
            turn
        };
        // None are left out unsaid: a turn that can't read them isn't made.
        let read = on_disk(link).await;
        read.ok_or_else(|| ReadError::unreadable("the files of a turn", "their read ended early"))
    }

    /// The files the person sent with what a task was asked for, in their messages to the coordinator, for its lead's turn
    /// that delivers its brief: each copied from the coordinator's folder into the task's, under
    /// `.althar/attachments/request`, where its lead reads, once, then linked there; and how many can't be, their copy gone
    /// or the task's folder not here.
    pub async fn of_request(
        &self,
        thread_id: &str,
        task_id: &str,
    ) -> Result<(Vec<PromptFile>, usize), ReadError> {
        let task = task_id.to_owned();
        let read = self.reads.run(Lane::Interactive, move |connection| {
            rows(
                connection,
                "SELECT f.name, f.kind, f.media_type, f.bytes, f.entries, f.path FROM task_request_inputs r
      JOIN user_input_files f ON f.user_input_id = r.user_input_id
      WHERE r.task_id = ?1 ORDER BY r.position, f.position",
                [task],
                |row| file_in(row, 0),
            )
        });
        let found = read.await?;
        if found.is_empty() {
            return Ok((Vec::new(), 0));
        }
        let all = found.len();
        let (_, root) = self.agent_folder_of(thread_id).await?;
        let Some(root) = root else {
            return Ok((Vec::new(), all));
        };
        let done = on_disk(move || {
            let mut files = Vec::new();
            let mut gone = 0;
            let own = match attachments_in(&root) {
                Ok(folder) => folder.join("request"),
                Err(error) => {
                    tracing::warn!(%error, "Could not make the folder a request's files are copied to");
                    return (files, found.len());
                }
            };
            let mut taken = HashSet::new();
            for file in found {
                let target = own.join(free_name(&file.name, &mut taken));
                let there = target.exists() || {
                    let copied = copy_to(Path::new(&file.path), &target, Budget::default());
                    matches!(copied, Ok(Ok(_)))
                };
                if !there {
                    gone += 1;
                    continue;
                }
                files.push(linked(InputFile {
                    path: target.to_string_lossy().into_owned(),
                    ..file
                }));
            }
            (files, gone)
        });
        Ok(done.await.unwrap_or((Vec::new(), all)))
    }
}
