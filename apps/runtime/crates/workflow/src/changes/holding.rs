//! What a task's branches hold for Ship (packages/runtime/src/workflow/changes/shipping.ts, `turnHeadsOf`, `holdAfterTurn`,
//! `holdBeforePush`, `holdsOf`): what turns the person's words began committed stays on the branch, and nothing pushes it but
//! Ship, which reviews it first (a task is a conversation plus parts, "A tweak waits for Ship").

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use althar_domain::AggregateType;
use althar_kit::background::contained;
use althar_record::rusqlite::{Connection, Row};
use althar_record::{Fact, Writing, fields, set};
use althar_rt_place::task_kinds::quick_in;
use althar_rt_read::standing::{commits_in, shipping};
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{Lane, ReadError};

use super::ahead::{Ahead, Standing};
use super::hands::open_of;
use super::heard::thread_of;
use super::pushed::sent_to;
use super::records::links_of;
use super::turns::Listening;
use crate::conflicts::base_only::only_base;
use crate::failed::Failed;

/// Where each of the task's worktrees stood as the person's turns began.
pub(super) struct TurnHeads {
    /// Its head, by folder.
    heads: HashMap<String, String>,
    /// Those the first of the turns didn't know: changes made, or come back to, since.
    later: HashSet<String>,
}

/// Each of the task's worktrees' head, by folder, as the first turn the person's words began after its last run ended found it,
/// or since its last hold was let go, whichever is later. A change made since is as the first of them that knew it found it. One
/// under way counts only with `under_way`. None while a run is under way, whose steps push as they did, or where no such turn is.
pub(super) fn turn_heads_of(
    connection: &Connection,
    task_id: &str,
    thread_id: &str,
    under_way: bool,
) -> Result<Option<TurnHeads>, ReadError> {
    let turns: Vec<String> = rows(
        connection,
        "SELECT d.heads FROM turn_deliveries d
            WHERE d.thread_id = ?1 AND d.heads IS NOT NULL AND d.state <> 'pending'
              AND (?3 OR d.state <> 'delivered')
              AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.task_id = ?2 AND r.state = 'running' AND json_type(r.parameters, '$.ships') IS NULL)
              AND ((?3 AND d.state = 'delivered') OR coalesce(d.ended_at, d.delivered_at) >= max(
                coalesce((SELECT max(r.ended_at) FROM runs r WHERE r.task_id = ?2), ''),
                coalesce((SELECT max(e.occurred_at) FROM record_events e JOIN folders w ON w.id = e.aggregate_id
                  WHERE e.aggregate_type = 'folder' AND w.task_id = ?2
                    AND e.type IN ('folder.shipped', 'folder.hold_left')), '')))
            ORDER BY d.delivered_at, d.rowid",
        (thread_id, task_id, under_way),
        |row| row.get(0),
    )?;
    if turns.is_empty() {
        return Ok(None);
    }
    let (mut heads, mut later) = (HashMap::new(), HashSet::new());
    for (nth, turn) in turns.iter().enumerate() {
        // What a turn began on isn't guessed: a push past what it committed would go.
        let found: HashMap<String, String> = serde_json::from_str(turn).map_err(|error| {
            let of = format!("what a turn of {task_id} began on");
            ReadError::unreadable(of, error.to_string())
        })?;
        for (folder, head) in found {
            if heads.contains_key(&folder) {
                continue;
            }
            if nth > 0 {
                later.insert(folder.clone());
            }
            heads.insert(folder, head);
        }
    }
    Ok(Some(TurnHeads { heads, later }))
}

/// The folders whose commits couldn't be held, each with why: nothing of them goes up on Althar's own.
#[derive(Default)]
#[must_use]
pub(super) struct Unheld(HashMap<String, Failed>);

impl Unheld {
    /// Fails where that folder is one of them.
    pub fn of(&mut self, folder_id: &str) -> Result<(), Failed> {
        self.0.remove(folder_id).map_or(Ok(()), Err)
    }

    pub fn folders(&self) -> impl Iterator<Item = &String> {
        self.0.keys()
    }

    fn unless(&mut self, folder_id: String, held: Result<(), Failed>) {
        if let Err(error) = held {
            tracing::warn!(%folder_id, %error, "Could not hold for Ship what a turn committed");
            self.0.insert(folder_id, error);
        }
    }
}

/// A worktree of the task's that may be held.
pub(super) struct Holdable {
    pub id: String,
    project_id: String,
    path: PathBuf,
    branch: String,
    base_ref: Option<String>,
    default_base: Option<String>,
}

impl Holdable {
    /// Every worktree here the task writes in, held or not, as its base is read.
    pub(super) fn of_task(
        connection: &Connection,
        device_id: &str,
        task_id: &str,
    ) -> Result<Vec<Self>, ReadError> {
        rows(
            connection,
            "SELECT w.id, w.project_id, w.path, w.branch, w.base_ref, coalesce(w.toward, b.default_base_ref)
            FROM folders w LEFT JOIN repository_bindings b ON b.id = w.binding_id
            WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'write'",
            [task_id, device_id],
            Self::from,
        )
    }

    fn from(row: &Row<'_>) -> althar_record::rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            project_id: row.get(1)?,
            path: row.get::<_, String>(2)?.into(),
            branch: row.get(3)?,
            base_ref: row.get(4)?,
            default_base: row.get(5)?,
        })
    }
}

/// Those held already, gone, or with no branch yet are left as they are. A quick task's work stays on this computer until the
/// person makes it a change: nothing of it ships, so nothing is held.
fn holdable(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<Vec<Holdable>, ReadError> {
    let quick = quick_in("k");
    let sql = format!(
        "SELECT w.id, w.project_id, w.path, w.branch, w.base_ref, coalesce(w.toward, b.default_base_ref)
            FROM folders w JOIN tasks k ON k.id = w.task_id LEFT JOIN repository_bindings b ON b.id = w.binding_id
            WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'write' AND w.state <> 'cleaned'
              AND w.branched_at IS NOT NULL AND w.held_at IS NULL AND NOT {quick}"
    );
    rows(connection, &sql, [task_id, device_id], Holdable::from)
}

/// Whether the task's plan keeps its pull request as it is, open, as changing its ending to its branch from a pull request marks
/// it (`keptOpenOf`, changePublishing.ts).
pub(super) fn kept_open(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    let kept: Option<Option<bool>> = first(
        connection,
        "SELECT json_extract(parameters, '$.keptOpen') = 1 FROM task_plans
            WHERE task_id = ?1 AND state IN ('proposed', 'accepted') ORDER BY proposed_at DESC LIMIT 1",
        [task_id],
        |row| row.get(0),
    )?;
    Ok(kept.flatten().unwrap_or_default())
}

/// Whether any of the task's worktrees here is held for Ship.
pub(super) fn is_held(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<bool, ReadError> {
    let held: Option<i64> = first(
        connection,
        "SELECT 1 FROM folders WHERE task_id = ?1 AND device_id = ?2 AND held_at IS NOT NULL LIMIT 1",
        [task_id, device_id],
        |row| row.get(0),
    )?;
    Ok(held.is_some())
}

impl Listening {
    /// Holds for Ship what the person's turns committed so far, the one under way included: what a turn commits is held from the
    /// start, not only once it ends, so nothing pushes it first.
    pub(super) async fn hold_before_push(&self, task_id: &str) -> Result<Unheld, Failed> {
        let task = task_id.to_owned();
        let thread = self.read(move |connection| thread_of(connection, &task));
        match thread.await? {
            Some(thread) => self.hold_turns(task_id, &thread, true).await,
            None => Ok(Unheld::default()),
        }
    }

    /// Holds for Ship what turns the person's words began committed so far. A change one of them made, or came back to, was in no
    /// turn before it: with a pull request open, all it has that wasn't sent is theirs, what the turn that made it committed too.
    pub(super) async fn hold_turns(
        &self,
        task_id: &str,
        thread_id: &str,
        under_way: bool,
    ) -> Result<Unheld, Failed> {
        let (task, thread) = (task_id.to_owned(), thread_id.to_owned());
        let device = self.instance.device_id.clone();
        let read = self.read(move |connection| {
            let turns = turn_heads_of(connection, &task, &thread, under_way)?;
            turns
                .map(|turns| Ok((turns, open_of(connection, &device, &task)?)))
                .transpose()
        });
        let Some((TurnHeads { mut heads, later }, open)) = read.await? else {
            return Ok(Unheld::default());
        };
        let mut unread = Unheld::default();
        for one in open {
            let id = one.folder.id;
            if (heads.contains_key(&id) && !later.contains(&id)) || !one.path.exists() {
                continue;
            }
            let known = [one.sent.as_deref(), one.seen.head_sha()];
            match self.ahead_of(&one.path, None, &known).await {
                Ok(Ahead {
                    standing: Standing::Ahead { from, .. },
                    ..
                }) => {
                    heads.insert(id, from);
                }
                Ok(_) => {}
                Err(error) => unread.unless(id, Err(error.into())),
            }
        }
        let mut unheld = self.hold_after_turn(task_id, &heads).await?;
        unheld.0.extend(unread.0);
        Ok(unheld)
    }

    /// Holds for Ship what turns the person's words began committed, for each task whose turn ended before this launch but
    /// wasn't held yet: one cut short by a stop, or whose end Althar didn't hear. Each on its own, so one that can't be read
    /// leaves the rest.
    pub(super) async fn hold_after_restart(&self) {
        let talked = self.read(|connection| {
            rows(
                connection,
                "SELECT DISTINCT t.task_id, t.id AS thread_id FROM threads t JOIN tasks k ON k.id = t.task_id
                  JOIN turn_deliveries d ON d.thread_id = t.id
                  WHERE t.kind = 'task' AND k.state IN ('open', 'done') AND d.heads IS NOT NULL
                    AND k.project_id IN (SELECT id FROM projects WHERE archived_at IS NULL)",
                [],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
        });
        let talked = talked.await.unwrap_or_else(|error| {
            tracing::warn!(%error, "Could not read whose turns ended before Althar restarted");
            Vec::new()
        });
        for (task_id, thread_id) in talked {
            let holding = Box::pin(self.hold_turns(&task_id, &thread_id, false));
            let held = contained(self.locks.with_lock(&task_id, holding)).await;
            if let Some(Err(error)) = held {
                tracing::warn!(%error, "Could not hold what a turn committed before Althar restarted");
            }
        }
    }

    /// Holds for Ship each of the task's worktrees whose branch a turn the person's words began moved: `heads`, each worktree's
    /// head as that turn began, by folder. Each on its own: one that can't be read, or whose hold can't be kept, leaves the rest.
    pub(super) async fn hold_after_turn(
        &self,
        task_id: &str,
        heads: &HashMap<String, String>,
    ) -> Result<Unheld, Failed> {
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let holdable = self
            .read(move |connection| holdable(connection, &device, &task))
            .await?;
        let mut unheld = Unheld::default();
        // Only where something waits to go up: a turn that pushed what it made already holds nothing. Where one of them can't say,
        // something may.
        let waits = match holdable.is_empty() {
            true => false,
            false => self.waits_to_go(task_id).await.unwrap_or(true),
        };
        if !waits {
            return Ok(unheld);
        }
        let guarded = self.guarded_of(task_id).await?;
        for one in holdable
            .into_iter()
            .filter(|one| !guarded.contains(&one.id))
        {
            if let Some(before) = heads.get(&one.id).filter(|_| one.path.exists()) {
                let held = self.hold_one(task_id, &one, before).await;
                unheld.unless(one.id, held);
            }
        }
        Ok(unheld)
    }

    /// Holds one of them, where its branch moved from `before`.
    async fn hold_one(&self, task_id: &str, one: &Holdable, before: &str) -> Result<(), Failed> {
        // Its folder left on another branch, what is there isn't its own.
        let at = match self.branch_in(&one.path).await? {
            Some(on) if on != one.branch => format!("refs/heads/{}", one.branch),
            _ => "HEAD".to_owned(),
        };
        let now = self.git.commit_of(&one.path, &at).await?;
        if now == before {
            return Ok(());
        }
        // A merge of its base that settled no conflict is none of the task's work: it goes up as it is, with no Ship to wait for.
        let refs = self.base_refs_of(one).await;
        if only_base(&self.git, &one.path, before, &now, &refs).await {
            return Ok(());
        }
        let (id, project, task) = (one.id.clone(), one.project_id.clone(), task_id.to_owned());
        let (before, system) = (before.to_owned(), self.instance.system_id.clone());
        let holding = move |writing: &Writing<'_>| {
            let set = set!("folders"; "held_at" => writing.timestamp()?);
            let revision = writing.change(&id, &set)?;
            writing.record(&Fact {
                project_id: Some(&project),
                aggregate_type: AggregateType::Folder,
                aggregate_id: &id,
                revision,
                kind: "folder.held_for_ship",
                payload: fields! { "from" => before.as_str(), "head" => now.as_str() },
                actor_id: &system,
                command_id: None,
            })?;
            touch_card(writing, &task)
        };
        Ok(self.ledger.write(None, holding).await?)
    }

    /// The task's worktrees whose open pull request only the person pushes to: no Ship sends what is there.
    pub(super) async fn guarded_of(&self, task_id: &str) -> Result<Vec<String>, Failed> {
        let task = task_id.to_owned();
        let links = self.read(move |connection| links_of(connection, &task));
        let mut folders = Vec::new();
        for link in links.await?.into_iter().filter(|link| link.listening) {
            let seen = link.seen()?;
            if seen.is("guarded") && seen.is_open() {
                let folder = self.worktree_of(task_id, seen.url()).await?;
                folders.extend(folder.map(|folder| folder.id));
            }
        }
        Ok(folders)
    }

    /// Whether the task's branches have commits its pull requests don't: past an open one's, or in none yet.
    async fn waits_to_go(&self, task_id: &str) -> Result<bool, Failed> {
        let task = task_id.to_owned();
        let links = self
            .read(move |connection| {
                let links = links_of(connection, &task)?.into_iter();
                let links = links.filter(|link| link.listening).map(|link| {
                    let seen = link.seen()?;
                    let sent = sent_to(connection, &link.project_id, seen.url())?;
                    Ok((seen, sent))
                });
                links.collect::<Result<Vec<_>, ReadError>>()
            })
            .await?;
        for (seen, sent) in links.into_iter().filter(|(seen, _)| seen.is_open()) {
            let Some(folder) = self.worktree_of(task_id, seen.url()).await? else {
                continue;
            };
            if !folder.path.exists() {
                continue;
            }
            let known = [sent.as_deref(), seen.head_sha()];
            let ahead = self.ahead_of(&folder.path, None, &known).await?;
            if matches!(ahead.standing, Standing::Ahead { count, .. } if count > 0) {
                return Ok(true);
            }
        }
        let task = task_id.to_owned();
        let shipping = self
            .queries
            .read(Lane::Interactive, move |connection, reading| {
                shipping(connection, reading, &task)
            });
        Ok(commits_in(&self.git, &shipping.await?).await? > 0)
    }

    /// A worktree's base branch's refs: as Althar fetched it, as the worktree started, and its own; and each remote's branch of
    /// its name, as a lead fetches and merges `origin/main`.
    pub(super) async fn base_refs_of(&self, one: &Holdable) -> Vec<String> {
        let some = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
        let (base_ref, default) = (some(&one.base_ref), some(&one.default_base));
        let target = base_ref
            .as_deref()
            .map(|base| base.strip_prefix("origin/").unwrap_or(base))
            .filter(|base| !base.is_empty())
            .or(default.as_deref());
        let mut refs = Vec::new();
        refs.extend(target.map(|target| format!("refs/althar/base/{target}")));
        refs.extend(base_ref.clone());
        refs.extend(
            default
                .as_ref()
                .map(|default| format!("refs/heads/{default}")),
        );
        if let Some(target) = target {
            let named = self.remotes_of_name(&one.path, target).await;
            refs.extend(
                named
                    .into_iter()
                    .filter(|one| !refs.contains(one))
                    .collect::<Vec<_>>(),
            );
        }
        refs
    }

    async fn remotes_of_name(&self, path: &Path, target: &str) -> Vec<String> {
        let args = ["for-each-ref", "--format=%(refname)", "refs/remotes/"];
        let remotes = self.git.outcome(path, args).await;
        // refs/remotes/<remote>/<branch>
        let named = remotes.stdout.split('\n').filter(|one| {
            let branch = one.splitn(4, '/').nth(3);
            branch == Some(target)
        });
        named.map(str::to_owned).collect()
    }
}
