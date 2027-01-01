//! The workspace's side of its workers as its operator sets it up (apps/host/src/workerPort): the port they come in by, with
//! the operator's own certificates; the workers enrolled by theirs; and what is asked of one from a terminal. Each works on
//! the workers' ledger beside the store, whether or not the workspace is up.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use althar_kit::clock::SystemClock;
use althar_record::rusqlite::{Connection, OpenFlags, OptionalExtension as _};
use althar_rt_workers::ledger::{Ledger, LedgerError};
use althar_rt_workers::{WorkersError, WorkersErrorCode, operator};
use regex::{Captures, Regex};

use crate::config::error::{Code, HostError, Hosted};
use crate::config::options::{HostOptions, is_id};
use crate::config::private::on_disk;
use crate::service::status::host_status;

/// How often, and how many times more, a ledger the running workspace is writing is tried.
const AGAIN: Duration = Duration::from_millis(25);
const TIMES: usize = 40;

impl From<WorkersError> for HostError {
    fn from(error: WorkersError) -> Self {
        let code = match error.code {
            WorkersErrorCode::UnsafePermissions => Code::UnsafePermissions,
            WorkersErrorCode::InvalidConfig => Code::InvalidConfig,
            WorkersErrorCode::HostUnavailable => Code::HostUnavailable,
            WorkersErrorCode::StorageUnavailable => Code::StorageUnavailable,
        };
        Self::new(code, error.message)
    }
}

/// Sets the port up with the operator's own certificates, or turns it off, for the workspace's next start: whether it is on.
pub async fn configure_workers(options: &HostOptions) -> Hosted<bool> {
    let (profile, worktrees) = (
        PathBuf::from(&options.profile),
        PathBuf::from(&options.worktrees),
    );
    let given = options.worker_configuration.as_ref();
    let named = given.map(|given| operator::Named {
        address: given.address.clone(),
        port: given.port,
        ca: PathBuf::from(&given.ca),
        certificate: PathBuf::from(&given.certificate),
        key: PathBuf::from(&given.key),
        relay: given.relay.as_ref().map(PathBuf::from),
    });
    on_disk(move || {
        operator::configure(&profile, &worktrees, named.as_ref())?;
        Ok(named.is_some())
    })
    .await
}

/// The workspace a stopped profile's store holds.
pub fn read_workspace_id(database: &Path) -> Hosted<String> {
    let corrupt = || {
        HostError::new(
            Code::UpdateRecoveryRequired,
            "The private update configuration or journal is invalid. Keep the service stopped and restore its update metadata before proceeding.",
        )
    };
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let read = || {
        let store = Connection::open_with_flags(database, flags)?;
        let named =
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'runtime_workspaces'";
        let named = store.query_row(named, [], |_| Ok(())).optional()?;
        // One not migrated yet past 0123 keeps its workspace's row where it was.
        let table = match named {
            Some(()) => "runtime_workspaces",
            None => "runtime_homes",
        };
        let sql = format!("SELECT id FROM {table} WHERE singleton = 1");
        let id = store.query_row(&sql, [], |row| row.get::<_, String>(0));
        id.optional()
    };
    let id = read().map_err(|_| HostError::storage())?;
    id.filter(|id| is_id(id, "home")).ok_or_else(corrupt)
}

/// Enrolls a worker by its operator's certificate, for a project where one is named: which worker it is.
pub async fn enroll_worker(options: &HostOptions) -> Hosted<String> {
    let path = PathBuf::from(options.worker_certificate.clone().unwrap_or_default());
    let project = options.worker_project_id.clone();
    worker_operation(options, project.clone().as_deref(), move |ledger| {
        let fingerprint = operator::certificate(&path)?;
        ledger.enroll(&fingerprint, project.as_deref())
    })
    .await
}

/// Tries again while the running workspace writes the ledger.
async fn tried<T: Send + 'static>(
    mut work: impl FnMut() -> Result<T, LedgerError> + Send + 'static,
) -> Hosted<T> {
    let mut left = TIMES;
    loop {
        let (back, done) = on_disk(move || {
            let done = work();
            (work, done)
        })
        .await;
        work = back;
        match done {
            Ok(done) => return Ok(done),
            Err(error) if error.is_busy() => {
                if left == 0 {
                    let words = "The worker ledger is busy. Try the command again.";
                    return Err(HostError::new(Code::StorageUnavailable, words));
                }
                left -= 1;
                tokio::time::sleep(AGAIN).await;
            }
            Err(LedgerError::Refused(error)) => return Err(error.into()),
            Err(LedgerError::Private(error)) => return Err(error.into()),
            Err(LedgerError::Sqlite(_) | LedgerError::NotDrawn(_)) => {
                return Err(HostError::storage());
            }
        }
    }
}

/// Does one thing with the workers' ledger of a workspace. Which workspace it is, it says itself while it is up; stopped, its
/// store says so, which a running one holds for itself alone. A project named is one it must have, and it must be up to say.
pub async fn worker_operation<T: Send + 'static>(
    options: &HostOptions,
    project_id: Option<&str>,
    work: impl Fn(&Ledger) -> Result<T, LedgerError> + Send + 'static,
) -> Hosted<T> {
    let profile = PathBuf::from(&options.profile);
    let workspace_id = match host_status(&options.profile, false, project_id).await {
        Ok(ready) => ready.workspace_id,
        Err(error) if project_id.is_none() && error.code == Code::HostUnavailable => {
            let database = profile.join("althar.sqlite");
            on_disk(move || read_workspace_id(&database)).await?
        }
        Err(error) => return Err(error),
    };
    let ledger =
        tried(move || Ledger::open(&profile, &workspace_id, SystemClock::shared())).await?;
    tried(move || work(&ledger)).await
}

/// What a worker printed as a terminal may show it: as JSON writes it, and nothing of it that steers the terminal or can't be
/// seen.
pub fn readable(bytes: &[u8]) -> String {
    // One that couldn't be made shows nothing, rather than what it was to hide.
    static UNSHOWN: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"[\p{Cc}\p{Cf}]").ok());
    let said = serde_json::Value::from(String::from_utf8_lossy(bytes)).to_string();
    let escaped = |found: &Captures<'_>| {
        let codes = found[0]
            .chars()
            .map(|one| format!("\\u{{{:x}}}", u32::from(one)));
        codes.collect::<String>()
    };
    let shown = UNSHOWN
        .as_ref()
        .map(|unshown| unshown.replace_all(&said, escaped));
    shown.unwrap_or_default().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_worker_printed_steers_no_terminal() {
        let said = "a\u{1b}[31m\u{85}\u{202e}é\u{200d}\"\n\u{ad}".as_bytes();
        assert_eq!(
            readable(said),
            r#""a\u001b[31m\u{85}\u{202e}é\u{200d}\"\n\u{ad}""#
        );
    }
}
