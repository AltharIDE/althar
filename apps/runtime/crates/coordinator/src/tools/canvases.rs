//! What an agent does to a project's canvases (ADR-104; packages/runtime/src/coordinator/canvases/canvases.ts): gets one into
//! its own folder, publishes one from there, opens one beside its conversation, answers the person's comments and archives
//! one. A canvas is the project's, not the task's: the coordinator and every lead in the project may do each to any of them,
//! and reviewers get and look at them. A version never changes. A publish names the version it was made on, from the copy's
//! record, and one made on a version that is no longer the latest is refused, with the latest set aside to bring the change
//! onto. Getting a canvas never overwrites a copy with edits in it. What each reads of its input, it reads as it goes.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use althar_domain::{ArtifactKind, Sensitivity, kinds};
use althar_record::rusqlite::{Connection, Row};
use althar_record::{Writing, json::Json as Kept, sql};
use althar_rt_place::worktrees::on_disk;
use althar_rt_read::canvases::comments;
use althar_rt_read::tools::canvas_input::{
    died, field, flag, is_name, name, pixels, plural, refuse, text, version as number, whose,
};
use althar_rt_store::artifacts::{About, Put, Subject, record};
use althar_rt_store::items::{At, Content, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Artifacts, ReadError, content};
use althar_rt_workers::execution as there;
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::catalog::Role;
use althar_tools::failure::Failure;
use althar_tools::registry::{Answer, Call, Handlers};
use bytes::Bytes;

use super::planner::{Planner, Planning, there};
use crate::canvases::boards::{BOARDS_ENTRY, read_boards};
use crate::canvases::changed;
use crate::canvases::files::{
    CopyFile, aside_for, aside_named, canvases_in, entry_among, holds_only, read_copy,
    version_files, write_copy,
};
use crate::canvases::kinds::{FOLDER, Manifest, NOTE, TITLE, is_copy_path, kind_of, title_from};
use crate::canvases::look::{self, drawn_of};

/// What an agent does to them.
pub(super) fn handlers<A>(planning: &Planning) -> Handlers<A> {
    let [gets, publishes, looks, opens, resolves, archives] =
        std::array::from_fn(|_| planning.clone());
    Handlers::default()
        .with("canvas_get", move |call| get(gets.clone(), call))
        .with("canvas_publish", move |call| {
            publish(publishes.clone(), call)
        })
        .with("canvas_look", move |call| look(looks.clone(), call))
        .with("canvas_open", move |call| open(opens.clone(), call))
        .with("canvas_resolve", move |call| {
            resolve(resolves.clone(), call)
        })
        .with("canvas_archive", move |call| {
            archive(archives.clone(), call)
        })
}

#[derive(Clone, Debug)]
pub(super) struct Canvas {
    pub id: String,
    pub name: String,
    title: String,
    group: Option<String>,
    archived: bool,
}

#[derive(Clone, Debug)]
pub(super) struct Version {
    pub number: i64,
    pub manifest: String,
    pub entry: String,
    kind: String,
    title: String,
    note: Option<String>,
    task_id: Option<String>,
    task_title: Option<String>,
}

impl Version {
    fn read(row: &Row<'_>) -> althar_record::rusqlite::Result<Self> {
        Ok(Self {
            number: row.get(0)?,
            manifest: row.get(1)?,
            entry: row.get(2)?,
            kind: row.get(3)?,
            title: row.get(4)?,
            note: row.get(5)?,
            task_id: row.get(6)?,
            task_title: row.get(7)?,
        })
    }

    fn by(&self) -> String {
        whose(self.task_id.is_none(), self.task_title.as_deref())
    }
}

fn canvas_named(
    connection: &Connection,
    project_id: &str,
    name: &str,
) -> Result<Option<Canvas>, ReadError> {
    first(
        connection,
        "SELECT id, name, title, group_name, archived_at FROM canvases WHERE project_id = ?1 AND name = ?2",
        [project_id, name],
        |row| {
            Ok(Canvas {
                id: row.get(0)?,
                name: row.get(1)?,
                title: row.get(2)?,
                group: row.get(3)?,
                archived: row.get::<_, Option<String>>(4)?.is_some(),
            })
        },
    )
}

/// A version of a canvas by its number, or its latest.
fn version_of(
    connection: &Connection,
    canvas_id: &str,
    number: Option<f64>,
) -> Result<Option<Version>, ReadError> {
    first(
        connection,
        "SELECT v.number, v.manifest, v.entry, v.kind, v.title, v.note, v.task_id, t.title
            FROM canvas_versions v LEFT JOIN tasks t ON t.id = v.task_id
              WHERE v.canvas_id = ?1 AND (?2 IS NULL OR v.number = ?2) ORDER BY v.number DESC LIMIT 1",
        (canvas_id, number),
        Version::read,
    )
}

/// What a copy was put there as: the canvas, its version and that version's manifest.
#[derive(Clone, Debug)]
struct Copied {
    canvas_id: String,
    version: i64,
    manifest: String,
}

fn copy_of(connection: &Connection, folder: &str, path: &str) -> Result<Option<Copied>, ReadError> {
    first(
        connection,
        "SELECT canvas_id, version, manifest FROM canvas_copies WHERE folder = ?1 AND path = ?2",
        [folder, path],
        |row| {
            Ok(Copied {
                canvas_id: row.get(0)?,
                version: row.get(1)?,
                manifest: row.get(2)?,
            })
        },
    )
}

/// The folder an agent works in, where its copies are.
struct Folder {
    folder: String,
    root: PathBuf,
}

/// Where a version was put, and what was done, in words.
struct Placed {
    path: String,
    said: String,
}

/// Whether the copy at `at` is a version just as it was put there, by its record.
fn is_untouched(artifacts: &Artifacts, at: &Path, record: &Copied) -> std::io::Result<bool> {
    let manifest = artifacts.read(&record.manifest);
    match manifest.as_deref().and_then(Manifest::read) {
        Some(manifest) => holds_only(at, &manifest),
        None => Ok(false),
    }
}

/// Which copy an agent means by `from`: the canvas's own, or one set aside beside it.
pub(super) fn copy_named(input: &Option<Json>, name: &str) -> Result<String, Failure> {
    let from = text(input, "from", 200)?.unwrap_or(name);
    let beside = from
        .strip_prefix(name)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('@'));
    if is_copy_path(from) && beside {
        return Ok(from.to_owned());
    }
    Err(refuse(format!(
        "from names a copy of {name}: {name} itself, or one set aside beside it, such as {name}@4."
    )))
}

/// Work on the disk, whose failing is Althar's own.
pub(super) async fn on_the_disk<T: Send + 'static>(
    work: impl FnOnce() -> std::io::Result<T> + Send + 'static,
) -> Result<T, Failure> {
    let done = on_disk(work).await;
    done.unwrap_or_else(|| Err(std::io::Error::other("stopped before it was done")))
        .map_err(died)
}

fn known(name: &str) -> Failure {
    refuse(format!(
        "No canvas is called {name} in this project. canvas_list lists them."
    ))
}

impl Planner {
    async fn reads<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, Failure> {
        let read = self
            .parts
            .reads
            .run(althar_rt_store::Lane::Background, read);
        read.await.map_err(died)
    }

    async fn writes<T: Send + 'static>(
        &self,
        write: impl FnOnce(&Writing<'_>) -> Result<T, ActError> + Send + 'static,
    ) -> Result<T, Failure> {
        self.parts.ledger.write(None, write).await.map_err(died)
    }

    pub(super) fn artifacts(&self) -> Artifacts {
        self.queries.reading.config.artifacts.clone()
    }

    fn canvas_actor(&self, access: &Access) -> String {
        let instance = &self.parts.instance;
        match access.role {
            Role::Coordinator => instance.coordinator_id.clone(),
            _ => instance.system_id.clone(),
        }
    }

    pub(super) async fn canvas(
        &self,
        access: &Access,
        name: &str,
    ) -> Result<Option<Canvas>, Failure> {
        let (project, name) = (access.project_id.clone(), name.to_owned());
        self.reads(move |connection| canvas_named(connection, &project, &name))
            .await
    }

    async fn known_canvas(&self, access: &Access, name: &str) -> Result<Canvas, Failure> {
        let found = self.canvas(access, name).await?;
        found.ok_or_else(|| known(name))
    }

    pub(super) async fn canvas_version(
        &self,
        canvas: &Canvas,
        number: Option<f64>,
    ) -> Result<Option<Version>, Failure> {
        let id = canvas.id.clone();
        self.reads(move |connection| version_of(connection, &id, number))
            .await
    }

    /// A version the agent names, or the latest: refused where the canvas has none of that number.
    pub(super) async fn version_for(
        &self,
        canvas: &Canvas,
        number: Option<f64>,
    ) -> Result<Version, Failure> {
        if let Some(version) = self.canvas_version(canvas, number).await? {
            return Ok(version);
        }
        let latest = self.canvas_version(canvas, None).await?;
        let number = number.map_or_else(|| "?".to_owned(), |number| number.to_string());
        Err(refuse(format!(
            "{} has no v{number}: its latest is v{}.",
            canvas.name,
            latest.map_or(0, |latest| latest.number)
        )))
    }

    /// The folder the caller works in, where its copies are: refused where it isn't on this computer.
    pub(super) async fn canvas_folder(
        &self,
        access: &Access,
    ) -> Result<(String, PathBuf), Failure> {
        let found = self.sessions.files().agent_folder_of(&access.thread_id);
        let Some(folder) = found.await.ok().and_then(|(_, folder)| folder) else {
            return Err(refuse(
                "Your folder isn’t on this computer right now, so there is nowhere to put a canvas’s files.",
            ));
        };
        let named = folder.to_string_lossy().into_owned();
        let root = on_the_disk(move || canvases_in(&folder)).await?;
        Ok((named, root))
    }

    async fn copy_record(&self, folder: &str, path: &str) -> Result<Option<Copied>, Failure> {
        let (folder, path) = (folder.to_owned(), path.to_owned());
        self.reads(move |connection| copy_of(connection, &folder, &path))
            .await
    }

    /// Whether the copy at `path` is a version of the canvas, this one where it is said, just as it was put there.
    async fn untouched(
        &self,
        at: &Folder,
        path: &str,
        canvas_id: &str,
        version: Option<i64>,
    ) -> Result<bool, Failure> {
        let Some(record) = self.copy_record(&at.folder, path).await? else {
            return Ok(false);
        };
        if record.canvas_id != canvas_id || version.is_some_and(|version| record.version != version)
        {
            return Ok(false);
        }
        let (artifacts, copy) = (self.artifacts(), at.root.join(path));
        on_the_disk(move || is_untouched(&artifacts, &copy, &record)).await
    }

    /// Writes a version's files as a copy, and that it is that version.
    async fn put_copy(
        &self,
        access: &Access,
        at: &Folder,
        path: &str,
        canvas_id: &str,
        version: &Version,
        files: Vec<CopyFile>,
    ) -> Result<(), Failure> {
        let copy = at.root.join(path);
        on_the_disk(move || write_copy(&copy, &files)).await?;
        let copied = CopyRecord::of(access, &at.folder, path, canvas_id, version);
        self.writes(move |writing| copied.keep(writing)).await
    }

    /// Puts a version's files in the caller's folder, never over edits: at `<name>/` where nothing is there or what is there is
    /// a version untouched; else beside it, at `<name>@<n>/`. What it did, in words.
    async fn put_here(
        &self,
        access: &Access,
        at: &Folder,
        canvas: &Canvas,
        version: &Version,
    ) -> Result<Placed, Failure> {
        let (artifacts, manifest) = (self.artifacts(), version.manifest.clone());
        let files = on_the_disk(move || Ok(version_files(&artifacts, &manifest))).await?;
        let Some((_, files)) = files else {
            return Err(refuse(format!(
                "v{} of {}’s files aren’t in Althar’s store on this computer.",
                version.number, canvas.name
            )));
        };
        let named = |path: &str| format!("{FOLDER}/{path}/");
        let (name, number) = (canvas.name.as_str(), version.number);
        let record = self.copy_record(&at.folder, name).await?;
        let main = at.root.join(name);
        let there = on_the_disk(move || Ok(main.exists())).await?;
        let clean = there && self.untouched(at, name, &canvas.id, None).await?;
        if !there || clean {
            let path = name.to_owned();
            let was = record.as_ref().map(|record| record.version);
            if clean && was == Some(number) {
                let said = format!(
                    "{} already holds v{number}, as it was put there.",
                    named(name)
                );
                return Ok(Placed { path, said });
            }
            self.put_copy(access, at, name, &canvas.id, version, files)
                .await?;
            let was = was.map_or_else(|| "?".to_owned(), |was| was.to_string());
            let said = match clean {
                true => format!(
                    "Put v{number} in {}, in place of v{was}, which had no edits.",
                    named(name)
                ),
                false => format!("Put v{number} in {}.", named(name)),
            };
            return Ok(Placed { path, said });
        }
        // Edits, or a folder Althar didn't put there: left alone, and the version goes beside it.
        let mut same = HashMap::new();
        for n in 1..1000 {
            let path = aside_named(name, number, n);
            let beside = at.root.join(&path);
            if !on_the_disk(move || Ok(beside.exists())).await? {
                break;
            }
            let untouched = self.untouched(at, &path, &canvas.id, Some(number)).await?;
            same.insert(path, untouched);
        }
        let (root, of) = (at.root.clone(), name.to_owned());
        let aside = on_the_disk(move || {
            Ok(aside_for(&root, &of, number, |path| {
                same.get(path) == Some(&true)
            }))
        });
        let (path, reuse) = aside.await?;
        if !reuse {
            self.put_copy(access, at, &path, &canvas.id, version, files)
                .await?;
        }
        let base = match record.filter(|record| record.canvas_id == canvas.id) {
            None => "with no record of which version it came from".to_owned(),
            Some(record) => format!("made on v{}", record.version),
        };
        let now = if reuse { "already" } else { "now" };
        let said = format!(
            "{} has edits ({base}), so it was left as it is, and v{number} is {now} beside it in {}.",
            named(name),
            named(&path)
        );
        Ok(Placed { path, said })
    }

    /// Puts a version's files in the caller's folder, here ([`Self::put_here`]) and, for a task on a worker, there.
    async fn place_canvas(
        &self,
        access: &Access,
        canvas: &Canvas,
        version: &Version,
    ) -> Result<Placed, Failure> {
        let (folder, root) = self.canvas_folder(access).await?;
        let at = Folder { folder, root };
        let placed = self.put_here(access, &at, canvas, version).await?;
        self.put_there(access, &at.folder, &placed.path, version)
            .await?;
        Ok(placed)
    }

    /// On a task whose folder is on a worker, a version put here goes to its lead's folder there too, with the `.gitignore` that
    /// keeps it out of the lead's commits: its lead changes it there, and its checkpoints bring it back to publish. Nothing where
    /// the task works here.
    async fn put_there(
        &self,
        access: &Access,
        folder: &str,
        path: &str,
        version: &Version,
    ) -> Result<(), Failure> {
        let Some(task_id) = access.task_id.clone() else {
            return Ok(());
        };
        let Some(worker_id) = self.work_back.worker_of(&task_id).await.map_err(died)? else {
            return Ok(());
        };
        let (artifacts, manifest) = (self.artifacts(), version.manifest.clone());
        let files = on_the_disk(move || Ok(version_files(&artifacts, &manifest))).await?;
        let Some((_, files)) = files else {
            return Ok(());
        };
        // A task of several repositories keeps its canvases above them, in its lead's own folder there, which no checkout carries:
        // they go there as they are put here, and come back with its checkpoints (`althar_rt_workers::folder::canvases`).
        let worktrees = self.reads(move |connection| {
            let its = "SELECT path FROM folders WHERE task_id = ?1 AND access = 'write' AND state = 'ready' ORDER BY rowid";
            let mut listing = connection.prepare_cached(its)?;
            let listed = listing.query_map([&task_id], |row| row.get::<_, String>(0))?;
            Ok(listed.collect::<Result<Vec<_>, _>>()?)
        });
        let worktrees = worktrees.await?;
        let several = worktrees.len() > 1;
        let worktree = worktrees.first().filter(|_| several);
        let ignored = (format!("{FOLDER}/.gitignore"), Bytes::from_static(b"*\n"));
        let files = files.into_iter().map(|file| {
            let named = format!("{FOLDER}/{path}/{}", file.path);
            (named, Bytes::from(file.bytes))
        });
        let at = there::At {
            worker_id: &worker_id,
            project_id: &access.project_id,
            worktree: worktree.map_or(folder, String::as_str),
        };
        let files = std::iter::once(ignored).chain(files).collect();
        let put = self.workers.puts_files(at, files, several).await;
        put.map_err(|error| {
            refuse(format!(
                "The version is on the workspace, but not in your folder on the worker: {error}"
            ))
        })
    }
}

/// Which version a copy is of, and who has it.
struct CopyRecord {
    folder: String,
    path: String,
    canvas_id: String,
    version: i64,
    manifest: String,
    thread_id: String,
    task_id: Option<String>,
}

impl CopyRecord {
    fn of(access: &Access, folder: &str, path: &str, canvas_id: &str, version: &Version) -> Self {
        Self {
            folder: folder.to_owned(),
            path: path.to_owned(),
            canvas_id: canvas_id.to_owned(),
            version: version.number,
            manifest: version.manifest.clone(),
            thread_id: access.thread_id.clone(),
            task_id: access.task_id.clone(),
        }
    }

    fn keep(&self, writing: &Writing<'_>) -> Result<(), ActError> {
        writing.run(
            sql!(
                "INSERT INTO canvas_copies (folder, path, canvas_id, version, manifest, thread_id, task_id, updated_at)
              VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
              ON CONFLICT (folder, path) DO UPDATE SET canvas_id = excluded.canvas_id, version = excluded.version, manifest = excluded.manifest,
                thread_id = excluded.thread_id, task_id = excluded.task_id, updated_at = excluded.updated_at"
            ),
            (
                &self.folder,
                &self.path,
                &self.canvas_id,
                self.version,
                &self.manifest,
                &self.thread_id,
                &self.task_id,
                writing.timestamp()?,
            ),
        )?;
        Ok(())
    }
}

/// A version of a canvas in its caller's thread, as it was published or opened.
fn posted(canvas: &Canvas, version: &Version, action: &str, open: bool) -> Content {
    content!(Canvas;
        "canvasId" => canvas.id.as_str(),
        "name" => canvas.name.as_str(),
        "title" => version.title.as_str(),
        "canvasKind" => version.kind.as_str(),
        "entry" => version.entry.as_str(),
        "version" => version.number,
        "note" => version.note.clone(),
        "action" => action,
        "open" => open,
    )
}

/// `canvas_get`.
async fn get(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let (planner, access) = (planning.get()?, call.access);
    let canvas = planner
        .known_canvas(&access, &name(&call.input, "name")?)
        .await?;
    let version = planner
        .version_for(&canvas, number(&call.input, "version")?)
        .await?;
    let placed = planner.place_canvas(&access, &canvas, &version).await?;
    let id = canvas.id.clone();
    let comments = planner.reads(move |connection| comments(connection, &id));
    let open = comments.await?;
    let open = open.iter().filter(|one| one["resolved"].is_null()).count();
    let from = match placed.path == canvas.name {
        true => String::new(),
        false => format!(" and from {}", placed.path),
    };
    let comments = match open {
        0 => "It has no open comments.".to_owned(),
        open => format!(
            "It has {}; canvas_read shows them.",
            plural(open as f64, "open comment", "open comments")
        ),
    };
    Ok(Answer::Text(format!(
        "{} Its entry is {} ({}).\nEdit the files there with your own tools, then canvas_publish with name {}{from}; it is published on v{}.\n{comments}",
        placed.said, version.entry, version.kind, canvas.name, version.number
    )))
}

/// What a version is published as.
struct Publishing {
    name: String,
    title: Option<String>,
    note: Option<String>,
    group: Option<String>,
    kind: &'static str,
    manifest: Manifest,
    put: Put,
    /// The version it was made on.
    base: Option<i64>,
    /// The latest before it, by its title.
    before: Option<String>,
    actor_id: String,
    access: Access,
    folder: String,
    from: String,
}

impl Publishing {
    /// Keeps it; none where another agent published the same canvas meanwhile.
    fn keep(self, writing: &Writing<'_>) -> Result<Option<(Canvas, Version)>, ActError> {
        let at = writing.timestamp()?;
        let project = self.access.project_id.as_str();
        let named = |writing: &Writing<'_>| {
            writing.read(|connection| {
                Ok::<_, ActError>(canvas_named(connection, project, &self.name)?)
            })
        };
        let latest = |writing: &Writing<'_>, id: &str| {
            writing.read(|connection| Ok::<_, ActError>(version_of(connection, id, None)?))
        };
        let row: Option<Canvas> = match named(writing)? {
            None => {
                let id = writing.id::<kinds::Canvas>()?;
                let title = self.title.clone().unwrap_or_else(|| title_from(&self.name));
                writing.run(
                    sql!(
                        "INSERT INTO canvases (id, project_id, name, title, kind, group_name, created_by_actor_id, created_at)
                    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)"
                    ),
                    (
                        id,
                        project,
                        &self.name,
                        title,
                        self.kind,
                        &self.group,
                        &self.actor_id,
                        &at,
                    ),
                )?;
                named(writing)?
            }
            Some(row) => {
                let current: Option<Version> = latest(writing, &row.id)?;
                // Another publish came first, inside the moment between the check and this.
                if let Some(current) = &current
                    && Some(current.number) != self.base
                {
                    return Ok(None);
                }
                let title = (self.title.clone())
                    .or(current.map(|current| current.title))
                    .unwrap_or_else(|| row.title.clone());
                writing.run(
                    sql!(
                        "UPDATE canvases SET title = ?1, kind = ?2,
                    group_name = ?3, archived_at = NULL, archived_by_actor_id = NULL WHERE id = ?4"
                    ),
                    (
                        title,
                        self.kind,
                        self.group.as_ref().or(row.group.as_ref()),
                        &row.id,
                    ),
                )?;
                Some(row)
            }
        };
        let Some(row) = row else {
            return Ok(None);
        };
        let last: Option<Version> = latest(writing, &row.id)?;
        let number = last.map_or(0, |last| last.number) + 1;
        let entry = self.manifest.entry.as_str();
        let drawn = self.manifest.files.iter().find(|file| file.path == entry);
        let title = (self.title.as_ref())
            .or(self.before.as_ref())
            .unwrap_or(&row.title);
        let bytes: f64 = self.manifest.files.iter().map(|file| file.size).sum();
        writing.run(
            sql!(
                "INSERT INTO canvas_versions (canvas_id, number, base, manifest, entry, entry_sha256, kind, title, note, files, bytes, actor_id, thread_id, task_id, session_id, created_at)
                  VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)"
            ),
            (
                &row.id,
                number,
                self.base,
                &self.put.sha256,
                entry,
                drawn.map_or("", |file| file.sha256.as_str()),
                self.kind,
                title,
                &self.note,
                self.manifest.files.len() as i64,
                bytes as i64,
                &self.actor_id,
                &self.access.thread_id,
                &self.access.task_id,
                &self.access.session_id,
                &at,
            ),
        )?;
        // A chat drawing a new artifact takes the first canvas it publishes as its own (ADR-104, "Talking to an artifact").
        if let Some(task_id) = &self.access.task_id {
            writing.run(
                sql!(
                    "UPDATE tasks SET artifact_canvas_id = ?1
                    WHERE id = ?2 AND artifact_chat = 1 AND artifact_canvas_id IS NULL"
                ),
                [&row.id, task_id],
            )?;
        }
        let id = format!("{}:{number}", row.id);
        let about = |media_type: &str, subject| About {
            project_id: project.to_owned(),
            media_type: media_type.to_owned(),
            kind: ArtifactKind::Canvas,
            sensitivity: Sensitivity::MayContainSecrets,
            subject,
        };
        for file in &self.manifest.files {
            let put = Put {
                sha256: file.sha256.clone(),
                size: file.size as usize,
            };
            let subject = Subject::CanvasFile(id.clone());
            record(writing, &put, &about(&file.media_type, subject))?;
        }
        let subject = Subject::CanvasManifest(id);
        record(writing, &self.put, &about("application/json", subject))?;
        let version = writing.read(|connection| {
            Ok::<_, ActError>(version_of(connection, &row.id, Some(number as f64))?)
        })?;
        let Some(version) = version else {
            return Ok(None);
        };
        CopyRecord::of(&self.access, &self.folder, &self.from, &row.id, &version).keep(writing)?;
        changed(writing, project, &row.id)?;
        Ok(Some((row, version)))
    }
}

/// A later version, published by an artifact's own chat, arrives in the thread that started the artifact, as an item of its own
/// (ADR-104, "An artifact in the thread that started it"); the first is the started item's, which shows the latest. An
/// artifact started from its project's Artifacts has no such thread.
fn arrive(
    writing: &Writing<'_>,
    task_id: &str,
    canvas_id: &str,
    version: &Version,
) -> Result<(), ActError> {
    let started = writing.read(|connection| {
        let found = first(
            connection,
            "SELECT i.project_id, i.thread_id, i.content FROM thread_items i JOIN tasks k ON k.id = ?1
            WHERE k.artifact_chat = 1 AND k.artifact_canvas_id = ?2 AND i.kind = 'artifact'
              AND i.subject_id = k.id AND json_extract(i.content, '$.version') IS NULL
            ORDER BY i.sequence LIMIT 1",
            [task_id, canvas_id],
            |row| {
                let (project, thread): (String, String) = (row.get(0)?, row.get(1)?);
                Ok((project, thread, row.get::<_, String>(2)?))
            },
        );
        found.map_err(ActError::from)
    })?;
    let Some((project_id, thread_id, kept)) = started else {
        return Ok(());
    };
    let kept = Kept::parse(&kept).unwrap_or(Kept::Null);
    let of = |name: &str| kept.text_of(name).unwrap_or_default().to_owned();
    let content = content!(Artifact;
        "taskId" => of("taskId"),
        "threadId" => of("threadId"),
        "projectId" => of("projectId"),
        "title" => version.title.as_str(),
        "version" => version.number,
    );
    add_item(writing, &At::of(&project_id, &thread_id), &content)?;
    Ok(())
}

/// `canvas_publish`.
async fn publish(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let planner = planning.get()?;
    let (input, access) = (&call.input, &call.access);
    let name = name(input, "name")?;
    let from = copy_named(input, &name)?;
    let given = text(input, "entry", 500)?;
    let title = text(input, "title", TITLE)?.map(str::to_owned);
    let note = text(input, "note", NOTE)?.map(str::to_owned);
    let group = text(input, "group", 200)?.map(str::to_owned);
    if let Some(group) = group.as_deref().filter(|group| !is_name(group)) {
        return Err(refuse(format!(
            "{group} isn’t a group’s name: lowercase words and hyphens, such as login-directions."
        )));
    }
    let open = flag(input, "open", true)?;
    let (folder, root) = planner.canvas_folder(access).await?;
    let copy = root.join(&from);
    let at = copy.clone();
    let files = on_the_disk(move || read_copy(&at)).await?;
    let files = files.map_err(|why| {
        refuse(format!(
            "{FOLDER}/{from}/ in your folder ({}) can’t be published: {why}",
            copy.display()
        ))
    })?;
    let canvas = planner.canvas(access, &name).await?;
    let latest = match &canvas {
        None => None,
        Some(canvas) => planner.canvas_version(canvas, None).await?,
    };
    let last = latest.as_ref().map(|latest| latest.entry.as_str());
    let entry = given.map(str::to_owned).or(entry_among(&files, last));
    let Some(entry) = entry else {
        return Err(refuse(
            "Say which file is drawn first, with entry, such as index.html or README.md.",
        ));
    };
    let Some(drawn) = files.iter().find(|file| file.path == entry) else {
        return Err(refuse(format!("{entry} isn’t in {FOLDER}/{from}/.")));
    };
    let Some(kind) = kind_of(&entry) else {
        return Err(refuse(format!(
            "{entry} can’t be drawn: a canvas starts from a .md, .mmd, .svg, .html or picture file, from a .pdf, .docx, .xlsx, .pptx, .ipynb, .csv, video or audio file, or from {BOARDS_ENTRY} for boards."
        )));
    };
    if kind == "boards" {
        let paths: HashSet<&str> = files.iter().map(|file| file.path.as_str()).collect();
        let words = althar_rt_store::artifacts::text_of(drawn.bytes.clone());
        read_boards(&words, |path| paths.contains(path)).map_err(|why| {
            refuse(format!(
                "{FOLDER}/{from}/{entry} can’t be drawn: {why} Nothing was published."
            ))
        })?;
    }
    // The version it was made on: the agent's word, else the copy's record.
    let record = planner.copy_record(&folder, &from).await?;
    let its = canvas.as_ref().map(|canvas| canvas.id.as_str());
    let its = record.filter(|record| Some(record.canvas_id.as_str()) == its);
    let base = number(input, "base")?.or(its.map(|record| record.version as f64));
    if let (Some(canvas), Some(latest)) = (&canvas, &latest) {
        let Some(base) = base else {
            return Err(refuse(format!(
                "{name} is a canvas already, at v{}. canvas_get it first, change its files, and publish again; nothing was published.",
                latest.number
            )));
        };
        if base != latest.number as f64 {
            let placed = planner.place_canvas(access, canvas, latest).await?;
            let note = (latest.note.as_ref()).map_or(String::new(), |note| format!(" (“{note}”)"));
            return Err(refuse(format!(
                "Not published: your copy was made on v{base}, and {} has published v{} since{note}. {} Bring your change onto it there, then publish again with from {}.",
                latest.by(),
                latest.number,
                placed.said,
                placed.path
            )));
        }
    }
    let manifest = Manifest::of(&entry, &files);
    let written = manifest.bytes();
    let artifacts = planner.artifacts();
    if let Some(latest) = &latest {
        let (kept, before) = (artifacts.clone(), latest.manifest.clone());
        let before = on_the_disk(move || Ok(kept.read(&before))).await?;
        let titled = title.as_ref().is_none_or(|title| *title == latest.title);
        if before.as_ref() == Some(&written) && titled && group.is_none() {
            return Ok(Answer::Text(format!(
                "Nothing changed since v{}, so nothing was published.",
                latest.number
            )));
        }
    }
    // The bytes go into the store before the transaction: no I/O inside it.
    let count = files.len();
    let unkept = || refuse("Althar couldn’t keep the canvas’s files on this computer.");
    for file in files {
        artifacts.put(file.bytes).await.ok_or_else(unkept)?;
    }
    let put = artifacts.put(written).await.ok_or_else(unkept)?;
    let publishing = Publishing {
        name: name.clone(),
        title,
        note,
        group,
        kind,
        manifest,
        put,
        base: base.map(|base| base as i64),
        before: latest.map(|latest| latest.title),
        actor_id: planner.canvas_actor(access),
        access: access.clone(),
        folder,
        from: from.clone(),
    };
    let done = planner.writes(move |writing| publishing.keep(writing));
    let Some((canvas, version)) = done.await? else {
        return Err(refuse(format!(
            "Not published: another agent published {name} at the same moment. canvas_get it again and bring your change onto it."
        )));
    };
    planner.saves.published(&canvas.id);
    let number = version.number;
    let said = format!(
        "Published {name} v{number}{}: {}, {}, drawn from {entry} ({kind}). {} Your copy in {FOLDER}/{from}/ is now v{number}: change it and publish again to make v{}.",
        match (number, base) {
            (1, _) => ", a new canvas of the project’s".to_owned(),
            (_, base) => format!(
                " on v{}",
                base.map_or("null".to_owned(), |base| base.to_string())
            ),
        },
        version.title,
        plural(count as f64, "file", "files"),
        match open {
            true => "It opens beside your conversation; every lead and the coordinator can get it.",
            false => "Every lead and the coordinator can get it.",
        },
        number + 1
    );
    let (here, task_id) = (
        At::of(&access.project_id, &access.thread_id),
        access.task_id.clone(),
    );
    let content = posted(&canvas, &version, "published", open);
    let posting = planner.writes(move |writing| add_item(writing, &here, &content).map(drop));
    posting.await?;
    if let Some(task_id) = task_id.filter(|_| number >= 2) {
        let arriving =
            planner.writes(move |writing| arrive(writing, &task_id, &canvas.id, &version));
        arriving.await?;
    }
    Ok(Answer::Text(said))
}

/// `canvas_look`: a version published, from the store; else the copy in the caller's folder, as it stands, published or not.
async fn look(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let planner = planning.get()?;
    let draws = there(
        &planner.draws,
        "This Althar can’t draw a canvas: only the desktop app draws pages.",
    )?;
    let (input, access) = (&call.input, &call.access);
    let name = name(input, "name")?;
    let asked = number(input, "version")?;
    let from = copy_named(input, &name)?;
    let canvas = planner.canvas(access, &name).await?;
    let (files, entry, words) = if asked.is_some() {
        let canvas = canvas.ok_or_else(|| known(&name))?;
        let version = planner.version_for(&canvas, asked).await?;
        let (artifacts, manifest) = (planner.artifacts(), version.manifest);
        let files = on_the_disk(move || Ok(version_files(&artifacts, &manifest))).await?;
        let Some((_, files)) = files else {
            return Err(refuse(format!(
                "v{} of {name}’s files aren’t in Althar’s store on this computer.",
                version.number
            )));
        };
        let words = format!("v{} of {name}", version.number);
        (files, Some(version.entry), words)
    } else {
        let (_, root) = planner.canvas_folder(access).await?;
        let copy = root.join(&from);
        let at = copy.clone();
        let files = on_the_disk(move || read_copy(&at)).await?;
        let files = files.map_err(|why| {
            let or = match &canvas {
                None => "",
                Some(_) => " Give version to draw one published, or canvas_get it.",
            };
            refuse(format!(
                "{FOLDER}/{from}/ in your folder ({}) can’t be drawn: {why}{or}",
                copy.display()
            ))
        })?;
        let latest = match &canvas {
            None => None,
            Some(canvas) => planner.canvas_version(canvas, None).await?,
        };
        let given = text(input, "entry", 500)?.map(str::to_owned);
        let latest = latest.as_ref().map(|latest| latest.entry.as_str());
        let entry = given.or_else(|| entry_among(&files, latest));
        (files, entry, format!("your copy in {FOLDER}/{from}/"))
    };
    let (width, height) = (pixels(input, "width")?, pixels(input, "height")?);
    let said = |key, longest| Ok::<_, Failure>(text(input, key, longest)?.map(str::to_owned));
    let asked = look::Asked {
        page: said("page", 200)?,
        board: said("board", 200)?,
        file: said("file", 500)?.map(|file| {
            let bare = file.strip_prefix('.').unwrap_or(&file);
            bare.strip_prefix('/').unwrap_or(&file).to_owned()
        }),
        width,
        height,
        full_page: flag(input, "full_page", false)?,
    };
    let drawn = drawn_of(&files, entry.as_deref(), &asked).map_err(refuse)?;
    let taken = look::look(draws, files, entry, &drawn).await;
    let taken = taken.map_err(|why| refuse(format!("Althar couldn’t draw it: {why}")))?;
    let what = match &drawn.board {
        None => drawn.file.clone(),
        Some((page, board)) => format!("the board {board} on {page} ({})", drawn.file),
    };
    let whole = if drawn.full_page {
        ", the whole page"
    } else {
        ""
    };
    let scaled = match taken.width < drawn.width {
        true => format!(
            ", scaled down to fit (at most {}×{})",
            look::FIT.0,
            look::FIT.1
        ),
        false => ", at 1×".to_owned(),
    };
    let others = drawn.others.as_ref();
    let others = others.map_or(String::new(), |others| {
        format!(" Its pages and boards: {others}.")
    });
    Ok(Answer::Picture {
        text: format!(
            "{words}, {what}, drawn headless at {}×{}{whole}: {}×{} pixels{scaled}.{others}",
            drawn.width, drawn.height, taken.width, taken.height
        ),
        data: taken.png,
        mime_type: "image/png".to_owned(),
    })
}

/// `canvas_open`.
async fn open(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let (planner, access) = (planning.get()?, call.access);
    let canvas = planner
        .known_canvas(&access, &name(&call.input, "name")?)
        .await?;
    let version = planner
        .version_for(&canvas, number(&call.input, "version")?)
        .await?;
    let content = posted(&canvas, &version, "opened", true);
    let at = At::of(&access.project_id, &access.thread_id);
    let posting = planner.writes(move |writing| add_item(writing, &at, &content).map(drop));
    posting.await?;
    Ok(Answer::Text(format!(
        "{} v{} opens beside your conversation, in each window that shows it.",
        canvas.name, version.number
    )))
}

/// A comment's id, as `canvas_read` shows it.
fn comment_id(one: &Json) -> Option<String> {
    let id = althar_kit::js::trim(one.text()?);
    let digits = id.strip_prefix("ccm_")?;
    let hex = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
    (digits.len() == 32 && digits.bytes().all(hex)).then(|| id.to_owned())
}

/// `canvas_resolve`.
async fn resolve(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let (planner, access) = (planning.get()?, call.access);
    let canvas = planner
        .known_canvas(&access, &name(&call.input, "name")?)
        .await?;
    let given = match field(&call.input, "comments") {
        Some(Json::Array(given)) if (1..=100).contains(&given.len()) => given,
        _ => {
            return Err(refuse(
                "Give comments: the ids canvas_read shows, such as ccm_…, at most 100.",
            ));
        }
    };
    let ids: Option<Vec<String>> = given.iter().map(comment_id).collect();
    let ids =
        ids.ok_or_else(|| refuse("Each of comments is an id canvas_read shows, such as ccm_…."))?;
    let by = match number(&call.input, "version")? {
        Some(by) => Some(by),
        None => {
            let latest = planner.canvas_version(&canvas, None).await?;
            latest.map(|latest| latest.number as f64)
        }
    };
    if let Some(by) = by
        && planner.canvas_version(&canvas, Some(by)).await?.is_none()
    {
        return Err(refuse(format!("{} has no v{by}.", canvas.name)));
    }
    let note = text(&call.input, "note", NOTE)?.map(str::to_owned);
    let actor = planner.canvas_actor(&access);
    let (count, canvas_id) = (ids.len(), canvas.id.clone());
    let resolving = planner.writes(move |writing| {
        let at = writing.timestamp()?;
        // Each looked for before any is marked: where one isn't there, nothing is.
        for id in &ids {
            let there: Option<i64> = writing.read(|connection| {
                let there = first(
                    connection,
                    "SELECT 1 FROM canvas_comments WHERE id = ?1 AND canvas_id = ?2",
                    [id, &canvas_id],
                    |row| row.get(0),
                );
                there.map_err(ActError::from)
            })?;
            if there.is_none() {
                return Ok(Some(id.clone()));
            }
        }
        for id in ids {
            writing.run(
                sql!(
                    "INSERT INTO canvas_resolutions (comment_id, sequence, resolved, by_version, note, actor_id, session_id, created_at)
                    VALUES (?1, (SELECT coalesce(max(sequence), 0) + 1 FROM canvas_resolutions WHERE comment_id = ?1), 1, ?2, ?3, ?4, ?5, ?6)"
                ),
                (
                    &id,
                    by.map(|by| by as i64),
                    &note,
                    &actor,
                    &access.session_id,
                    &at,
                ),
            )?;
        }
        changed(writing, &access.project_id, &canvas_id)?;
        Ok(None)
    });
    if let Some(missing) = resolving.await? {
        return Err(refuse(format!(
            "{missing} isn’t a comment on {}; nothing was marked.",
            canvas.name
        )));
    }
    let by = by.map_or(String::new(), |by| format!(" by v{by}"));
    Ok(Answer::Text(format!(
        "Marked {} on {} as answered{by}.",
        plural(count as f64, "comment", "comments"),
        canvas.name
    )))
}

/// `canvas_archive`.
async fn archive(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let (planner, access) = (planning.get()?, call.access);
    let canvas = planner
        .known_canvas(&access, &name(&call.input, "name")?)
        .await?;
    if canvas.archived {
        return Ok(Answer::Text(format!(
            "{} is archived already.",
            canvas.name
        )));
    }
    let actor = planner.canvas_actor(&access);
    let archiving = planner.writes(move |writing| {
        let at = writing.timestamp()?;
        writing.run(
            sql!("UPDATE canvases SET archived_at = ?1, archived_by_actor_id = ?2 WHERE id = ?3"),
            (at, actor, &canvas.id),
        )?;
        changed(writing, &access.project_id, &canvas.id)?;
        Ok(canvas.name)
    });
    let name = archiving.await?;
    Ok(Answer::Text(format!(
        "Archived {name}: it is out of the project’s list, and its versions are kept. Publishing it again brings it back."
    )))
}
