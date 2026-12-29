//! Tasks' bases found again, kept in the record and said in their threads (`findBasesAgain`,
//! packages/runtime/src/workspace/worktrees/baseAgain.ts). How one is found is `base_again`'s.

use std::path::PathBuf;

use althar_domain::{AggregateType, ChangeTarget, ThreadItemKind};
use althar_git::Git;
use althar_kit::js;
use althar_record::{Fact, Ledger, Writing, fields, set};
use althar_rt_store::items::{ItemLinks, ItemPlace, add_item};
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, Lane, ReadError, Reads};
use rusqlite::Connection;

use super::base_again::{Found, Recorded, base_found_again};
use super::on_disk;

/// A worktree whose recorded base is read.
#[derive(Clone, Debug)]
struct Based {
    id: String,
    project_id: String,
    thread_id: Option<String>,
    path: PathBuf,
    recorded: Recorded,
    /// Its repository's name.
    name: String,
    /// How many repositories the task works in here: among several, the notice names this one.
    repositories: i64,
}

/// What finding a worktree's base again did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundAgain {
    pub folder_id: String,
    /// Its repository's name.
    pub name: String,
    /// Where it was and is now, toward what.
    pub was: String,
    pub base: String,
    pub toward: String,
}

fn based(
    connection: &Connection,
    device_id: &str,
    task_id: Option<&str>,
) -> Result<Vec<Based>, ReadError> {
    let found = rows(
        connection,
        "SELECT w.id, w.project_id, t.id AS thread_id, w.path, w.base_commit, w.base_ref, coalesce(w.toward, b.default_base_ref) AS toward,
        b.change_target,
        b.display_name AS name,
        (SELECT count(*) FROM folders o WHERE o.task_id = w.task_id AND o.device_id = w.device_id AND o.access = 'write') AS repositories
      FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
      LEFT JOIN threads t ON t.task_id = w.task_id AND t.kind = 'task'
      WHERE w.device_id = ?1 AND w.access = 'write' AND w.state = 'ready' AND w.base_commit IS NOT NULL
        AND w.branched_at IS NOT NULL AND w.reviewing IS NULL AND (?2 IS NULL OR w.task_id = ?2)",
        (device_id, task_id),
        |row| {
            let target: Option<String> = row.get(7)?;
            Ok(Based {
                id: row.get(0)?,
                project_id: row.get(1)?,
                thread_id: row.get(2)?,
                path: row.get::<_, String>(3)?.into(),
                recorded: Recorded {
                    base_commit: row.get(4)?,
                    base_ref: row.get(5)?,
                    toward: row.get(6)?,
                    change_target: target.and_then(|target| target.parse::<ChangeTarget>().ok()),
                },
                name: row.get(8)?,
                repositories: row.get(9)?,
            })
        },
    )?;
    Ok(found)
}

/// Finds again the base of each of a task's worktrees here (or, with no task, of every one on this device) whose recorded
/// base is gone, or with `always`, on the person's word, wherever its branch meets the branch it works toward elsewhere:
/// records it and says so in the task's thread. What a worktree's branch holds is left as it is. The worktrees it moved.
pub async fn find_bases_again(
    git: &Git,
    ledger: &Ledger,
    (device_id, task_id): (&str, Option<&str>),
    actor_id: &str,
    always: bool,
) -> Result<Vec<FoundAgain>, ActError> {
    let (device, task) = (device_id.to_owned(), task_id.map(str::to_owned));
    let reads = Reads::new(ledger.store().clone());
    let read = move |connection: &Connection| based(connection, &device, task.as_deref());
    let mut moved = Vec::new();
    for one in reads.run(Lane::Interactive, read).await? {
        let path = one.path.clone();
        if on_disk(move || path.exists()).await != Some(true) {
            continue;
        }
        let Some(found) = base_found_again(git, &one.path, &one.recorded, always).await else {
            continue;
        };
        moved.push(FoundAgain {
            folder_id: one.id.clone(),
            name: one.name.clone(),
            was: one.recorded.base_commit.clone(),
            base: found.base.clone(),
            toward: found.toward.clone(),
        });
        let actor_id = actor_id.to_owned();
        let write = move |writing: &Writing<'_>| keep(writing, &one, &found, &actor_id);
        ledger.write(None, write).await?;
    }
    Ok(moved)
}

/// Keeps where a worktree starts now, and says so in its thread.
fn keep(writing: &Writing<'_>, one: &Based, found: &Found, actor_id: &str) -> Result<(), ActError> {
    let (was, base, toward) = (&one.recorded.base_commit, &found.base, &found.toward);
    let revision = writing.change(&one.id, &set!("folders"; "base_commit" => base.clone()))?;
    writing.record(&Fact {
        project_id: Some(&one.project_id),
        aggregate_type: AggregateType::Folder,
        aggregate_id: &one.id,
        revision,
        kind: "folder.base_found_again",
        payload: fields! {
            "was" => was.as_str(), "base" => base.as_str(), "toward" => toward.as_str(), "gone" => found.gone
        },
        actor_id,
        command_id: None,
    })?;
    let Some(thread_id) = &one.thread_id else {
        return Ok(());
    };
    let which = if one.repositories > 1 {
        format!("{}: ", one.name)
    } else {
        String::new()
    };
    let (was, base) = (js::slice_to(was, 7), js::slice_to(base, 7));
    let title = if found.gone {
        format!(
            "{which}The commit this task started from, {was}, is gone from the repository, as after a history rewrite: it starts from {base} now, where its branch meets {toward}."
        )
    } else {
        format!(
            "{which}This task starts from {base} now, where its branch meets {toward}, in place of {was}; its branch is as it was."
        )
    };
    let place = ItemPlace::of(&one.project_id, thread_id);
    let content = fields! { "source" => "runtime", "severity" => "info", "title" => title };
    let links = ItemLinks::default();
    add_item(writing, &place, ThreadItemKind::Notice, &content, &links)?;
    Ok(())
}
