//! Before an update migrates the store, a copy of it as it was, as the TypeScript store makes it (`backups.ts`): with
//! SQLite's backup API on the store's own connection, so it is consistent even with writes in the WAL, written aside
//! and renamed into place, so a copy that stopped half way is never taken for one. The newest three are kept, and
//! anything else in the folder is left alone. Nothing is copied when nothing is pending, or for a store no migration
//! has touched yet (a new profile), which holds nothing to lose.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use jiff::Timestamp;
use rusqlite::Connection;
use rusqlite::backup::Backup;

use crate::error::{OpenError, reason_of};
use crate::migrations::{MIGRATIONS_TABLE, Migration};

/// How many copies a profile keeps, newest first.
pub const KEEP_BACKUPS: usize = 3;

/// A copy's name, `althar-<migration>-<UTC date and time>.sqlite`: the migration the store was at, and when.
pub fn backup_name(migration: i64, at: Timestamp) -> String {
    // A timestamp is written in UTC.
    format!(
        "althar-{migration:04}-{}-{}.sqlite",
        at.strftime("%Y-%m-%d"),
        at.strftime("%H%M%S")
    )
}

/// A copy's migration and time, from its name; none for anything else.
fn parse(name: &str) -> Option<(u64, &str)> {
    let rest = name.strip_prefix("althar-")?.strip_suffix(".sqlite")?;
    let (migration, at) = rest.split_once('-')?;
    if migration.len() < 4 || !migration.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let shape = at.len() == 17
        && at.bytes().enumerate().all(|(n, byte)| {
            if matches!(n, 4 | 7 | 10) {
                byte == b'-'
            } else {
                byte.is_ascii_digit()
            }
        });
    // Its number as JavaScript's Number reads it: digits past what fits still name a copy.
    shape.then(|| (migration.parse().unwrap_or(u64::MAX), at))
}

/// The copies in a folder, newest first; anything else there is left alone. None where there is no folder.
pub fn list_backups(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let names: Vec<String> = entries
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .collect();
    let mut copies: Vec<(u64, &str, &str)> = names
        .iter()
        .filter_map(|name| parse(name).map(|(migration, at)| (migration, at, name.as_str())))
        .collect();
    copies.sort_by(|a, b| b.1.cmp(a.1).then(b.0.cmp(&a.0)));
    copies
        .into_iter()
        .map(|(_, _, name)| folder.join(name))
        .collect()
}

/// The newest copy in a folder.
pub fn latest_backup(folder: &Path) -> Option<PathBuf> {
    list_backups(folder).into_iter().next()
}

/// The migration the store is at; none for a store no migration has touched.
pub(crate) fn applied_migration(connection: &Connection) -> rusqlite::Result<Option<i64>> {
    let tables: i64 = connection.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND name = ?1",
        [MIGRATIONS_TABLE],
        |row| row.get(0),
    )?;
    if tables == 0 {
        return Ok(None);
    }
    connection.query_row(
        &format!("SELECT max(migration_id) FROM \"{MIGRATIONS_TABLE}\""),
        [],
        |row| row.get(0),
    )
}

/// Keeps the newest copies and drops the rest, with any a crash left half written. What can't be removed stays.
fn prune(folder: &Path) {
    let leftovers: Vec<PathBuf> = fs::read_dir(folder)
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
                .filter(|name| name.starts_with("althar-") && name.ends_with(".sqlite.partial"))
                .map(|name| folder.join(name))
                .collect()
        })
        .unwrap_or_default();
    for path in list_backups(folder)
        .into_iter()
        .skip(KEEP_BACKUPS)
        .chain(leftovers)
    {
        let _ = fs::remove_file(path);
    }
}

/// Copies the store into `folder` when one of `migrations` is still to run on it, and gives the copy's path; none when
/// nothing is pending or the store is new. A copy that can't be made fails with [`OpenError::BackupFailed`], and
/// nothing should be migrated then.
pub(crate) fn back_up_before_migrating(
    connection: &Connection,
    folder: &Path,
    migrations: &[Migration],
    at: Timestamp,
) -> Result<Option<PathBuf>, OpenError> {
    let failed = |reason: String| OpenError::BackupFailed {
        folder: folder.to_owned(),
        reason,
    };
    let applied = applied_migration(connection).map_err(|error| failed(reason_of(&error)))?;
    let Some(applied) = applied else {
        return Ok(None);
    };
    if !migrations.iter().any(|migration| migration.id > applied) {
        return Ok(None);
    }
    let path = folder.join(backup_name(applied, at));
    let partial = PathBuf::from(format!("{}.partial", path.display()));
    let copied = (|| -> Result<(), Box<dyn std::error::Error>> {
        fs::create_dir_all(folder)?;
        // A restart in the same second can reuse the name of an interrupted copy.
        match fs::remove_file(&partial) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
        {
            let mut copy = Connection::open(&partial)?;
            Backup::new(connection, &mut copy)?.run_to_completion(100, Duration::ZERO, None)?;
            copy.close().map_err(|(_, error)| error)?;
        }
        fs::rename(&partial, &path)?;
        Ok(())
    })();
    if let Err(error) = copied {
        // Left for the next copy to clear away where it can't be removed now.
        let _ = fs::remove_file(&partial);
        return Err(failed(reason_of(error.as_ref())));
    }
    prune(folder);
    Ok(Some(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_a_copy_by_its_migration_and_time() {
        let at: Timestamp = "2026-12-20T09:05:07.123Z".parse().unwrap();
        assert_eq!(backup_name(126, at), "althar-0126-2026-12-20-090507.sqlite");
        assert_eq!(
            backup_name(12345, at),
            "althar-12345-2026-12-20-090507.sqlite"
        );
        assert_eq!(
            parse("althar-0126-2026-12-20-090507.sqlite"),
            Some((126, "2026-12-20-090507"))
        );
        for other in [
            "althar-126-2026-12-20-090507.sqlite",
            "althar-0126-2026-12-20-0905.sqlite",
            "notes.txt",
            "althar-0126-2026-12-20-090507.sqlite.partial",
        ] {
            assert_eq!(parse(other), None, "{other}");
        }
    }

    #[test]
    fn lists_copies_newest_first() {
        let folder = tempfile::tempdir().unwrap();
        for name in [
            "althar-0100-2026-01-01-000000.sqlite",
            "althar-0101-2026-02-01-000000.sqlite",
            "althar-0102-2026-02-01-000000.sqlite",
            "notes.txt",
        ] {
            fs::write(folder.path().join(name), b"").unwrap();
        }
        let names: Vec<String> = list_backups(folder.path())
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            [
                "althar-0102-2026-02-01-000000.sqlite",
                "althar-0101-2026-02-01-000000.sqlite",
                "althar-0100-2026-01-01-000000.sqlite"
            ]
        );
        assert!(list_backups(&folder.path().join("none")).is_empty());
    }
}
