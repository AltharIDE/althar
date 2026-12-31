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

/// Which repositories: a task's, by its id, or a project's.
#[derive(Clone, Debug)]
pub enum RemotesOf {
    Task(String),
    Project(String),
}

const OF_PROJECT: &str =
    "SELECT b.id, l.path, b.remote_fingerprints AS remotes FROM repository_bindings b
              JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?2
              WHERE b.project_id = ?1 AND b.detached_at IS NULL";
const OF_TASK: &str =
    "SELECT DISTINCT b.id, l.path, b.remote_fingerprints AS remotes FROM folders w
              JOIN repository_bindings b ON b.id = w.binding_id
              JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?2
              WHERE w.task_id = ?1 AND w.device_id = ?2";

fn recorded(
    connection: &Connection,
    device_id: &str,
    of: &RemotesOf,
) -> Result<Vec<Recorded>, ReadError> {
    let (query, id) = match of {
        RemotesOf::Task(id) => (OF_TASK, id.as_str()),
        RemotesOf::Project(id) => (OF_PROJECT, id.as_str()),
    };
    rows(connection, query, [id, device_id], |row| {
        let path: Option<String> = row.get(1)?;
        Ok(Recorded {
            id: row.get(0)?,
            path: path.map(PathBuf::from),
            remotes: row.get(2)?,
        })
    })
}

/// Records each repository's remotes as its clone on this device has them, where they differ. A clone that has
/// gone, or that git can't read, says nothing of its remotes: what was recorded stays.
pub async fn refresh_remotes(git: &Git, ledger: &Ledger, device_id: &str, of: RemotesOf) {
    if let Err(error) = refreshed(git, ledger, device_id, of).await {
        tracing::warn!(%error, "Could not read repositories’ remotes again");
    }
}

async fn refreshed(
    git: &Git,
    ledger: &Ledger,
    device_id: &str,
    of: RemotesOf,
) -> Result<(), ActError> {
    let device = device_id.to_owned();
    let reads = Reads::new(ledger.store().clone());
    let kept = reads.run(Lane::Interactive, move |connection| {
        recorded(connection, &device, &of)
    });
    for one in kept.await? {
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
