//! Worktrees a launch that ended left being made (`reconcile`, packages/runtime/src/store/instance/reconcile.ts), settled as
//! the next starts: ready where git had finished adding one, on its branch or, a quick task's, on none; failed otherwise,
//! which the same command asked again makes. Nothing on the disk is touched. A Local task's checkout waiting to be taken is
//! the person's, and waits on (ADR-091).

use std::path::Path;

use althar_domain::AggregateType;
use althar_git::Git;
use althar_record::rusqlite::Connection;
use althar_record::{Fact, Ledger, Writing, fields, set};
use althar_rt_store::launch::LaunchError;
use althar_rt_store::reads::rows;
use althar_rt_store::{Instance, Lane, Reads};

struct Preparing {
    id: String,
    project_id: String,
    path: String,
    branch: String,
    branched: bool,
    /// Where a review's copy starts: its pull request's change, as its review keeps it, not the head it holds.
    starts: Option<String>,
}

/// Every folder of this device's left as being prepared.
fn preparing(connection: &Connection, device_id: &str) -> Result<Vec<Preparing>, LaunchError> {
    let sql = "SELECT w.id, w.project_id, w.path, w.branch, w.branched_at IS NOT NULL,
          (SELECT json_extract(x.snapshot, '$.baseCommit') FROM external_links x WHERE x.task_id = w.task_id AND x.kind = 'review'
            ORDER BY x.created_at LIMIT 1)
        FROM folders w WHERE w.state = 'preparing' AND w.device_id = ?1 AND w.kind IS NULL";
    Ok(rows(connection, sql, [device_id], |row| {
        Ok(Preparing {
            id: row.get(0)?,
            project_id: row.get(1)?,
            path: row.get(2)?,
            branch: row.get(3)?,
            branched: row.get(4)?,
            starts: row.get(5)?,
        })
    })?)
}

/// Settles each, before anyone is answered.
pub async fn settle_cut_short(
    git: &Git,
    ledger: &Ledger,
    instance: &Instance,
) -> Result<(), LaunchError> {
    let device = instance.device_id.clone();
    let left = Reads::new(ledger.store().clone())
        .run(Lane::Interactive, move |connection| {
            Ok(preparing(connection, &device))
        })
        .await??;
    for folder in left {
        let at = Path::new(&folder.path);
        let branch = git.current_branch(at).await;
        // With no branch, git finished once the folder is a worktree with a head, which reading it says.
        let added = match folder.branched {
            true => branch.as_deref() == Some(folder.branch.as_str()),
            false => branch.is_none(),
        };
        let head = match added {
            true => git.git(at, ["rev-parse", "HEAD"]).await.ok(),
            false => None,
        };
        let system = instance.system_id.clone();
        let write = move |writing: &Writing<'_>| say(writing, &system, folder, head);
        ledger.write(None, write).await?;
    }
    Ok(())
}

fn say(
    writing: &Writing<'_>,
    system_id: &str,
    folder: Preparing,
    head: Option<String>,
) -> Result<(), LaunchError> {
    let (columns, kind) = match head {
        Some(head) => {
            let base = folder.starts.unwrap_or(head);
            let columns = set!("folders"; "state" => "ready".to_owned(), "base_commit" => base);
            (columns, "folder.ready")
        }
        None => (
            set!("folders"; "state" => "failed".to_owned()),
            "folder.failed",
        ),
    };
    let revision = writing.change(&folder.id, &columns)?;
    writing.record(&Fact {
        project_id: Some(&folder.project_id),
        aggregate_type: AggregateType::Folder,
        aggregate_id: &folder.id,
        revision,
        kind,
        payload: fields! { "reason" => "runtime_restarted" },
        actor_id: system_id,
        command_id: None,
    })?;
    Ok(())
}
