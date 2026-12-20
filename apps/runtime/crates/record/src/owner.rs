//! The profile's owner: SQLite's exclusive lock on `<database>.owner`, held for the store's whole life. The TypeScript
//! store takes the same lock on the same file the same way (`ownDatabase`), so a runtime in either language that has a
//! profile open keeps a runtime in the other from opening it. The kernel drops the lock with the process, so a crash
//! never leaves a profile held.

use std::path::Path;
use std::sync::Mutex;

use rusqlite::{Connection, OpenFlags};

use crate::error::{OpenError, held};
use crate::files::beside;

/// The lock, held until it is dropped. Behind a mutex only so the store can be shared between threads: nothing uses
/// the connection once it holds the lock.
pub(crate) struct Owner {
    _lock: Mutex<Connection>,
}

/// Takes the lock beside `canonical`, or fails with [`OpenError::DatabaseInUse`] at once where another runtime holds
/// it: like `node:sqlite`'s, this connection doesn't wait for a lock.
pub(crate) fn own(canonical: &Path, asked: &Path) -> Result<Owner, OpenError> {
    let failed = |error: rusqlite::Error| {
        if held(&error) {
            OpenError::DatabaseInUse {
                filename: asked.to_owned(),
            }
        } else {
            OpenError::CouldNotOpen {
                filename: asked.to_owned(),
                reason: error.to_string(),
            }
        }
    };
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
        | OpenFlags::SQLITE_OPEN_CREATE
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let lock = Connection::open_with_flags(beside(canonical, ".owner"), flags).map_err(failed)?;
    lock.busy_timeout(std::time::Duration::ZERO)
        .map_err(failed)?;
    lock.execute_batch("BEGIN EXCLUSIVE").map_err(failed)?;
    Ok(Owner {
        _lock: Mutex::new(lock),
    })
}
