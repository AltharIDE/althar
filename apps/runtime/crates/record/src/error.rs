//! What opening the store, and using it, can fail with: the same failures the TypeScript store names
//! (`packages/persistence-sqlite/src/database`), by the same tags, so a host says the same of either.

use std::path::PathBuf;

/// Why the store didn't open. Nothing is left open: a store that fails here was never anyone's.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    /// Another runtime, in either language, has the profile open. One runtime at a time writes a profile.
    #[error("Another runtime has the store open: {}", filename.display())]
    DatabaseInUse {
        /// The database as it was asked for.
        filename: PathBuf,
    },
    /// A host's update has reserved the profile (`<database>.maintenance`), and this open wasn't given its permit.
    #[error("The store is reserved for maintenance: {}", filename.display())]
    DatabaseInMaintenance {
        /// The database as it was asked for.
        filename: PathBuf,
    },
    /// The store records a migration newer than any this build has: an older build never opens newer data.
    #[error("The store is at migration {applied}, newer than this build's {supported}: {}", filename.display())]
    DatabaseSchemaTooNew {
        /// The database as it was asked for.
        filename: PathBuf,
        /// The newest migration the store records.
        applied: i64,
        /// The newest migration this build has.
        supported: i64,
    },
    /// The copy before migrating couldn't be made, so nothing was migrated: the store is as it was.
    #[error("The store couldn't be copied into {} before it migrated: {reason}", folder.display())]
    BackupFailed {
        /// Where the copy was to go.
        folder: PathBuf,
        /// What went wrong.
        reason: String,
    },
    /// A migration didn't finish. They run in one transaction, so none of them took effect.
    #[error("A migration of {} failed: {reason}", filename.display())]
    MigrationFailed {
        /// The database as it was asked for.
        filename: PathBuf,
        /// The copy made before migrating; none where none was made, as for a new store.
        backup: Option<PathBuf>,
        /// What went wrong, as SQLite said it.
        reason: String,
    },
    /// Migrations left rows pointing at nothing. The database is not opened.
    #[error("Migrations left rows pointing at nothing in {}", tables.join(", "))]
    ForeignKeyViolations {
        /// The tables with such rows, in the order of their names.
        tables: Vec<String>,
        /// The newest copy from before migrations ran, where there is one.
        backup: Option<PathBuf>,
    },
    /// The database couldn't be opened: its path, or SQLite, refused it.
    #[error("Could not open the store {}: {reason}", filename.display())]
    CouldNotOpen {
        /// The database as it was asked for.
        filename: PathBuf,
        /// What went wrong.
        reason: String,
    },
}

impl OpenError {
    /// The failure's tag, as the TypeScript store's error names it (`DatabaseInUse`, `MigrationFailed`, …), and
    /// `SqlError` for one it would say is SQLite's.
    pub fn tag(&self) -> &'static str {
        match self {
            Self::DatabaseInUse { .. } => "DatabaseInUse",
            Self::DatabaseInMaintenance { .. } => "DatabaseInMaintenance",
            Self::DatabaseSchemaTooNew { .. } => "DatabaseSchemaTooNew",
            Self::BackupFailed { .. } => "BackupFailed",
            Self::MigrationFailed { .. } => "MigrationFailed",
            Self::ForeignKeyViolations { .. } => "ForeignKeyViolations",
            Self::CouldNotOpen { .. } => "SqlError",
        }
    }
}

/// What a write or a read can fail with: SQLite's error, or a store that has closed.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// SQLite refused it.
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    /// The store closed before it ran.
    #[error("The store is closed.")]
    Closed,
}

/// What went wrong, with each cause beneath it once, as the TypeScript store's `reasonOf` says it.
pub(crate) fn reason_of(error: &(dyn std::error::Error + 'static)) -> String {
    let mut said: Vec<String> = Vec::new();
    let mut current = Some(error);
    while let Some(one) = current {
        let message = one.to_string();
        let message = message.trim();
        if !message.is_empty() && !said.iter().any(|earlier| earlier.contains(message)) {
            said.push(message.to_owned());
        }
        current = one.source();
    }
    said.join(": ")
}

/// Whether SQLite said another connection holds the database: busy, or locked.
pub(crate) fn held(error: &rusqlite::Error) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
    )
}
