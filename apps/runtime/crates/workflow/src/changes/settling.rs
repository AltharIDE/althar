//! A task's end by its merges (`settleIfDone`, `mergeOf`, packages/runtime/src/workflow/changes/shipping.ts).

use std::path::Path;

use althar_connectors::model::ChangeState;
use althar_domain::{AggregateType, TaskState};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::tasks::move_task_from;
use althar_record::states::{Move, MoveFrom};
use althar_record::{Fact, Writing, fields, set};
use althar_rt_read::standing::{commits_in, shipped};
use althar_rt_store::cards::touch_card;
use althar_rt_store::items::{At, Content, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError};

use super::heard::line;
use super::records::{Link, Snapshot, links_of};
use super::turns::Listening;
use crate::failed::Failed;

/// A task's pull requests by repository: the open one if there is one, otherwise the newest (ADR-034).
pub fn latest_of(changes: &[Snapshot]) -> Vec<&Snapshot> {
    let mut by_repository: Vec<(String, &Snapshot)> = Vec::new();
    for change in changes {
        let at = change.repository().join("/").to_lowercase();
        match by_repository.iter_mut().find(|(known, _)| *known == at) {
            Some((_, latest)) if latest.is_open() => {}
            Some((_, latest)) => *latest = change,
            None => by_repository.push((at, change)),
        }
    }
    by_repository
        .into_iter()
        .map(|(_, latest)| latest)
        .collect()
}

/// `1 commit`, `2 commits`.
pub(super) fn counted(count: usize, one: &str) -> String {
    match count {
        1 => format!("1 {one}"),
        _ => format!("{count} {one}s"),
    }
}

/// A repository of a task's: its name, the task's folder of it, the branch that goes into, the repository's own folder,
/// whether it has had a pull request, and the task's branch of it, none where it has made none yet.
type Repository = (String, String, Option<String>, String, bool, Option<String>);

fn repositories_of(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<Vec<Repository>, ReadError> {
    rows(
        connection,
        "SELECT b.display_name AS name, w.path, coalesce(w.toward, b.default_base_ref, w.base_ref) AS base, l.path AS root,
              EXISTS (SELECT 1 FROM repository_changes c WHERE c.folder_id = w.id AND c.pull_request_url IS NOT NULL) AS opened,
              CASE WHEN w.branched_at IS NOT NULL THEN w.branch END AS branch
            FROM folders w
            JOIN repository_bindings b ON b.id = w.binding_id
            JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?1
            WHERE w.task_id = ?2 AND w.device_id = ?1
              -- One kept together with another, or dropped, is the task's no more; a folder only removed still is.
              AND NOT (w.state = 'cleaned' AND (SELECT e.type FROM record_events e WHERE e.aggregate_type = 'folder'
                AND e.aggregate_id = w.id ORDER BY e.sequence DESC LIMIT 1) IN ('folder.joined', 'folder.dropped'))
            ORDER BY b.created_at, b.rowid",
        [device_id, task_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?)),
    )
}

/// A task's state, its project and its thread.
fn led_by(
    connection: &Connection,
    task_id: &str,
) -> Result<Option<(String, String, String)>, ReadError> {
    first(
        connection,
        "SELECT k.state, k.project_id, t.id AS thread_id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
            WHERE k.id = ?1",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )
}

/// Whether a round of work is under way on a task, which settles it when it ends, by what it left (ADR-034).
fn working(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    let running = "SELECT 1 FROM runs WHERE task_id = ?1 AND state = 'running' LIMIT 1";
    let run: Option<i64> = first(connection, running, [task_id], |row| row.get(0))?;
    Ok(run.is_some())
}

/// What is still to go before a task is done, in the words its thread says it.
#[derive(Default)]
pub(super) struct Left {
    /// The latest pull requests not merged, by name; each with its repository, among several.
    open: Vec<String>,
    /// The repositories with none whose branch isn't in their default branch.
    unmerged: Vec<String>,
    /// The merged ones whose work isn't where it is to go (`destinations.rs`), in words.
    astray: Vec<String>,
    /// The commits after a merged one, in none yet: a new one takes them.
    after: usize,
}

impl Left {
    /// Whether nothing is to go but commits after a merged one.
    pub fn is_after_alone(&self) -> bool {
        self.open.is_empty() && self.unmerged.is_empty() && self.astray.is_empty()
    }

    fn line(&self) -> Option<String> {
        let mut parts = Vec::new();
        match self.open.as_slice() {
            [] => {}
            [one] => parts.push(format!("{one} is still open")),
            several => parts.push(format!("{} pull requests are still open", several.len())),
        }
        match self.unmerged.as_slice() {
            [] => {}
            [one] => parts.push(format!("{one} isn't merged")),
            several => parts.push(format!(
                "{} aren't merged",
                counted(several.len(), "pull request")
            )),
        }
        parts.extend(self.astray.iter().cloned());
        if self.after > 0 {
            parts.push(format!(
                "{} in no pull request",
                counted(self.after, "commit")
            ));
        }
        (!parts.is_empty()).then(|| format!("Not done yet: {}.", parts.join(", ")))
    }
}

/// What the person merged here, which settles the task as theirs, with what its thread says of it.
#[derive(Clone)]
pub(super) struct Here {
    pub lines: Vec<Content>,
    /// Each repository that merged, for the record.
    pub merged: Json,
    /// When the merge began: lines said since are its own, which a stop came after.
    pub since: String,
}

impl Here {
    /// Says it, once; whether it wasn't said before.
    fn say(&self, writing: &Writing<'_>, at: &At, thread_id: &str) -> Result<bool, ActError> {
        let last = self.lines.last().map(Content::stored);
        let said: Option<i64> = writing.read(|connection| {
            let said: Result<_, ReadError> = first(
                connection,
                "SELECT 1 FROM thread_items WHERE thread_id = ?1 AND kind = 'notice' AND content = ?2 AND created_at >= ?3 LIMIT 1",
                (thread_id, &last, &self.since),
                |row| row.get(0),
            );
            said.map_err(ActError::from)
        })?;
        if said.is_some() {
            return Ok(false);
        }
        for line in &self.lines {
            add_item(writing, at, line)?;
        }
        Ok(true)
    }
}

/// A task as it settles, with what the person merged here where that is why.
struct Settling {
    task_id: String,
    project_id: String,
    thread_id: String,
    here: Option<Here>,
    /// Who settles it.
    actor_id: String,
}

impl Settling {
    fn say_here(&self, writing: &Writing<'_>) -> Result<bool, ActError> {
        let at = At::of(&self.project_id, &self.thread_id);
        match &self.here {
            Some(here) => here.say(writing, &at, &self.thread_id),
            None => Ok(false),
        }
    }
}

impl Listening {
    async fn touch(&self, of: Settling) -> Result<(), Failed> {
        let touching = move |writing: &Writing<'_>| {
            of.say_here(writing)?;
            touch_card(writing, &of.task_id)
        };
        Ok(self.ledger.write(None, touching).await?)
    }

    /// Where a task's change stands, by repository: what is left of it, and whether any of its pull requests merged. A
    /// repository with none is merged where its branch's head is in its default branch, here or as its remote has it: one the
    /// task changed nothing in, started from the remote's, is merged though this computer's own copy is behind. What can't be
    /// read says nothing of it, and fails this: nothing is done on what isn't known.
    pub(super) async fn left_of(&self, task_id: &str) -> Result<(Left, bool), Failed> {
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let (repositories, seen) = self
            .read(move |connection| {
                let repositories = repositories_of(connection, &device, &task)?;
                let links = links_of(connection, &task)?;
                let seen = links.iter().map(Link::seen);
                Ok((repositories, seen.collect::<Result<Vec<_>, _>>()?))
            })
            .await?;
        // Each repository by its latest pull request, the open one else its newest: one closed before its next merged is history
        // (ADR-034). Among several, each is said with its repository.
        let open = latest_of(&seen).into_iter();
        let open = open.filter(|one| one.state() != ChangeState::Merged);
        let named = open.map(|one| match one.repository().last() {
            Some(repository) if repositories.len() > 1 => format!("{} in {repository}", one.name()),
            _ => one.name(),
        });
        let mut left = Left {
            open: named.collect(),
            ..Left::default()
        };
        for (name, path, base, root, opened, branch) in repositories {
            if opened {
                continue;
            }
            let (path, root) = (Path::new(&path), Path::new(&root));
            // By its branch, not by what its folder is on: that may be another change's, or none's.
            let head = match branch {
                Some(branch) => {
                    let named = format!("refs/heads/{branch}");
                    self.git.commit_of(root, &named).await
                }
                None => self.git.commit_of(path, "HEAD").await,
            };
            let base = base.unwrap_or_default();
            let merged = match head {
                Ok(head) => self.git.in_branch_or_its_remote(root, &head, &base).await,
                Err(_) => false,
            };
            if !merged {
                left.unmerged.push(name);
            }
        }
        if left.open.is_empty() {
            let task = task_id.to_owned();
            let reading = self
                .queries
                .read(Lane::Background, move |connection, reading| {
                    shipped(connection, reading, &task)
                });
            left.after = commits_in(&self.git, &reading.await?).await?;
        }
        let some_merged = seen.iter().any(|one| one.state() == ChangeState::Merged);
        left.astray = self.astray(task_id, seen).await?;
        Ok((left, some_merged))
    }

    /// A task is done once each of its repositories is merged: its pull request merged, or, where it has none, its branch in
    /// its default branch, here or on its remote. A pull request closed without merging keeps it open, for the person, and so do
    /// commits after a merged one, which a new pull request takes (ADR-034). Not done yet, what is still open is said in the
    /// thread.
    pub(super) async fn settle_if_done(&self, task_id: &str) -> Result<(), Failed> {
        self.settle_as(task_id, None, &self.instance.system_id)
            .await
    }

    /// The same once the person merged it here, which its thread says first, whatever is left of it: said and settled in one
    /// piece, or, where what is left can't be read, said alone.
    pub(super) async fn settle_merged_here(&self, task_id: &str, here: Here) -> Result<(), Failed> {
        let settled = self.settle_as(task_id, Some(here.clone()), &self.instance.person_id);
        let settled = settled.await;
        if settled.is_err() {
            let task = task_id.to_owned();
            let saying = move |writing: &Writing<'_>| {
                let led =
                    writing.read(|connection| Ok::<_, ActError>(led_by(connection, &task)?))?;
                if let Some((_, project_id, thread_id)) = led {
                    here.say(writing, &At::of(&project_id, &thread_id), &thread_id)?;
                }
                Ok::<_, ActError>(())
            };
            self.ledger.write(None, saying).await?;
        }
        settled
    }

    /// The same as the actor said does it.
    pub(super) async fn settle_as(
        &self,
        task_id: &str,
        here: Option<Here>,
        actor_id: &str,
    ) -> Result<(), Failed> {
        let task = task_id.to_owned();
        let standing: Option<(String, String, String, bool)> = self
            .read(move |connection| {
                let standing = led_by(connection, &task)?;
                let works = working(connection, &task)?;
                Ok(standing.map(|(state, project, thread)| (state, project, thread, works)))
            })
            .await?;
        // An abandoned task whose change merged on its host after all is done too: what it made is in, so it isn't reopened.
        let Some((state, project_id, thread_id, works)) =
            standing.filter(|(state, ..)| matches!(state.as_str(), "open" | "abandoned"))
        else {
            return Ok(());
        };
        let of = Settling {
            task_id: task_id.to_owned(),
            project_id,
            thread_id,
            here,
            actor_id: actor_id.to_owned(),
        };
        if works {
            return self.touch(of).await;
        }
        let (left, some_merged) = self.left_of(task_id).await?;
        let Some(title) = left.line() else {
            return self.settle(of).await;
        };
        // Abandoned, it is nobody's to finish: nothing is said. Nor where nothing of it merged yet, as when Ship opened another of
        // its changes' pull requests: what is open is said where one merged and the rest are still to go.
        if state == "abandoned" {
            return Ok(());
        }
        let saying = move |writing: &Writing<'_>| {
            let here = of.say_here(writing)?;
            let notice = line(title);
            // Each read of a merge comes here: what it says is said again only once it changed, or where the person merged.
            let last: Option<String> = writing.read(|connection| {
                let last: Result<_, ReadError> = first(
                    connection,
                    "SELECT content FROM thread_items WHERE thread_id = ?1 AND kind = 'notice' AND undone_at IS NULL
                        AND instr(content, '\"title\":\"Not done yet: ') > 0 ORDER BY sequence DESC LIMIT 1",
                    [&of.thread_id],
                    |row| row.get(0),
                );
                last.map_err(ActError::from)
            })?;
            if here || some_merged && last.as_deref() != Some(&notice.stored()) {
                add_item(writing, &At::of(&of.project_id, &of.thread_id), &notice)?;
            }
            touch_card(writing, &of.task_id)
        };
        Ok(self.ledger.write(None, saying).await?)
    }

    /// Done, as all of it merged. Its agents, what they left running and its runs stop in the background: the merge never waits
    /// on them.
    async fn settle(&self, of: Settling) -> Result<(), Failed> {
        let (task_id, project_id) = (of.task_id.clone(), of.project_id.clone());
        let done = move |writing: &Writing<'_>| {
            let (task, project) = (&of.task_id, &of.project_id);
            of.say_here(writing)?;
            // A round that opened while git looked settles it when it ends, as one under way before.
            let works = writing.read(|connection| Ok::<_, ActError>(working(connection, task)?))?;
            let mut done = false;
            if !works {
                // Done only from where this read it may be, before git's work: one reopened as a draft meanwhile is left a draft,
                // and the next settle, as its run ends, reads it again; one abandoned meanwhile is done all the same, as what it
                // made is in; one settled meanwhile is settled once.
                let moved = move_task_from(
                    writing,
                    task,
                    MoveFrom {
                        from: &[TaskState::Open, TaskState::Abandoned],
                        edge: Move {
                            to: TaskState::Done,
                            set: set!("tasks"; "settled_at" => writing.timestamp()?),
                            by: "changeShipping.settleIfDone",
                        },
                    },
                )?;
                if let Some(revision) = moved {
                    let payload = match &of.here {
                        Some(here) => fields! { "merged" => true, "here" => here.merged.clone() },
                        None => fields! { "merged" => true },
                    };
                    writing.record(&Fact {
                        project_id: Some(project),
                        aggregate_type: AggregateType::Task,
                        aggregate_id: task,
                        revision,
                        kind: "task.done",
                        payload,
                        actor_id: &of.actor_id,
                        command_id: None,
                    })?;
                    done = true;
                }
            }
            touch_card(writing, task)?;
            Ok::<_, ActError>(done)
        };
        if self.ledger.write(None, done).await? {
            let going = self.going.clone();
            going.task_settled(project_id, task_id, false).await;
        }
        Ok(())
    }
}
