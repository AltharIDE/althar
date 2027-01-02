//! A project's artifacts saved to a repository of its own (packages/runtime/src/coordinator/canvases/canvasSaves.ts): a canvas
//! goes to a folder there, in a pull request of its own or straight to the default branch, as the person asks, and each
//! version after it where it is followed. What is asked is kept first and answered at once; the commit follows, one save of a
//! canvas at a time and one of a repository at a time, and the canvas says how it went. One that Althar's closing cut short
//! goes on as it next starts.

use std::path::Path;
use std::sync::Arc;

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::{ChangeRequest, NewChange};
use althar_git::Git;
use althar_git::remotes::Push;
use althar_kit::background::{Background, KeyedLock, Scope};
use althar_kit::files::TaskRoot;
use althar_record::json::Json;
use althar_record::rusqlite::{Connection, OptionalExtension as _, Row};
use althar_record::{Ledger, Writing, fields, sql};
use althar_rt_place::code_hosts::credit::credited_message;
use althar_rt_place::connections::Connections;
use althar_rt_place::settings;
use althar_rt_place::worktrees::on_disk;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Artifacts, Instance, Lane, ReadError, Reads};
use althar_rt_workflow::outward::{Action, Outside};
use serde::Deserialize;

use super::files::version_files;
use super::git::{
    Fault, Remote, Wrote, commit, empty_start, in_a_worktree, is_empty, refuse, remote_for_save,
    stage,
};
use super::{Home, changed, put_home, random_id, safe};

/// Told that a project's code host moved, as Althar saw.
pub type HostMoved = Arc<dyn Fn(&str) + Send + Sync>;

/// What saves stand on.
pub struct Parts {
    pub ledger: Ledger,
    pub reads: Reads,
    pub instance: Instance,
    pub launch_id: String,
    pub artifacts: Artifacts,
    pub connections: Connections,
    pub git: Git,
    pub worktree_root: TaskRoot,
    pub host_moved: HostMoved,
    pub background: Background,
    pub scope: Scope,
}

struct Shared {
    parts: Parts,
    outside: Outside,
    /// One save of a canvas at a time, and one of a repository.
    canvases: KeyedLock,
    checkouts: KeyedLock,
}

/// The project's canvases as they are saved. Cloning it shares it.
#[derive(Clone)]
pub struct CanvasSaves(Arc<Shared>);

/// Where the person asks for a canvas to be saved.
#[derive(Clone, Debug)]
pub struct Asked {
    pub canvas_id: String,
    pub repository_id: String,
    /// Its folder there, with or without its slash at the end.
    pub path: String,
    pub how: &'static str,
    pub follow: bool,
    /// The folder it is in is the project's place for artifacts from now on.
    pub make_home: bool,
}

#[derive(Clone, Debug)]
struct Canvas {
    id: String,
    project_id: String,
    name: String,
    latest: Option<i64>,
}

/// A save as its row has it.
#[derive(Clone, Debug)]
struct Save {
    repository_id: String,
    repository: String,
    path: String,
    how: String,
    /// The first save's own, so a save meanwhile stopped and begun again isn't taken for it.
    tracking: String,
    /// This one's own: another takes its place as it is asked for.
    request: String,
    next_version: i64,
    published: Option<String>,
    state: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Pull {
    number: f64,
    url: String,
}

/// What a canvas's last save left in its repository.
#[derive(Clone, Debug, Deserialize)]
struct Published {
    #[serde(rename = "repositoryId")]
    repository_id: String,
    path: String,
    how: String,
    version: f64,
    commit: String,
    #[serde(rename = "pullRequest")]
    pull_request: Option<Pull>,
}

struct Version {
    title: String,
    manifest: String,
}

fn canvas_of(connection: &Connection, canvas_id: &str) -> Result<Canvas, ReadError> {
    let found = first(
        connection,
        "SELECT id, project_id, name,
        (SELECT max(number) FROM canvas_versions WHERE canvas_id = c.id) AS latest FROM canvases c WHERE id = ?1",
        [canvas_id],
        |row| {
            Ok(Canvas {
                id: row.get(0)?,
                project_id: row.get(1)?,
                name: row.get(2)?,
                latest: row.get(3)?,
            })
        },
    )?;
    found.ok_or_else(|| ReadError::not_found("canvas", canvas_id))
}

fn canvas_in(writing: &Writing<'_>, canvas_id: &str) -> Result<Canvas, ActError> {
    writing.read(|connection| Ok(canvas_of(connection, canvas_id)?))
}

fn save_of(connection: &Connection, canvas_id: &str) -> Result<Option<Save>, ReadError> {
    first(
        connection,
        "SELECT s.repository_id, b.display_name AS repository, s.path, s.how, s.tracking, s.request, s.next_version, s.published,
          s.state FROM canvas_saves s
        JOIN repository_bindings b ON b.id = s.repository_id WHERE s.canvas_id = ?1",
        [canvas_id],
        |row: &Row<'_>| {
            Ok(Save {
                repository_id: row.get(0)?,
                repository: row.get(1)?,
                path: row.get(2)?,
                how: row.get(3)?,
                tracking: row.get(4)?,
                request: row.get(5)?,
                next_version: row.get(6)?,
                published: row.get(7)?,
                state: row.get(8)?,
            })
        },
    )
}

/// Its last save, where it had one.
fn published_of(save: &Save) -> Result<Option<Published>, Fault> {
    let read = save.published.as_deref().map(serde_json::from_str);
    read.transpose()
        .map_err(|error| Fault::Other(error.to_string()))
}

fn version_of(
    connection: &Connection,
    canvas_id: &str,
    number: f64,
) -> Result<Option<Version>, ReadError> {
    first(
        connection,
        "SELECT title, manifest FROM canvas_versions WHERE canvas_id = ?1 AND number = ?2",
        (canvas_id, number),
        |row| {
            Ok(Version {
                title: row.get(0)?,
                manifest: row.get(1)?,
            })
        },
    )
}

/// Whether a save asked for still stands: another may have taken its place, or the person stopped it.
fn still_wanted(connection: &Connection, canvas_id: &str, request: &str) -> Result<(), ActError> {
    match save_of(connection, canvas_id)? {
        Some(current) if current.request == request => Ok(()),
        _ => Err(refused("This save was replaced.")),
    }
}

/// Refused as the TypeScript's `ToolRefused` is, in words.
fn refused(words: impl Into<String>) -> ActError {
    ReadError::Refused {
        by: "ToolRefused",
        words: words.into(),
    }
    .into()
}

/// Why a save can't make a pull request in a repository with no commits yet, and what will work: saving its first version
/// straight to the default branch.
pub(super) fn empty_for_pull_request(name: &str) -> String {
    format!(
        "{name} has no commits yet, so there’s nothing for a pull request to go into. Choose “Straight to its default branch” in Settings to save this first version, then try again."
    )
}

/// Why a save can't make the first commit where git can't tell which branch the repository starts on, and what will work.
pub(super) fn unknown_start(name: &str) -> String {
    format!(
        "{name} has no commits yet, and git can’t tell which branch it starts on. Push a first commit to it from your checkout, or connect its code host in Settings, then try again."
    )
}

/// The line a pull request Althar asks to open for a save carries in its description, hidden where the host draws it: a fresh
/// one each time it asks, kept in that asking's receipt, so the one that asking opened is told from any other.
fn mark_of(mark: &str) -> String {
    format!("<!-- althar:artifact-save {mark} -->")
}

/// A folder without its slash at the end.
fn folder_path(path: &str) -> &str {
    path.strip_suffix('/').unwrap_or(path)
}

/// The key of asking the host to open the pull request for a save's commit: the same commit asks the same.
fn open_key(canvas: &Canvas, save: &Save, commit: &str) -> String {
    format!(
        "open_change:canvas:{}:{}:{commit}",
        canvas.id, save.repository_id
    )
}

impl CanvasSaves {
    pub fn new(parts: Parts) -> Self {
        let outside = Outside {
            ledger: parts.ledger.clone(),
            launch_id: parts.launch_id.clone(),
            system_id: parts.instance.system_id.clone(),
        };
        Self(Arc::new(Shared {
            parts,
            outside,
            canvases: KeyedLock::default(),
            checkouts: KeyedLock::default(),
        }))
    }

    /// Goes on with what Althar's closing cut short: a publish, and the save in its background. The versions kept to save let
    /// several published in quick succession go in order.
    pub fn begin(&self) {
        let (saves, parts) = (self.clone(), &self.0.parts);
        let resuming = async move {
            if let Err(error) = saves.resume().await {
                tracing::warn!(%error, "Could not resume canvas saves");
            }
        };
        (parts.background).fork("CanvasSaves.resume", &parts.scope, resuming);
    }

    async fn resume(&self) -> Result<(), ActError> {
        let left = self.0.read(|connection| {
            rows(
                connection,
                "SELECT canvas_id, state FROM canvas_saves WHERE state = 'saving' OR follow = 1",
                [],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
        });
        for (canvas_id, state) in left.await? {
            self.follow(&canvas_id).await?;
            if state == "saving" {
                self.start(&canvas_id);
            }
        }
        Ok(())
    }

    /// Saves a canvas's latest version where it is asked to go, or moves it there: kept, and done in the background.
    pub async fn save(&self, asked: Asked) -> Result<(), ActError> {
        let path = folder_path(&asked.path).to_owned();
        if !safe(&path) {
            return Err(refused(
                "Pick a folder of its own inside the repository for this canvas.",
            ));
        }
        let request = random_id().map_err(|error| refused(error.to_string()))?;
        let instance = self.0.parts.instance.clone();
        let canvas_id = asked.canvas_id.clone();
        let kept = self.0.parts.ledger.write(None, move |writing| {
            let canvas = writing.read(|connection| {
                let canvas = canvas_of(connection, &asked.canvas_id)?;
                super::repository_of(
                    connection,
                    &instance,
                    &canvas.project_id,
                    &asked.repository_id,
                )?;
                Ok::<_, ActError>(canvas)
            })?;
            writing.run(
                sql!(
                    "INSERT INTO canvas_saves (canvas_id, repository_id, path, how, follow, tracking, request, next_version, through_version, state)
          VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?7, ?7, 'saving')
          ON CONFLICT (canvas_id) DO UPDATE SET repository_id = excluded.repository_id, path = excluded.path, how = excluded.how,
            follow = excluded.follow, request = excluded.request, next_version = excluded.next_version,
            through_version = excluded.through_version, state = 'saving', problem = NULL"
                ),
                (
                    &canvas.id,
                    &asked.repository_id,
                    format!("{path}/"),
                    asked.how,
                    asked.follow,
                    &request,
                    canvas.latest,
                ),
            )?;
            let folder = path.rsplit_once('/').map(|(parent, _)| format!("{parent}/"));
            let home = Home {
                repository_id: asked.repository_id.clone(),
                repository: String::new(),
                folder: folder.unwrap_or_default(),
                how: asked.how.to_owned(),
                follow: asked.follow,
            };
            let to = Some(&home);
            put_home(writing, &instance, &canvas.project_id, to, asked.make_home)?;
            changed(writing, &canvas.project_id, &canvas.id)
        });
        kept.await?;
        self.start(&canvas_id);
        Ok(())
    }

    /// Stops saving a canvas: what was committed stays there.
    pub async fn stop(&self, canvas_id: &str) -> Result<(), ActError> {
        let canvas_id = canvas_id.to_owned();
        let stopped = self.0.parts.ledger.write(None, move |writing| {
            let canvas = canvas_in(writing, &canvas_id)?;
            writing.run(
                sql!("DELETE FROM canvas_saves WHERE canvas_id = ?1"),
                [&canvas_id],
            )?;
            changed(writing, &canvas.project_id, &canvas.id)
        });
        stopped.await
    }

    /// A version of a canvas was published: it is saved too, where the canvas's are followed.
    pub fn published(&self, canvas_id: &str) {
        let (saves, canvas_id) = (self.clone(), canvas_id.to_owned());
        let following = async move {
            if let Err(error) = saves.follow(&canvas_id).await {
                tracing::warn!(%error, "Could not queue a canvas’s next version");
            }
        };
        let parts = &self.0.parts;
        (parts.background).fork("CanvasSaves.follow", &parts.scope, following);
    }

    async fn follow(&self, canvas_id: &str) -> Result<(), ActError> {
        let id = canvas_id.to_owned();
        let followed = self.0.parts.ledger.write(None, move |writing| {
            let canvas = canvas_in(writing, &id)?;
            let bumped = writing.run(
                sql!(
                    "UPDATE canvas_saves SET through_version = ?2, state = 'saving', problem = NULL
          WHERE canvas_id = ?1 AND follow = 1 AND through_version < ?2"
                ),
                (&id, canvas.latest),
            )?;
            if bumped > 0 {
                changed(writing, &canvas.project_id, &canvas.id)?;
            }
            Ok::<_, ActError>(bumped > 0)
        });
        if followed.await? {
            self.start(canvas_id);
        }
        Ok(())
    }

    fn start(&self, canvas_id: &str) {
        let (shared, canvas_id) = (self.0.clone(), canvas_id.to_owned());
        let saving = async move {
            let draining = shared.drain(&canvas_id);
            if let Err(error) = shared.canvases.with_lock(&canvas_id, draining).await {
                tracing::warn!(%error, "Canvas save could not settle");
            }
        };
        let parts = &self.0.parts;
        (parts.background).fork("CanvasSaves.save", &parts.scope, saving);
    }
}

impl Shared {
    async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, ReadError> {
        self.parts.reads.run(Lane::Background, read).await
    }

    /// Saves each version of a canvas there is to save, in order, until there is none or one can't be.
    async fn drain(&self, canvas_id: &str) -> Result<(), ActError> {
        loop {
            let id = canvas_id.to_owned();
            let found = self.read(move |connection| {
                let Some(save) = save_of(connection, &id)? else {
                    return Ok(None);
                };
                Ok(Some((canvas_of(connection, &id)?, save)))
            });
            let Some((canvas, save)) = found.await? else {
                return Ok(());
            };
            if save.state != "saving" {
                return Ok(());
            }
            let saved = Box::pin(self.save_version(&canvas, &save)).await;
            if let Err(fault) = &saved {
                tracing::debug!(error = %fault, "Could not save canvas");
            }
            let said = |fault: Fault| fault.said(&save.repository, "", "save the canvas");
            let problem = saved.err().map(said);
            let written = self.parts.ledger.write(None, move |writing| {
                let state: Option<String> = settled(writing, &canvas.id, &save.request, problem)?;
                if state.is_some() {
                    changed(writing, &canvas.project_id, &canvas.id)?;
                }
                Ok::<_, ActError>(state)
            });
            // A replacement has its own worker waiting. Stop takes the row away.
            if written.await?.as_deref() != Some("saving") {
                return Ok(());
            }
        }
    }

    async fn save_version(&self, canvas: &Canvas, save: &Save) -> Result<(), Fault> {
        let (project, repository) = (canvas.project_id.clone(), save.repository_id.clone());
        let (instance, id, number) = (
            self.parts.instance.clone(),
            canvas.id.clone(),
            save.next_version,
        );
        let found = self.read(move |connection| {
            let (name, checkout) =
                super::repository_of(connection, &instance, &project, &repository)?;
            Ok((name, checkout, version_of(connection, &id, number as f64)?))
        });
        let (name, checkout, version) = found.await?;
        let Some(checkout) = checkout else {
            return Err(refuse(format!(
                "Open a checkout of {name} on this device, then try again."
            )));
        };
        let Some(version) = version else {
            return Err(refuse(format!(
                "Althar couldn’t find v{number} of this canvas. Try saving the latest version again."
            )));
        };
        let writes = self.write(canvas, save, Path::new(&checkout), version);
        Box::pin(self.checkouts.with_lock(&checkout, writes)).await
    }

    async fn still_wanted(&self, canvas: &Canvas, save: &Save) -> Result<(), Fault> {
        let (id, request) = (canvas.id.clone(), save.request.clone());
        let asked = self.parts.reads.run(Lane::Background, move |connection| {
            Ok(still_wanted(connection, &id, &request))
        });
        Ok(asked.await??)
    }

    /// What was pushed, kept whether or not its pull request opens.
    async fn keep_pushed(
        &self,
        canvas: &Canvas,
        save: &Save,
        commit: &str,
        pull: Option<&Pull>,
    ) -> Result<(), Fault> {
        let pull = pull.map(|pull| {
            fields! { "number" => pull.number, "url" => pull.url.as_str() }
        });
        let published = fields! {
            "repositoryId" => save.repository_id.as_str(),
            "path" => save.path.as_str(),
            "how" => save.how.as_str(),
            "version" => save.next_version,
            "commit" => commit,
            "pullRequest" => pull.unwrap_or(Json::Null),
        };
        let (id, tracking) = (canvas.id.clone(), save.tracking.clone());
        let kept = self.parts.ledger.write(None, move |writing| {
            writing.run(
                sql!(
                    "UPDATE canvas_saves SET published = ?1 WHERE canvas_id = ?2 AND tracking = ?3"
                ),
                (published.text(), id, tracking),
            )?;
            Ok::<_, ActError>(())
        });
        Ok(kept.await?)
    }

    /// Whether an open pull request no save recorded is the one Althar's latest asking to open from `commit` opened: where the
    /// host answered, the one it answered with; where its answer was lost (or the app stopped while asking), so the host may
    /// have opened it, one carrying that asking's mark. Where the host said no, nothing was asked, or it is any other, even by
    /// the same account with the same title, it isn't.
    async fn opened_for(
        &self,
        canvas: &Canvas,
        save: &Save,
        commit: &str,
        open: &ChangeRequest,
    ) -> Result<bool, Fault> {
        let (project, key) = (canvas.project_id.clone(), open_key(canvas, save, commit));
        let asked = self.read(move |connection| {
            first(
                connection,
                "SELECT state, request, response FROM mutation_receipts
        WHERE project_id = ?1 AND idempotency_key = ?2
        ORDER BY created_at DESC, rowid DESC LIMIT 1",
                [project, key],
                |row| {
                    let (state, request): (String, String) = (row.get(0)?, row.get(1)?);
                    Ok((state, request, row.get::<_, Option<String>>(2)?))
                },
            )
        });
        let Some((state, request, response)) = asked.await? else {
            return Ok(false);
        };
        // The host's own answer, kept before the save could record it (the app stopping in between): only one it opened for
        // this asking is ever kept, checked by its mark as it came back.
        Ok(match state.as_str() {
            "failed" => false,
            "confirmed" => {
                let kept = response.and_then(|kept| serde_json::from_str(&kept).ok());
                kept.is_some_and(|kept: ChangeRequest| kept.number == open.number)
            }
            _ => {
                let request = Json::parse(&request).ok();
                let mark = request.as_ref().and_then(|request| request.text_of("mark"));
                mark.is_some_and(|mark| open.body.contains(&mark_of(mark)))
            }
        })
    }

    /// The files of a version; none where the store hasn't all of them.
    async fn files_of(&self, manifest: &str) -> Option<Vec<super::files::CopyFile>> {
        let (artifacts, manifest) = (self.parts.artifacts.clone(), manifest.to_owned());
        let read = on_disk(move || version_files(&artifacts, &manifest)).await;
        read.flatten().map(|(_, files)| files)
    }

    async fn write(
        &self,
        canvas: &Canvas,
        save: &Save,
        checkout: &Path,
        version: Version,
    ) -> Result<(), Fault> {
        let git = &self.parts.git;
        let (repository, number) = (save.repository.as_str(), save.next_version);
        self.still_wanted(canvas, save).await?;
        let files = self.files_of(&version.manifest).await.ok_or_else(|| {
            refuse(format!(
                "Althar couldn’t find the files for v{number} on this device. Try again where it was published."
            ))
        })?;
        let prior = published_of(save)?;
        let previous = prior
            .as_ref()
            .filter(|prior| prior.repository_id == save.repository_id);
        // What its last save wrote, and where: only those files are its own to replace, move or remove.
        let wrote = match previous {
            None => None,
            Some(previous) => {
                let (id, last) = (canvas.id.clone(), previous.version);
                let last = self.read(move |connection| version_of(connection, &id, last));
                let files = match last.await? {
                    Some(last) => self.files_of(&last.manifest).await,
                    None => None,
                };
                let files = files.ok_or_else(|| {
                    refuse(format!(
                        "Althar couldn’t find the files of v{}, its last save, on this device, so it can’t tell its own files in git from others’. Try again where it was published.",
                        previous.version
                    ))
                })?;
                Some(Wrote {
                    path: folder_path(&previous.path).to_owned(),
                    files,
                })
            }
        };
        let in_a_pull = save.how == "pr";
        let connections = &self.parts.connections;
        let remote = remote_for_save(git, connections, checkout, repository, in_a_pull).await?;
        // Its own branch, by its id as well as its name: another project's artifact of the same name never shares it.
        let id = canvas.id.strip_prefix("cnv_").unwrap_or(&canvas.id);
        let branch = match in_a_pull {
            false => remote.branch.clone(),
            true => format!(
                "althar/artifacts/{}-{}",
                canvas.name,
                id.get(..12).unwrap_or(id)
            ),
        };
        let base_ref = format!("refs/remotes/origin/{}", remote.branch);
        let not_ours = || {
            format!(
                "{repository} has a pull request open from {branch} that Althar didn’t open for this artifact. Close it or rename its branch, then try again."
            )
        };
        let at = |step: &'static str| {
            let branch = branch.as_str();
            move |fault: Fault| fault.at(repository, branch, step)
        };
        // A repository with no commits yet, nothing at all where it fetches from or pushes to, has no branch to fetch: a save
        // straight to its default branch makes it, as its first commit, where that branch is known to be its own; a pull
        // request has nothing to go into until it has one.
        let fetched = git
            .fetched_into(checkout, &remote.fetch, &remote.branch, &base_ref)
            .await;
        let base = match fetched {
            Ok(base) => Some(base),
            Err(_) if is_empty(git, checkout, &remote).await => None,
            Err(failed) => return Err(at("fetch")(failed.into())),
        };
        let host = remote.hosted.as_ref();
        if base.is_none() && in_a_pull {
            return Err(refuse(empty_for_pull_request(repository)));
        }
        // Only its code host can say which branch an empty repository starts on: git can't ask it, and what the checkout keeps
        // of it (origin/HEAD) may be of another remote or stale.
        if base.is_none() && host.is_none() {
            return Err(refuse(unknown_start(repository)));
        }
        let open = match host.filter(|_| in_a_pull) {
            None => None,
            Some((host, there)) => {
                let found = host.find_change(there, &branch, None).await;
                found.map_err(|failed| at("read the pull request")(failed.into()))?
            }
        };
        let head = match in_a_pull {
            false => None,
            true => {
                let tip = git
                    .asked_remote_tip(checkout, &remote.target, &branch)
                    .await;
                match tip.map_err(|failed| at("read the branch")(failed.into()))? {
                    None => None,
                    Some(_) => {
                        let into = format!("refs/althar/artifacts/{}", canvas.id);
                        let head = git.fetched_into(checkout, &remote.target, &branch, &into);
                        let head = head.await;
                        Some(head.map_err(|failed| at("fetch")(failed.into()))?)
                    }
                }
            }
        };
        let known = |head: &&String| {
            previous.is_some_and(|previous| previous.how == "pr" && previous.commit == **head)
        };
        let known = head.as_ref().filter(known);
        let last_pull = previous.and_then(|previous| previous.pull_request.as_ref());
        // An open pull request is this artifact's only where it is the one its last save recorded, or, before one was recorded,
        // the one its last save's own asking opened from that save's commit (`opened_for`). Anything else is someone else's,
        // never continued, even from the commit Althar pushed.
        let ours = match (&open, last_pull, known) {
            (None, ..) => true,
            (Some(open), Some(last), _) => last.number == open.number.0,
            (Some(open), None, Some(head)) => self.opened_for(canvas, save, head, open).await?,
            (Some(_), None, None) => false,
        };
        if !ours {
            return Err(refuse(not_ours()));
        }
        // After a push that didn't open its pull request, continue from that push. Once a pull request closes, start from the
        // default branch again, even after a squash.
        let goes_on = open.is_some() || (known.is_some() && last_pull.is_none());
        if open.is_some() && head.is_none() {
            return Err(refuse(format!(
                "The branch for {repository}’s open pull request is missing. Restore it or close the pull request, then try again."
            )));
        }
        let start = head.as_ref().filter(|_| goes_on).or(base.as_ref());
        let lease = known.filter(|_| !goes_on);
        let moved = previous.is_some_and(|previous| previous.path != save.path);
        let title = version.title.as_str();
        let message = if moved {
            format!("Move {title} to {}", save.path)
        } else if prior.is_none() {
            format!("Save {title} v{number} from Althar")
        } else {
            format!("Update {title} to v{number}")
        };
        let same_open = open.as_ref().map(|open| Pull {
            number: open.number.0,
            url: open.url.clone(),
        });
        let from = match start {
            Some(start) => start.clone(),
            None => {
                let empty = empty_start(git, checkout).await;
                empty.map_err(|failed| at("save the files")(failed.into()))?
            }
        };
        let worktree_root = self.parts.worktree_root.now();
        let staged = async |worktree: &Path| -> Result<String, Fault> {
            let path = folder_path(&save.path);
            stage(git, worktree, path, wrote.as_ref(), files).await?;
            let same = start.filter(|start| {
                previous.is_some_and(|previous| {
                    previous.version == number as f64
                        && previous.commit == **start
                        && previous.path == save.path
                })
            });
            let differs = ["diff", "--cached", "--quiet"];
            let commit = match same {
                Some(start) if git.outcome(worktree, differs).await.is_ok() => start.clone(),
                _ => {
                    let credits =
                        self.read(|connection| Ok(settings::switches(connection)?.co_author.on));
                    let message = credited_message(&message, credits.await?, &[]);
                    commit(git, worktree, &message, start.is_none()).await?
                }
            };
            self.still_wanted(canvas, save).await?;
            let push = Push {
                commit: Some(&commit),
                lease: lease.map(String::as_str),
                ..Push::default()
            };
            let pushed = git.push_to(worktree, &remote.target, &branch, push).await;
            pushed.map_err(|failed| at("push")(failed.into()))?;
            // On the host now, to main or its own branch: the coordinator reads it in its copies from its next turn (DEV-324).
            (self.parts.host_moved)(&canvas.project_id);
            self.keep_pushed(canvas, save, &commit, same_open.as_ref())
                .await?;
            if !in_a_pull && remote.fetch.url == remote.target.url {
                let was = base.as_deref().unwrap_or_default();
                git.outcome(checkout, ["update-ref", &base_ref, &commit, was])
                    .await;
            }
            Ok(commit)
        };
        let commit = in_a_worktree(git, checkout, &worktree_root, &from, staged).await;
        let commit = commit.map_err(at("save the files"))?;
        if !in_a_pull || same_open.is_some() {
            return Ok(());
        }
        let unopened = |prior: &Published| prior.how == "pr" && prior.pull_request.is_none();
        let first_pull = match &prior {
            None => true,
            Some(prior) => known.is_some() && unopened(prior),
        };
        let title = match first_pull {
            true => format!("Add {title}"),
            false => format!("Update {title} to v{number}"),
        };
        let asked = Opens {
            title,
            branch: &branch,
            commit: &commit,
            of: &version.title,
            not_ours: not_ours(),
        };
        let opened = self.open(canvas, save, &remote, asked).await;
        let opened = opened.map_err(at("open a pull request"))?;
        self.keep_pushed(canvas, save, &commit, Some(&opened)).await
    }

    /// Opens the pull request of a save's commit: once, by its key, with a receipt.
    async fn open(
        &self,
        canvas: &Canvas,
        save: &Save,
        remote: &Remote,
        asked: Opens<'_>,
    ) -> Result<Pull, Fault> {
        // Without a code host connected, a save in a pull request was refused before.
        let Some((host, repository)) = &remote.hosted else {
            return Err(Fault::Other("no code host to open it on".to_owned()));
        };
        let mark = random_id().map_err(|error| Fault::Other(error.to_string()))?;
        let change = NewChange {
            title: asked.title.clone(),
            body: format!(
                "This saves v{} of {} from Althar.\n\n{}",
                save.next_version,
                asked.of,
                mark_of(&mark)
            ),
            source: asked.branch.to_owned(),
            target: remote.branch.clone(),
            draft: false,
            from: None,
        };
        let action = Action {
            project_id: canvas.project_id.clone(),
            subject: ("canvas", canvas.id.clone()),
            target: format!("{}:{}", host.product().as_str(), repository.path.join("/")),
            operation: "open_change",
            key: open_key(canvas, save, asked.commit),
            request: fields! {
                "title" => asked.title.as_str(),
                "source" => asked.branch,
                "target" => remote.branch.as_str(),
                "draft" => false,
                "mark" => mark.as_str(),
            },
            retryable: true,
            again: None,
        };
        let (id, request) = (canvas.id.clone(), save.request.clone());
        let stands = Box::new(move |writing: &Writing<'_>| {
            writing.read(|connection| still_wanted(connection, &id, &request))
        });
        let mut theirs = false;
        let opening = async {
            let answer = host.open_change(repository, &change).await?;
            // A host adopts one already open from the branch rather than open another: one someone opened as Althar asked isn't
            // this artifact's, and isn't kept as the answer.
            if answer.body.contains(&mark_of(&mark)) {
                return Ok(answer);
            }
            theirs = true;
            Err(ConnectorFailed::new(
                host.product(),
                Reason::Rejected,
                asked.not_ours.clone(),
            ))
        };
        let opened: Result<ChangeRequest, _> =
            (self.outside.act(action, Some(stands), |_| true, opening)).await;
        match opened {
            Ok(opened) => Ok(Pull {
                number: opened.number.0,
                url: opened.url,
            }),
            Err(_) if theirs => Err(refuse(asked.not_ours)),
            Err(failed) => Err(failed.into()),
        }
    }
}

/// A pull request to open for a save.
struct Opens<'a> {
    title: String,
    branch: &'a str,
    commit: &'a str,
    /// The version's own title.
    of: &'a str,
    /// What is said where the host gives back someone else's.
    not_ours: String,
}

/// How a version's save went, kept: with a problem, or with the next to save; how the canvas's save stands from there, none
/// where another took its place.
fn settled(
    writing: &Writing<'_>,
    canvas_id: &str,
    request: &str,
    problem: Option<String>,
) -> Result<Option<String>, ActError> {
    let saved = problem.is_none();
    let settled = writing.run(
        sql!(
            "UPDATE canvas_saves SET
            state = CASE WHEN ?1 IS NOT NULL THEN 'failed' WHEN next_version < through_version THEN 'saving' ELSE 'saved' END,
            problem = ?1, next_version = next_version + ?2
            WHERE canvas_id = ?3 AND request = ?4"
        ),
        (&problem, saved, canvas_id, request),
    )?;
    if settled == 0 {
        return Ok(None);
    }
    writing.read(|connection| {
        let state = connection
            .query_row(
                "SELECT state FROM canvas_saves WHERE canvas_id = ?1",
                [canvas_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(state)
    })
}
