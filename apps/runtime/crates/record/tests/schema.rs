//! A store Rust migrated has the schema the TypeScript store's migrations make: its dump, written as
//! `packages/persistence-sqlite/schema.sql` writes it, is that file to the byte.

use std::path::Path;

use althar_record::dump::readable_schema;
use althar_record::rusqlite::Connection;
use althar_record::{Lane, MIGRATIONS_TABLE, Options, Store, migrations::migrations};

fn schema_sql() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../packages/persistence-sqlite/schema.sql");
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

#[test]
fn a_store_rust_migrated_dumps_as_schema_sql() {
    let folder = tempfile::tempdir().unwrap();
    let database = folder.path().join("althar.sqlite");
    let store = Store::open(Options::file(&database)).unwrap();
    assert_eq!(store.migrated().len(), migrations().len());
    drop(store);
    let connection = Connection::open(&database).unwrap();
    let dump = readable_schema(&connection).unwrap();
    // A difference shows as its first line apart, rather than two files' worth.
    for (n, (ours, theirs)) in dump.lines().zip(schema_sql().lines()).enumerate() {
        assert_eq!(ours, theirs, "line {} of schema.sql", n + 1);
    }
    assert_eq!(dump, schema_sql());
}

#[tokio::test]
async fn a_store_in_memory_dumps_as_schema_sql_too() {
    let store = Store::open(Options::memory()).unwrap();
    let dump = store
        .read(Lane::Interactive, readable_schema)
        .await
        .unwrap();
    assert_eq!(dump, schema_sql());
}

#[test]
fn records_each_migration_as_the_effect_migrator_does() {
    let folder = tempfile::tempdir().unwrap();
    let database = folder.path().join("althar.sqlite");
    drop(Store::open(Options::file(&database)).unwrap());
    let connection = Connection::open(&database).unwrap();
    let rows: Vec<(i64, String, String)> = connection
        .prepare(&format!(
            "SELECT migration_id, name, created_at FROM {MIGRATIONS_TABLE} ORDER BY migration_id"
        ))
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let expected: Vec<(i64, String)> = migrations()
        .iter()
        .map(|migration| (migration.id, migration.name.to_string()))
        .collect();
    assert_eq!(
        rows.iter()
            .map(|(id, name, _)| (*id, name.clone()))
            .collect::<Vec<_>>(),
        expected
    );
    assert_eq!(rows[0].1, "initial");
    // One INSERT records them all, so they share SQLite's current_timestamp: `YYYY-MM-DD HH:MM:SS`, in UTC.
    let at = &rows[0].2;
    assert!(rows.iter().all(|(_, _, created)| created == at));
    assert!(at.len() == 19 && at.as_bytes()[10] == b' ', "{at}");
}

#[test]
fn bundles_sqlite_at_least_as_new_as_node_24s_with_fts5() {
    let [major, minor, patch]: [u32; 3] = althar_record::rusqlite::version()
        .split('.')
        .map(|part| part.parse().unwrap())
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    assert!(
        (major, minor, patch) >= (3, 54, 1),
        "SQLite {major}.{minor}.{patch}"
    );
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch("CREATE VIRTUAL TABLE t USING fts5(body); SELECT json('{}')")
        .unwrap();
}
