//! Makes, opens and holds a store from Rust, for the TypeScript store's tests to hold the two to each other
//! (`packages/persistence-sqlite/tests/database/rustMade.test.ts`). Each command says what it did as one line of JSON.
//!
//!   record open <database> [--backups <folder>]   opens it, migrating it where it isn't up to date, and closes it
//!   record make <database>                        opens it, writes a person and a project, reads them back, closes it
//!   record hold <database>                        opens it and holds it until its input closes
//!
//! A store that doesn't open is said as `{"error": "<its tag>", ...}`, and the command exits with 3.

use std::io::Read as _;
use std::path::PathBuf;
use std::process::ExitCode;

use althar_record::{Lane, MIGRATIONS_TABLE, OpenError, Options, Store, StoreError};
use serde_json::json;

/// The person and the project `make` writes, as the TypeScript test reads them back.
const PERSON: &str = "act_0123456789abcdef0123456789abcdef";
const PROJECT: &str = "proj_0123456789abcdef0123456789abcdef";
const AT: &str = "2026-12-20T10:00:00.000Z";

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let (Some(command), Some(database)) = (arguments.first(), arguments.get(1)) else {
        eprintln!("usage: record open|make|hold <database> [--backups <folder>]");
        return ExitCode::from(2);
    };
    let mut options = Options::file(PathBuf::from(database));
    if let Some(at) = arguments
        .iter()
        .position(|argument| argument == "--backups")
    {
        let Some(folder) = arguments.get(at + 1) else {
            eprintln!("--backups needs a folder");
            return ExitCode::from(2);
        };
        options = options.backups(folder);
    }
    let store = match Store::open(options) {
        Ok(store) => store,
        Err(error) => {
            println!(
                "{}",
                json!({ "error": error.tag(), "message": error.to_string(), "backup": backup_of(&error) })
            );
            return ExitCode::from(3);
        }
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("a runtime for the store's answers");
    let said = match command.as_str() {
        "open" => runtime.block_on(opened(&store)),
        "make" => runtime.block_on(make(&store)),
        "hold" => runtime.block_on(opened(&store)).map(|mut said| {
            said["held"] = json!(true);
            said
        }),
        other => {
            eprintln!("no command {other}: open, make or hold");
            return ExitCode::from(2);
        }
    };
    match said {
        Ok(said) => println!("{said}"),
        Err(error) => {
            println!(
                "{}",
                json!({ "error": "StoreError", "message": error.to_string() })
            );
            return ExitCode::FAILURE;
        }
    }
    if command == "hold" {
        // Held until whoever started it closes its input.
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
    }
    drop(store);
    ExitCode::SUCCESS
}

fn backup_of(error: &OpenError) -> Option<String> {
    match error {
        OpenError::MigrationFailed { backup, .. }
        | OpenError::ForeignKeyViolations { backup, .. } => {
            backup.as_ref().map(|path| path.display().to_string())
        }
        _ => None,
    }
}

/// What the open ran, and where the store stands now.
async fn opened(store: &Store) -> Result<serde_json::Value, StoreError> {
    let latest: i64 = store
        .read(Lane::Interactive, |connection| {
            connection.query_row(
                &format!("SELECT max(migration_id) FROM \"{MIGRATIONS_TABLE}\""),
                [],
                |row| row.get(0),
            )
        })
        .await?;
    Ok(json!({
        "migrated": store.migrated(),
        "latest": latest,
        "backup": store.backup().map(|path| path.display().to_string()),
    }))
}

/// A person and a project written by the writer, then read back by a reader.
async fn make(store: &Store) -> Result<serde_json::Value, StoreError> {
    store
        .write(|transaction| {
            transaction.execute(
                "INSERT INTO actors (id, kind, display_name, agent_id, created_at) VALUES (?1, 'person', 'You', NULL, ?2)",
                [PERSON, AT],
            )?;
            transaction.execute(
                "INSERT INTO projects (id, name, slug, created_by_actor_id, created_at) VALUES (?1, 'Made in Rust', 'made-in-rust', ?2, ?3)",
                [PROJECT, PERSON, AT],
            )?;
            Ok::<_, StoreError>(())
        })
        .await?;
    let name: String = store
        .read(Lane::Background, |connection| {
            connection.query_row(
                "SELECT name FROM projects WHERE id = ?1",
                [PROJECT],
                |row| row.get(0),
            )
        })
        .await?;
    let mut said = opened(store).await?;
    said["project"] = json!({ "id": PROJECT, "name": name });
    Ok(said)
}
