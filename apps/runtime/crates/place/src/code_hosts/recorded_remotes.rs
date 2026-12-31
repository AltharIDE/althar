//! A repository's remotes, as Althar keeps them (`remote_fingerprints`): what its clone here has, read again from git where
//! it matters, not only as they were when the repository was added (packages/runtime/src/connections/codeHosts/
//! recordedRemotes.ts). A remote added after, or one changed, is then where its host is looked up, everywhere that column is
//! read. They are kept as written, an SSH alias too. Each read is one `git remote -v` a repository: at launch, before a task's
//! ending is worked out or its pull request opens, and where its host is asked for, at most once in [`RECENT`] for each.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use althar_git::Git;
use althar_kit::clock::SharedClock;
use althar_record::json::Json;
use althar_record::rusqlite::{Connection, Params};
use althar_record::{Ledger, Writing, sql};
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, Lane, ReadError, Reads};
use futures_util::StreamExt as _;
use futures_util::stream;

/// How long a repository's remotes, once read, are taken as they are where its host is asked for, in milliseconds.
pub const RECENT: i64 = 15_000;

/// How many repositories are read at once.
const AT_ONCE: usize = 4;

/// Which repositories: a project's, a task's, or every one with a clone on this device.
#[derive(Clone, Debug)]
pub enum RemotesOf {
    Project(String),
    Task(String),
    All,
}

struct Recorded {
    id: String,
    path: Option<PathBuf>,
    remotes: String,
}

fn recorded(
    connection: &Connection,
    device_id: &str,
    of: &RemotesOf,
) -> Result<Vec<Recorded>, ReadError> {
    fn read(
        connection: &Connection,
        query: &str,
        with: impl Params,
    ) -> Result<Vec<Recorded>, ReadError> {
        rows(connection, query, with, |row| {
            let path: Option<String> = row.get(1)?;
            Ok(Recorded {
                id: row.get(0)?,
                path: path.map(PathBuf::from),
                remotes: row.get(2)?,
            })
        })
    }
    match of {
        RemotesOf::All => read(
            connection,
            "SELECT b.id, l.path, b.remote_fingerprints AS remotes FROM repository_bindings b
                JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?1
                JOIN projects p ON p.id = b.project_id
                WHERE b.detached_at IS NULL AND p.archived_at IS NULL",
            [device_id],
        ),
        RemotesOf::Project(project_id) => read(
            connection,
            "SELECT b.id, l.path, b.remote_fingerprints AS remotes FROM repository_bindings b
                JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?2
                WHERE b.project_id = ?1 AND b.detached_at IS NULL",
            [project_id, device_id],
        ),
        RemotesOf::Task(task_id) => read(
            connection,
            "SELECT DISTINCT b.id, l.path, b.remote_fingerprints AS remotes FROM folders w
                JOIN repository_bindings b ON b.id = w.binding_id
                JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?2
                WHERE w.task_id = ?1 AND w.device_id = ?2",
            [task_id, device_id],
        ),
    }
}

/// The remotes Althar keeps for its repositories, read again from their clones.
pub struct RecordedRemotes {
    git: Git,
    ledger: Ledger,
    device_id: String,
    clock: SharedClock,
    /// When each repository's were last read here.
    read_at: Mutex<HashMap<String, i64>>,
}

impl RecordedRemotes {
    pub fn new(git: Git, ledger: Ledger, device_id: String, clock: SharedClock) -> Self {
        Self {
            git,
            ledger,
            device_id,
            clock,
            read_at: Mutex::default(),
        }
    }

    /// Records each repository's remotes as its clone on this device has them, where they differ. A clone that has gone, or
    /// that git can't read, says nothing of its remotes: what was recorded stays. With `within`, one read so recently is left
    /// as it is.
    pub async fn refresh(&self, of: RemotesOf, within: Option<i64>) {
        if let Err(error) = self.refreshed(of, within).await {
            tracing::warn!(%error, "Could not read repositories’ remotes again");
        }
    }

    async fn refreshed(&self, of: RemotesOf, within: Option<i64>) -> Result<(), ActError> {
        let device = self.device_id.clone();
        let reads = Reads::new(self.ledger.store().clone());
        let recorded = reads.run(Lane::Interactive, move |connection| {
            recorded(connection, &device, &of)
        });
        let each = recorded
            .await?
            .into_iter()
            .map(|one| self.read(one, within));
        let mut read = stream::iter(each).buffer_unordered(AT_ONCE);
        while let Some(one) = read.next().await {
            one?;
        }
        Ok(())
    }

    /// Whether one is to be read now, which it then is.
    fn is_due(&self, id: &str, within: Option<i64>) -> bool {
        let now = self.clock.now_millis();
        let read_at = self.read_at.lock();
        let mut read_at = read_at.unwrap_or_else(PoisonError::into_inner);
        let recent = |within: i64| read_at.get(id).is_some_and(|at| now - at < within);
        if within.is_some_and(recent) {
            return false;
        }
        read_at.insert(id.to_owned(), now);
        true
    }

    async fn read(&self, one: Recorded, within: Option<i64>) -> Result<(), ActError> {
        let Some(path) = one.path.as_ref().filter(|path| path.exists()) else {
            return Ok(());
        };
        if !self.is_due(&one.id, within) {
            return Ok(());
        }
        let Ok(remotes) = self.git.remote_urls(path).await else {
            return Ok(());
        };
        let was: Vec<String> = serde_json::from_str(&one.remotes).unwrap_or_default();
        if remotes == was {
            return Ok(());
        }
        let (now, device) = (Json::from(remotes).text(), self.device_id.clone());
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
        self.ledger.write(None, keeping).await
    }
}
