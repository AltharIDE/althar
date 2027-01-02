//! Opening the store as the TypeScript store opens it (its `tests/database/*`): one runtime at a time, a copy before a
//! migration, nothing run on a store that isn't up to date, nothing opened that is newer than this build.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use althar_record::backups::{KEEP_BACKUPS, list_backups};
use althar_record::rusqlite::Connection;
use althar_record::{
    Lane, Migration, OpenError, Options, Store, StoreError, migrations::migrations,
};

fn store_in(folder: &Path) -> PathBuf {
    folder.join("althar.sqlite")
}

fn at(time: &str) -> althar_record::Clock {
    let time: jiff::Timestamp = time.parse().unwrap();
    Arc::new(move || time)
}

/// The store's own migrations up to `last`.
fn up_to(last: i64) -> Vec<Migration> {
    migrations()
        .iter()
        .filter(|migration| migration.id <= last)
        .cloned()
        .collect()
}

fn latest(database: &Path) -> i64 {
    Connection::open(database)
        .unwrap()
        .query_row(
            "SELECT max(migration_id) FROM schema_migrations",
            [],
            |row| row.get(0),
        )
        .unwrap()
}

#[test]
fn a_second_open_fails_while_the_first_holds_the_store() {
    let folder = tempfile::tempdir().unwrap();
    let database = store_in(folder.path());
    let first = Store::open(Options::file(&database)).unwrap();
    match Store::open(Options::file(&database)) {
        Err(OpenError::DatabaseInUse { filename }) => assert_eq!(filename, database),
        other => panic!("opened twice: {:?}", other.err()),
    }
    // However it is named: a link to it names the same lock.
    #[cfg(unix)]
    {
        let linked = folder.path().join("linked.sqlite");
        std::os::unix::fs::symlink(&database, &linked).unwrap();
        assert!(matches!(
            Store::open(Options::file(&linked)),
            Err(OpenError::DatabaseInUse { .. })
        ));
    }
    drop(first);
    let again = Store::open(Options::file(&database)).unwrap();
    assert!(
        again.migrated().is_empty(),
        "nothing is pending on a store already up to date"
    );
}

#[test]
fn refuses_a_database_with_another_link() {
    let folder = tempfile::tempdir().unwrap();
    let database = store_in(folder.path());
    drop(Store::open(Options::file(&database)).unwrap());
    fs::hard_link(&database, folder.path().join("again.sqlite")).unwrap();
    assert!(matches!(
        Store::open(Options::file(&database)),
        Err(OpenError::CouldNotOpen { .. })
    ));
}

#[test]
fn copies_the_store_before_a_migration_and_keeps_the_newest_three() {
    let folder = tempfile::tempdir().unwrap();
    let database = store_in(folder.path());
    let backups = folder.path().join("backups");
    // A new store holds nothing to lose: no copy.
    let made = Store::open(
        Options::file(&database)
            .backups(&backups)
            .migrations(up_to(100)),
    )
    .unwrap();
    assert_eq!(made.backup(), None);
    drop(made);
    assert!(list_backups(&backups).is_empty());

    for (n, last) in [101, 102, 103, 104].into_iter().enumerate() {
        let clock = at(&format!("2026-12-2{n}T10:00:00.000Z"));
        let store = Store::open(
            Options::file(&database)
                .backups(&backups)
                .migrations(up_to(last))
                .clock(clock),
        )
        .unwrap();
        assert_eq!(store.migrated(), [last]);
        let copy = store.backup().unwrap().to_owned();
        assert_eq!(
            copy.file_name().unwrap().to_str().unwrap(),
            format!("althar-{:04}-2026-12-2{n}-100000.sqlite", last - 1)
        );
        // The copy is the store as it was, and opens as one.
        assert_eq!(latest(&copy), last - 1);
    }
    let kept: Vec<String> = list_backups(&backups)
        .iter()
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(kept.len(), KEEP_BACKUPS);
    assert_eq!(kept[0], "althar-0103-2026-12-23-100000.sqlite");

    // Nothing pending, nothing copied.
    let store = Store::open(
        Options::file(&database)
            .backups(&backups)
            .migrations(up_to(104)),
    )
    .unwrap();
    assert!(store.migrated().is_empty());
    assert_eq!(store.backup(), None);
}

/// Opens the store at `database`, its copies in `backups`, with its migrations up to `last`, in a second of its own.
fn updated(database: &Path, backups: &Path, last: i64) -> Result<Store, OpenError> {
    let options = Options::file(database).backups(backups);
    Store::open(
        options
            .migrations(up_to(last))
            .clock(at("2026-12-20T10:00:00.000Z")),
    )
}

const COPY: &str = "althar-0126-2026-12-20-100000.sqlite";

#[test]
fn recovers_a_copy_cut_short_where_the_next_has_its_name() {
    let folder = tempfile::tempdir().unwrap();
    let (database, backups) = (store_in(folder.path()), folder.path().join("backups"));
    drop(Store::open(Options::file(&database).migrations(up_to(126))).unwrap());
    fs::create_dir(&backups).unwrap();
    fs::write(backups.join(format!("{COPY}.partial")), "half a database").unwrap();

    let store = updated(&database, &backups, 127).unwrap();
    assert_eq!(store.migrated(), [127]);
    assert_eq!(list_backups(&backups), [backups.join(COPY)]);
    assert_eq!(latest(&backups.join(COPY)), 126);
}

#[test]
fn clears_old_copies_and_those_cut_short_and_leaves_anything_else() {
    let folder = tempfile::tempdir().unwrap();
    let (database, backups) = (store_in(folder.path()), folder.path().join("backups"));
    drop(Store::open(Options::file(&database).migrations(up_to(126))).unwrap());
    fs::create_dir(&backups).unwrap();
    for name in [
        "althar-0010-2026-09-30-080000.sqlite",
        "althar-0011-2026-10-02-080000.sqlite",
        "althar-0012-2026-10-05-080000.sqlite",
        "althar-0012-2026-10-06-080000.sqlite.partial",
        "notes.txt",
    ] {
        fs::write(backups.join(name), "").unwrap();
    }

    drop(updated(&database, &backups, 127).unwrap());
    let entries = fs::read_dir(&backups).unwrap();
    let mut left: Vec<String> = entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    left.sort();
    assert_eq!(
        left,
        [
            "althar-0011-2026-10-02-080000.sqlite",
            "althar-0012-2026-10-05-080000.sqlite",
            COPY,
            "notes.txt",
        ]
    );
}

#[test]
fn migrates_nothing_where_no_copy_can_be_made() {
    let folder = tempfile::tempdir().unwrap();
    let (database, backups) = (store_in(folder.path()), folder.path().join("backups"));
    drop(Store::open(Options::file(&database).migrations(up_to(126))).unwrap());
    let refused = || match updated(&database, &backups, 127) {
        Err(OpenError::BackupFailed { folder, .. }) => {
            assert_eq!(folder, backups);
            assert_eq!(latest(&database), 126);
        }
        other => panic!("migrated with no copy: {:?}", other.err()),
    };
    // A file where their folder would be.
    fs::write(&backups, "").unwrap();
    refused();
    // A folder where the copy itself would be written.
    fs::remove_file(&backups).unwrap();
    fs::create_dir_all(backups.join(format!("{COPY}.partial"))).unwrap();
    refused();
    assert!(list_backups(&backups).is_empty());
}

#[test]
fn refuses_a_store_newer_than_this_build() {
    let folder = tempfile::tempdir().unwrap();
    let database = store_in(folder.path());
    drop(Store::open(Options::file(&database)).unwrap());
    let supported = migrations().last().unwrap().id;
    match Store::open(Options::file(&database).migrations(up_to(supported - 1))) {
        Err(OpenError::DatabaseSchemaTooNew {
            applied,
            supported: older,
            ..
        }) => {
            assert_eq!((applied, older), (supported, supported - 1));
        }
        other => panic!("opened a newer store: {:?}", other.err()),
    }
}

#[test]
fn a_failed_migration_changes_nothing_and_names_the_copy() {
    let folder = tempfile::tempdir().unwrap();
    let database = store_in(folder.path());
    let backups = folder.path().join("backups");
    drop(Store::open(Options::file(&database).migrations(up_to(126))).unwrap());
    let mut list = up_to(127);
    list.push(Migration::new(
        128,
        "broken",
        [
            "CREATE TABLE fine (id TEXT) STRICT",
            "CREATE TABLE fine (id TEXT) STRICT",
        ],
    ));
    match Store::open(Options::file(&database).backups(&backups).migrations(list)) {
        Err(OpenError::MigrationFailed { backup, reason, .. }) => {
            assert!(
                reason.starts_with("Migration \"128_broken\" failed: "),
                "{reason}"
            );
            assert_eq!(
                backup.as_deref(),
                list_backups(&backups).first().map(PathBuf::as_path)
            );
        }
        other => panic!("migrated: {:?}", other.err()),
    }
    // 0127 ran in the same transaction, so it is undone too.
    assert_eq!(latest(&database), 126);
    let fine: i64 = Connection::open(&database)
        .unwrap()
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name = 'fine'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(fine, 0);
}

#[test]
fn refuses_to_open_with_rows_pointing_at_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let (database, backups) = (store_in(folder.path()), folder.path().join("backups"));
    drop(Store::open(Options::file(&database).migrations(up_to(126))).unwrap());
    let mut list = up_to(127);
    list.push(Migration::new(
        128,
        "dangling",
        [
            "CREATE TABLE parents (id TEXT PRIMARY KEY) STRICT",
            "CREATE TABLE children (parent TEXT REFERENCES parents (id)) STRICT",
            "INSERT INTO children (parent) VALUES ('none')",
        ],
    ));
    // On that launch and the next, each says where the copy from before is, and there is one.
    for _ in 0..2 {
        let options = Options::file(&database).backups(&backups);
        match Store::open(options.migrations(list.clone())) {
            Err(OpenError::ForeignKeyViolations { tables, backup }) => {
                assert_eq!(tables, ["children"]);
                let copies = list_backups(&backups);
                assert_eq!(copies.len(), 1);
                assert_eq!(backup.as_ref(), copies.first());
                assert_eq!(latest(&copies[0]), 126);
            }
            other => panic!("opened: {:?}", other.err()),
        }
    }
}

#[test]
fn opens_a_reserved_store_only_with_its_permit() {
    let folder = tempfile::tempdir().unwrap();
    let database = store_in(folder.path());
    drop(Store::open(Options::file(&database)).unwrap());
    let token = "0123456789abcdef0123456789abcdef";
    let marker = folder.path().join("althar.sqlite.maintenance");
    fs::write(&marker, format!(r#"{{"format":1,"token":"{token}"}}"#)).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(&marker, fs::Permissions::from_mode(0o600)).unwrap();
    }
    assert!(matches!(
        Store::open(Options::file(&database)),
        Err(OpenError::DatabaseInMaintenance { .. })
    ));
    Store::open(Options::file(&database).maintenance_token(token)).unwrap();
}

#[tokio::test]
async fn a_store_closed_lets_go_of_the_profile_though_a_handle_to_it_is_left() {
    let folder = tempfile::tempdir().unwrap();
    let database = store_in(folder.path());
    let store = Store::open(Options::file(&database)).unwrap();
    let left = store.clone();
    // What was asked before is done first.
    let asked = store.write(|writing| {
        writing.execute_batch("CREATE TABLE made_up (id)")?;
        Ok::<_, StoreError>(())
    });
    asked.await.unwrap();
    store.close();
    store.close();
    let refused = left.write(|_| Ok::<_, StoreError>(())).await;
    assert!(matches!(refused, Err(StoreError::Closed)));
    for lane in [Lane::Interactive, Lane::Background] {
        let refused = left.read(lane, |_| Ok(())).await;
        assert!(matches!(refused, Err(StoreError::Closed)));
    }
    let other = Store::open(Options::file(&database)).unwrap();
    let there = other.read(Lane::Interactive, |connection| {
        connection.query_row("SELECT count(*) FROM made_up", [], |row| {
            row.get::<_, i64>(0)
        })
    });
    assert_eq!(there.await.unwrap(), 0);
}
