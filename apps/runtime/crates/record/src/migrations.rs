//! The store's migrations: the TypeScript store's own, which stays the only place one is written, embedded as the SQL
//! `packages/persistence-sqlite/scripts/sql.ts` writes from them (`sql/NNNN_name.sql`), and run as `@effect/sql`'s
//! migrator runs them, so either runtime migrates a profile the other made and records it alike in `schema_migrations`.

use std::borrow::Cow;
use std::sync::LazyLock;

use rusqlite::{Connection, TransactionBehavior};

include!(concat!(env!("OUT_DIR"), "/migrations.rs"));

/// Where each migration run is recorded, by number, as `@effect/sql`'s migrator records it.
pub const MIGRATIONS_TABLE: &str = "schema_migrations";

/// The table as the migrator makes it, to the byte: SQLite keeps this text, and a store either runtime made has it.
const CREATE_MIGRATIONS_TABLE: &str = r#"CREATE TABLE IF NOT EXISTS "schema_migrations" (
  migration_id integer PRIMARY KEY NOT NULL,
  created_at datetime NOT NULL DEFAULT current_timestamp,
  name VARCHAR(255) NOT NULL
)"#;

/// One migration: its number, its name, and its statements, each run on its own as the TypeScript store runs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Migration {
    /// Its number, the order it runs in: 18 for `0018_questions`.
    pub id: i64,
    /// Its name after the number, as the migrator records it: `questions`.
    pub name: Cow<'static, str>,
    /// Its statements, in order, each exactly as the migration has it.
    pub statements: Vec<Cow<'static, str>>,
}

impl Migration {
    /// A migration of a test's own, as the TypeScript store's tests pass one.
    pub fn new(
        id: i64,
        name: impl Into<String>,
        statements: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            id,
            name: Cow::Owned(name.into()),
            statements: statements
                .into_iter()
                .map(|statement| Cow::Owned(statement.into()))
                .collect(),
        }
    }

    /// Its key, `NNNN_name`.
    pub fn key(&self) -> String {
        format!("{:04}_{}", self.id, self.name)
    }
}

/// The statements of a migration's file, each its text before the `;` that ends it: the generator writes each after a
/// line `-- statement <n>`, then `;` and a line break, with a blank line before the next, and refuses a statement that
/// holds such a line.
fn statements_of(key: &str, sql: &'static str) -> Vec<Cow<'static, str>> {
    let mut statements = Vec::new();
    let mut at = 0;
    loop {
        let n = statements.len() + 1;
        let marker = format!("\n-- statement {n}\n");
        let Some(found) = sql[at..].find(&marker) else {
            break;
        };
        let start = at + found + marker.len();
        let next = format!("\n\n-- statement {}\n", n + 1);
        let (end, after) = match sql[start..].find(&next) {
            Some(found) => (start + found, start + found + 1),
            None => (sql.len() - 1, sql.len()),
        };
        let text = sql[start..end]
            .strip_suffix(';')
            .unwrap_or_else(|| panic!("{key}: statement {n} doesn't end in `;`"));
        statements.push(Cow::Borrowed(text));
        at = after;
    }
    assert!(!statements.is_empty(), "{key} has no statements");
    statements
}

static MIGRATIONS: LazyLock<Vec<Migration>> = LazyLock::new(|| {
    EMBEDDED
        .iter()
        .map(|(key, sql)| {
            let (number, name) = key.split_once('_').expect("a migration's key is NNNN_name");
            Migration {
                id: number.parse().expect("a migration's number"),
                name: Cow::Borrowed(name),
                statements: statements_of(key, sql),
            }
        })
        .collect()
});

/// Every migration, in the order of its number.
pub fn migrations() -> &'static [Migration] {
    &MIGRATIONS
}

/// The newest migration of a list, or 0.
pub(crate) fn supported(list: &[Migration]) -> i64 {
    list.iter()
        .map(|migration| migration.id)
        .max()
        .unwrap_or(0)
        .max(0)
}

/// Whether two migrations of a list share a number.
pub(crate) fn duplicates(list: &[Migration]) -> bool {
    let mut ids: Vec<i64> = list.iter().map(|migration| migration.id).collect();
    ids.sort_unstable();
    ids.windows(2).any(|pair| pair[0] == pair[1])
}

/// A migration that failed, or the migrator's own statements: what SQLite said, under the migration's name as the
/// migrator gives it (`Migration "18_questions" failed`).
#[derive(Debug)]
pub(crate) struct Failed {
    migration: Option<String>,
    pub(crate) error: rusqlite::Error,
}

impl std::fmt::Display for Failed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.migration {
            Some(migration) => write!(f, "Migration \"{migration}\" failed: {}", self.error),
            None => write!(f, "{}", self.error),
        }
    }
}

impl From<rusqlite::Error> for Failed {
    fn from(error: rusqlite::Error) -> Self {
        Self {
            migration: None,
            error,
        }
    }
}

/// Runs those of `list` past the newest the store records, all in one transaction, as `@effect/sql`'s migrator runs
/// them: its table made first if it isn't there, then each pending one recorded in one `INSERT` (so they share one
/// `created_at`), then their statements in order. One that fails undoes them all. Gives the numbers it ran.
pub(crate) fn run(connection: &mut Connection, list: &[Migration]) -> Result<Vec<i64>, Failed> {
    connection.execute_batch(CREATE_MIGRATIONS_TABLE)?;
    let mut ordered: Vec<&Migration> = list.iter().collect();
    ordered.sort_by_key(|migration| migration.id);
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let latest: Option<i64> = {
        let mut statement = transaction.prepare(&format!(
            "SELECT migration_id FROM \"{MIGRATIONS_TABLE}\" ORDER BY migration_id DESC"
        ))?;
        let mut rows = statement.query([])?;
        rows.next()?.map(|row| row.get(0)).transpose()?
    };
    let pending: Vec<&Migration> = ordered
        .into_iter()
        .filter(|migration| latest.is_none_or(|latest| migration.id > latest))
        .collect();
    if !pending.is_empty() {
        let values = vec!["(?, ?)"; pending.len()].join(", ");
        let mut parameters: Vec<rusqlite::types::Value> = Vec::with_capacity(pending.len() * 2);
        for migration in &pending {
            parameters.push(migration.id.into());
            parameters.push(migration.name.to_string().into());
        }
        transaction.execute(
            &format!(
                "INSERT INTO \"{MIGRATIONS_TABLE}\" (\"migration_id\",\"name\") VALUES {values}"
            ),
            rusqlite::params_from_iter(parameters),
        )?;
    }
    for migration in &pending {
        let failed = |error| Failed {
            migration: Some(format!("{}_{}", migration.id, migration.name)),
            error,
        };
        for statement in &migration.statements {
            let mut prepared = transaction.prepare(statement).map_err(failed)?;
            let mut rows = prepared.raw_query();
            while rows.next().map_err(failed)?.is_some() {}
        }
    }
    transaction.commit()?;
    Ok(pending.iter().map(|migration| migration.id).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embeds_every_migration_in_order_from_0001() {
        let list = migrations();
        assert!(list.len() >= 127);
        for (n, migration) in list.iter().enumerate() {
            assert_eq!(
                migration.id,
                i64::try_from(n).unwrap() + 1,
                "{}",
                migration.key()
            );
        }
        assert_eq!(list[0].key(), "0001_initial");
        assert_eq!(
            list[1].statements,
            [Cow::Borrowed(
                "INSERT INTO vocab_decision_scope (word) VALUES ('turn')"
            )]
        );
    }

    #[test]
    fn reads_statements_as_the_generator_writes_them() {
        let sql = "-- 0009_x: head\n-- more\n\n-- statement 1\nCREATE TABLE a (b TEXT) STRICT\n  ;\n\n-- statement 2\nCREATE TRIGGER t AFTER INSERT ON a BEGIN\n  SELECT 1;\n\n  SELECT 2;\nEND;\n";
        assert_eq!(
            statements_of("0009_x", sql),
            [
                "CREATE TABLE a (b TEXT) STRICT\n  ",
                "CREATE TRIGGER t AFTER INSERT ON a BEGIN\n  SELECT 1;\n\n  SELECT 2;\nEND"
            ]
        );
    }
}
