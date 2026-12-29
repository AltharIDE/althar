//! A repository's remotes, as Althar keeps them (`remote_fingerprints`): what its clone here has, read again from git where
//! it matters, not only as they were when the repository was added (packages/runtime/src/connections/codeHosts/
//! recordedRemotes.ts). A remote added after, or one changed, is then where its host is looked up, everywhere that column is
//! read. They are kept as written, an SSH alias too.

use std::path::PathBuf;

use althar_git::Git;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Ledger, Writing, sql};
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, Lane, ReadError, Reads};

struct Recorded {
    id: String,
    path: Option<PathBuf>,
    remotes: String,
}

fn of_task(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<Vec<Recorded>, ReadError> {
    rows(
        connection,
        "SELECT DISTINCT b.id, l.path, b.remote_fingerprints AS remotes FROM folders w
              JOIN repository_bindings b ON b.id = w.binding_id
              JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?2
              WHERE w.task_id = ?1 AND w.device_id = ?2",
        [task_id, device_id],
        |row| {
            let path: Option<String> = row.get(1)?;
            Ok(Recorded {
                id: row.get(0)?,
                path: path.map(PathBuf::from),
                remotes: row.get(2)?,
            })
        },
    )
}

/// Records each of a task's repositories' remotes as its clone on this device has them, where they differ. A clone that has
/// gone, or that git can't read, says nothing of its remotes: what was recorded stays.
pub async fn refresh_remotes(git: &Git, ledger: &Ledger, device_id: &str, task_id: &str) {
    if let Err(error) = refreshed(git, ledger, device_id, task_id).await {
        tracing::warn!(%error, "Could not read repositories’ remotes again");
    }
}

async fn refreshed(
    git: &Git,
    ledger: &Ledger,
    device_id: &str,
    task_id: &str,
) -> Result<(), ActError> {
    let (device, task) = (device_id.to_owned(), task_id.to_owned());
    let reads = Reads::new(ledger.store().clone());
    let recorded = reads.run(Lane::Interactive, move |connection| {
        of_task(connection, &device, &task)
    });
    for one in recorded.await? {
        let Some(path) = &one.path else { continue };
        let Ok(remotes) = git.remote_urls(path).await else {
            continue;
        };
        let was: Vec<String> = serde_json::from_str(&one.remotes).unwrap_or_default();
        if remotes == was {
            continue;
        }
        let (now, device) = (Json::from(remotes).text(), device_id.to_owned());
        let keeping = move |writing: &Writing<'_>| {
            writing.run(
                sql!("UPDATE repository_bindings SET remote_fingerprints = ?1 WHERE id = ?2"),
                (&now, &one.id),
            )?;
            writing.run(
                sql!("UPDATE repository_locations SET observed_remotes = ?1 WHERE binding_id = ?2 AND device_id = ?3"),
                (&now, &one.id, &device),
            )?;
            Ok::<_, ActError>(())
        };
        ledger.write(None, keeping).await?;
    }
    Ok(())
}
