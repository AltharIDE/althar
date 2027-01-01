//! Undoing a turn the person had delivered, and the conversation after it (packages/runtime/src/sessions/turns/undo.ts):
//! its worktrees go back to what they held before it, its messages leave the thread, and what they said is given back.
//! Whoever asks first stops the thread's session, where one stands.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use althar_agents::paths::normalize;
use althar_agents::system::System;
use althar_kit::background::{Background, KeyedLock, Scope};
use althar_kit::errors::{ErrorCode, UndoRefusedWhy};
use althar_record::rusqlite::{Connection, OptionalExtension};
use althar_record::{Envelope, sql};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError, Reads};
use althar_wire::generated::{AttachedFile, Picture, SentLineComment, Unfurl};
use serde::{Deserialize, Serialize};

use super::checkpoints::{Checkpoints, UndoError, kept, to_keep};
use super::snapshots::{
    FolderCheckpoint, RestorePlan, TurnSnapshot, apply_restore, changed_paths, plan_restore,
};
use super::undone::Undoing;

/// A message as it is given back: its words, the links, pictures and files it was sent with, and what it said of lines of the diff.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GivenBack {
    pub text: String,
    #[serde(default)]
    pub links: Vec<Unfurl>,
    #[serde(default)]
    pub pictures: Vec<Picture>,
    #[serde(default)]
    pub files: Vec<AttachedFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comments: Option<Vec<SentLineComment>>,
}

/// What an undo gives back: what the person had said, for the composer, and how many files went back.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Undone {
    pub prompt: String,
    pub restored: i64,
    pub messages: Vec<GivenBack>,
}

/// The message a turn is undone from, and the thread it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub thread_id: String,
    pub task_id: String,
    pub project_id: String,
    input_id: Option<String>,
}

fn refused(why: UndoRefusedWhy) -> UndoError {
    let files = Vec::new();
    ErrorCode::UndoRefused { why, files }.into()
}

/// A folder as a path to compare: Windows' whatever its case.
fn path_of(path: &str) -> PathBuf {
    let path = normalize(System::here(), path);
    PathBuf::from(if cfg!(windows) {
        path.to_lowercase()
    } else {
        path
    })
}

/// A file across the turns undone: as it was before the first that touched it, and after the last.
struct Touched {
    path: String,
    before: TurnSnapshot,
    after: TurnSnapshot,
}

/// A folder across the turns undone: as the last of them left it, and each file they touched.
struct Folder {
    id: String,
    path: String,
    after: TurnSnapshot,
    files: Vec<Touched>,
    at: HashMap<String, usize>,
}

/// Files that go back between the same two snapshots.
struct Group {
    before: TurnSnapshot,
    after: TurnSnapshot,
    paths: Vec<String>,
}

impl Folder {
    /// What restores it, the files of the same turns together; one with nothing in it where no file changed, so its commit
    /// and branch are checked all the same.
    fn groups(self) -> Vec<Group> {
        let mut groups: Vec<Group> = Vec::new();
        for file in self.files {
            let same = |group: &&mut Group| {
                group.before.at == file.before.at && group.after.at == file.after.at
            };
            match groups.iter_mut().find(same) {
                Some(group) => group.paths.push(file.path),
                None => groups.push(Group {
                    before: file.before,
                    after: file.after,
                    paths: vec![file.path],
                }),
            }
        }
        if groups.is_empty() {
            groups.push(Group {
                before: self.after.clone(),
                after: self.after.clone(),
                paths: Vec::new(),
            });
        }
        // What a file holds is compared with the last turn to touch it, but the folder's commit with its latest turn.
        for group in &mut groups {
            group.after.head.clone_from(&self.after.head);
            group.after.branch.clone_from(&self.after.branch);
        }
        groups
    }
}

/// What of the conversation is undone: from which message, with the deliveries it takes with it.
struct Suffix {
    from: i64,
    deliveries: Vec<(String, Option<String>)>,
}

/// The turn `input` was delivered in, from the first message it took, and every one after it.
fn suffix(connection: &Connection, target: &Target) -> Result<Option<Suffix>, ReadError> {
    // Messages claimed together form one turn and are taken back together.
    let begun = first(
        connection,
        "SELECT d.id, min(i.sequence) FROM turn_deliveries d
        JOIN turn_delivery_inputs selected ON selected.delivery_id = d.id AND selected.user_input_id = ?1
        JOIN turn_delivery_inputs di ON di.delivery_id = d.id JOIN thread_items i ON i.user_input_id = di.user_input_id
        WHERE d.thread_id = ?2 AND d.undone_at IS NULL AND i.undone_at IS NULL
        GROUP BY d.id ORDER BY d.requested_at, d.rowid LIMIT 1",
        (&target.input_id, &target.thread_id),
        |row| Ok((row.get::<_, String>(0)?, row.get(1)?)),
    )?;
    let Some((delivery_id, from)) = begun else {
        return Ok(None);
    };
    let deliveries = rows(
        connection,
        "SELECT d.id, d.checkpoints FROM turn_deliveries d
        WHERE d.thread_id = ?1 AND d.rowid >= (SELECT rowid FROM turn_deliveries WHERE id = ?2) AND d.undone_at IS NULL
        ORDER BY d.rowid",
        (&target.thread_id, delivery_id),
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(Some(Suffix { from, deliveries }))
}

/// What the person said on a thread from there on, to give back.
pub(super) fn said_since(
    connection: &Connection,
    thread_id: &str,
    from: i64,
) -> Result<Vec<GivenBack>, ReadError> {
    let said = rows(
        connection,
        "SELECT content FROM thread_items WHERE thread_id = ?1 AND kind = 'user_message'
          AND sequence >= ?2 AND undone_at IS NULL ORDER BY sequence",
        (thread_id, from),
        |row| row.get::<_, String>(0),
    )?;
    let given = said.iter().map(|said| kept("a message to give back", said));
    given.collect()
}

/// Undoes turns, one at a time on a thread.
#[derive(Clone)]
pub struct TurnUndo {
    checkpoints: Checkpoints,
    background: Background,
    scope: Arc<Scope>,
    threads: Arc<KeyedLock>,
}

impl TurnUndo {
    /// Over what keeps turns' folders. An undo runs in `scope`, to its end whoever asked for it lets it go.
    pub fn over(checkpoints: Checkpoints, background: Background, scope: Arc<Scope>) -> Self {
        Self {
            checkpoints,
            background,
            scope,
            threads: Arc::default(),
        }
    }

    /// What keeps turns' folders.
    pub fn checkpoints(&self) -> &Checkpoints {
        &self.checkpoints
    }

    fn reads(&self) -> &Reads {
        &self.checkpoints.reads
    }

    /// Puts back what an interrupted undo had begun on a thread, before a session of it starts: once, and nothing where
    /// none was interrupted (`recoverTurnUndo`).
    pub async fn recover(&self, thread_id: &str) -> Result<(), UndoError> {
        let recovered = self.checkpoints.recover(thread_id);
        self.threads.with_lock(thread_id, recovered).await
    }

    /// The message a turn is undone from: one the person sent, in the thread of a task that is open (`undoTarget`).
    pub async fn target(&self, item_id: &str) -> Result<Target, UndoError> {
        let id = item_id.to_owned();
        let found = self.reads().run(Lane::Interactive, move |connection| {
            first(
                connection,
                "SELECT t.id, t.task_id, t.project_id, i.user_input_id
                FROM thread_items i JOIN threads t ON t.id = i.thread_id JOIN tasks k ON k.id = t.task_id
                WHERE i.id = ?1 AND i.kind = 'user_message' AND i.undone_at IS NULL AND t.kind = 'task'
                  AND k.state = 'open'",
                [id],
                |row| {
                    Ok(Target {
                        thread_id: row.get(0)?,
                        task_id: row.get(1)?,
                        project_id: row.get(2)?,
                        input_id: row.get(3)?,
                    })
                },
            )
        });
        let found = found.await?;
        found.ok_or_else(|| refused(UndoRefusedWhy::NotUndoable))
    }

    /// Refuses where something may race a restore: a running plan or helper, a checkout on its way elsewhere, a shared Local
    /// checkout, or another task's folder. A helper's session counts but where the helper is done and kept: its own stays,
    /// idle, to be asked more. One stopped, or that couldn't go on, counts while its agent stops (`canUndoTask`).
    pub async fn can_undo(&self, target: &Target) -> Result<(), UndoError> {
        let (task_id, thread_id) = (target.task_id.clone(), target.thread_id.clone());
        let device_id = self.checkpoints.device_id.clone();
        let standing = self.reads().run(Lane::Interactive, move |connection| {
            let busy = first(
                connection,
                "SELECT (
                  EXISTS (SELECT 1 FROM runs WHERE task_id = ?1 AND ended_at IS NULL)
                  OR EXISTS (SELECT 1 FROM helpers WHERE task_id = ?1 AND state = 'working')
                  OR EXISTS (SELECT 1 FROM folders WHERE task_id = ?1 AND access = 'write'
                    AND (coalesce(kind, 'worktree') <> 'worktree' OR state <> 'ready' OR moving_to IS NOT NULL))
                  OR EXISTS (SELECT 1 FROM provider_sessions s JOIN threads t ON t.id = s.thread_id
                    WHERE t.task_id = ?1 AND t.id <> ?2
                      AND s.state IN ('starting', 'active', 'waiting_approval', 'cancelling')
                      AND NOT EXISTS (SELECT 1 FROM helpers h WHERE h.thread_id = t.id AND h.state = 'done')))",
                (&task_id, &thread_id),
                |row| row.get::<_, bool>(0),
            )?;
            let folders = rows(
                connection,
                "SELECT task_id, path FROM folders WHERE device_id = ?1 AND access = 'write' AND state = 'ready'",
                [device_id],
                |row| Ok((row.get::<_, Option<String>>(0)?, row.get::<_, String>(1)?)),
            )?;
            Ok((busy.unwrap_or(false), folders))
        });
        let (busy, folders) = standing.await?;
        if busy {
            return Err(refused(UndoRefusedWhy::Busy));
        }
        let own = |task: &Option<String>| task.as_ref() == Some(&target.task_id);
        let (own, others): (Vec<_>, Vec<_>) = folders.into_iter().partition(|(task, _)| own(task));
        let others: Vec<PathBuf> = others.iter().map(|(_, path)| path_of(path)).collect();
        let shared = own.iter().map(|(_, path)| path_of(path)).any(|path| {
            let mut others = others.iter();
            others.any(|other| other.starts_with(&path) || path.starts_with(other))
        });
        if shared {
            return Err(refused(UndoRefusedWhy::SharedFolder));
        }
        Ok(())
    }

    /// Undoes the turn a message was delivered in, and what came after it, by the person's command: asked again, it is
    /// answered from its receipt. No file moves before every folder and everything given back is checked; one that fails
    /// after puts them back as they were (`undoConversation`).
    pub async fn undo(&self, envelope: Envelope, item_id: &str) -> Result<Undone, UndoError> {
        let (this, item_id) = (self.clone(), item_id.to_owned());
        let undoing = async move { this.undone(envelope, &item_id).await };
        let undoing = self.background.fork("sessions.undo", &self.scope, undoing);
        undoing.join().await.done().unwrap_or_else(|| {
            let ended = "Althar was closing before it was done";
            Err(ReadError::unreadable("an undo", ended).into())
        })
    }

    async fn undone(&self, envelope: Envelope, item_id: &str) -> Result<Undone, UndoError> {
        if let Some(before) = self.answered(&envelope).await? {
            return Ok(before);
        }
        let thread_id = self.target(item_id).await?.thread_id;
        let undoing = async {
            // Asked twice at once, the second is the first's by now.
            if let Some(before) = self.answered(&envelope).await? {
                return Ok(before);
            }
            self.checkpoints.recover(&thread_id).await?;
            let target = self.target(item_id).await?;
            self.can_undo(&target).await?;
            self.undo_now(&envelope, item_id, target).await
        };
        self.threads.with_lock(&thread_id, undoing).await
    }

    /// What the command gave, where it was run before.
    pub(crate) async fn answered(&self, envelope: &Envelope) -> Result<Option<Undone>, UndoError> {
        let (actor_id, command_id) = (envelope.actor_id.clone(), envelope.command_id.clone());
        let run = self.reads().run(Lane::Interactive, move |connection| {
            let mut receipt = connection.prepare_cached(
                "SELECT 1 FROM command_receipts WHERE actor_id = ?1 AND command_id = ?2",
            )?;
            let found = receipt.query_row([actor_id, command_id], |_| Ok(()));
            Ok(found.optional()?.is_some())
        });
        if !run.await? {
            return Ok(None);
        }
        let envelope = envelope.clone();
        let again = self.checkpoints.ledger.write(None, move |writing| {
            writing.once(&envelope, None, || {
                let run = "a receipt that was there is read, never run again";
                Err(ActError::from(ReadError::unreadable(
                    "an undo's receipt",
                    run,
                )))
            })
        });
        Ok(Some(again.await?))
    }

    async fn undo_now(
        &self,
        envelope: &Envelope,
        item_id: &str,
        target: Target,
    ) -> Result<Undone, UndoError> {
        let of = target.clone();
        let device_id = self.checkpoints.device_id.clone();
        let read = self.reads().run(Lane::Interactive, move |connection| {
            let Some(suffix) = suffix(connection, &of)? else {
                return Ok(None);
            };
            // Checked with the folders: one that can't be read moves no file.
            let read = said_since(connection, &of.thread_id, suffix.from).map(drop);
            let folders = rows(
                connection,
                "SELECT id, path FROM folders
                WHERE task_id = ?1 AND device_id = ?2 AND access = 'write' AND state = 'ready'",
                [&of.task_id, &device_id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )?;
            Ok(Some((suffix, read, folders)))
        });
        let Some((suffix, said, standing)) = read.await? else {
            return Err(refused(UndoRefusedWhy::Unread));
        };
        let folders = self.folders(&suffix.deliveries).await?;
        let same = |(id, path): &(String, String)| {
            (folders.iter()).any(|folder| folder.id == *id && folder.path == *path)
        };
        if standing.len() != folders.len() || !standing.iter().all(same) {
            return Err(refused(UndoRefusedWhy::Changed));
        }
        let plans = self.plans(&envelope.command_id, folders).await?;
        said?;
        let files: usize = plans.iter().map(|plan| plan.paths.len()).sum();
        let undoing = Undoing {
            envelope: envelope.clone(),
            item_id: item_id.to_owned(),
            from: suffix.from,
            deliveries: suffix.deliveries.into_iter().map(|(id, _)| id).collect(),
            restored: i64::try_from(files).unwrap_or(i64::MAX),
            target,
        };
        self.prepare(&undoing, to_keep("an undo's plans", &plans)?)
            .await?;
        let thread_id = undoing.target.thread_id.clone();
        let done = self.restore(plans, undoing).await;
        if done.is_err()
            && let Err(error) = self.checkpoints.recover(&thread_id).await
        {
            tracing::error!(%error, thread_id, "Chat undo recovery is pending");
        }
        done
    }

    /// Keeps what an undo is to put back, before any file moves.
    async fn prepare(&self, undoing: &Undoing, plans: String) -> Result<(), UndoError> {
        let of = (
            undoing.envelope.command_id.clone(),
            undoing.target.thread_id.clone(),
            plans,
        );
        let written = self.checkpoints.ledger.write(None, move |writing| {
            let statement = sql!(
                "INSERT OR REPLACE INTO turn_undo_recoveries (command_id, thread_id, plans, state)
                VALUES (?1, ?2, ?3, 'prepared')"
            );
            writing.run(statement, of).map(drop)
        });
        Ok(written.await?)
    }

    async fn restore(
        &self,
        plans: Vec<RestorePlan>,
        undoing: Undoing,
    ) -> Result<Undone, UndoError> {
        let command_id = undoing.envelope.command_id.as_str();
        for (n, plan) in plans.iter().enumerate() {
            let begun = plans.iter().enumerate().map(|(at, plan)| RestorePlan {
                begun: Some(at <= n),
                ..plan.clone()
            });
            let begun: Vec<RestorePlan> = begun.collect();
            let begins = self.checkpoints.keep_plans(command_id, &begun);
            apply_restore(&self.checkpoints.git, plan, begins).await?;
        }
        let written = (self.checkpoints.ledger).write(None, move |writing| undoing.write(writing));
        Ok(written.await?)
    }

    /// Each folder the deliveries worked in, with every file they changed. A file the person edited between two of them is
    /// never put back over.
    async fn folders(
        &self,
        deliveries: &[(String, Option<String>)],
    ) -> Result<Vec<Folder>, UndoError> {
        let git = &self.checkpoints.git;
        let mut folders: Vec<Folder> = Vec::new();
        for (_, checkpoints) in deliveries {
            let Some(checkpoints) = checkpoints else {
                return Err(refused(UndoRefusedWhy::NoCheckpoint));
            };
            let points: Vec<FolderCheckpoint> = kept("a turn's checkpoints", checkpoints)?;
            if points.is_empty() || points.iter().any(|point| point.after.is_none()) {
                return Err(refused(UndoRefusedWhy::IncompleteCheckpoint));
            }
            for point in points {
                let Some(after) = point.after else { continue };
                let at = match folders.iter().position(|folder| folder.id == point.id) {
                    Some(at) => at,
                    None => {
                        folders.push(Folder {
                            id: point.id,
                            path: point.path.clone(),
                            after: after.clone(),
                            files: Vec::new(),
                            at: HashMap::new(),
                        });
                        folders.len() - 1
                    }
                };
                let Some(folder) = folders.get_mut(at) else {
                    continue;
                };
                if folder.path != point.path {
                    return Err(refused(UndoRefusedWhy::FoldersMoved));
                }
                let cwd = Path::new(&point.path);
                for path in changed_paths(git, cwd, &point.before.at, &after.at, None).await? {
                    let prior = folder
                        .at
                        .get(&path)
                        .and_then(|at| folder.files.get_mut(*at));
                    let Some(prior) = prior else {
                        folder.at.insert(path.clone(), folder.files.len());
                        folder.files.push(Touched {
                            path,
                            before: point.before.clone(),
                            after: after.clone(),
                        });
                        continue;
                    };
                    let only = [path];
                    let between = (prior.after.at.as_str(), point.before.at.as_str());
                    let edited = changed_paths(git, cwd, between.0, between.1, Some(&only)).await?;
                    if !edited.is_empty() {
                        let (why, files) = (UndoRefusedWhy::EditedBetween, only.to_vec());
                        return Err(ErrorCode::UndoRefused { why, files }.into());
                    }
                    prior.after = after.clone();
                }
                folder.after = after;
            }
        }
        Ok(folders)
    }

    async fn plans(
        &self,
        command_id: &str,
        folders: Vec<Folder>,
    ) -> Result<Vec<RestorePlan>, UndoError> {
        let mut plans = Vec::new();
        for folder in folders {
            let (id, cwd) = (folder.id.clone(), PathBuf::from(&folder.path));
            for (n, group) in folder.groups().into_iter().enumerate() {
                let recovery = format!("refs/althar/chat-recovery/{command_id}/{id}/{n}");
                let between = (&group.before, &group.after);
                let git = &self.checkpoints.git;
                let plan = plan_restore(git, &cwd, between, &recovery, Some(&group.paths));
                plans.push(plan.await?);
            }
        }
        Ok(plans)
    }
}
