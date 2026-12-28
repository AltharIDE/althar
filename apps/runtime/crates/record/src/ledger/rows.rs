//! The small writes every module shares (packages/runtime/src/store/records/records.ts, `change`): a row made, and a row
//! changed with its next revision, in one statement each.

use rusqlite::types::{ToSqlOutput, Value, ValueRef};
use rusqlite::{OptionalExtension, ToSql, params_from_iter};

use crate::ledger::statement::kept_by_its_module;
use crate::ledger::{Statement, WriteError, Writing};

/// Columns of a table's row, each with what it is to hold, in the order they are written: made by [`crate::set`], which
/// refuses, as it compiles, a column that is its table's own module's.
#[derive(Clone, Debug)]
pub struct Set {
    table: &'static str,
    columns: Vec<(&'static str, Value)>,
}

/// Columns of a row of a table, each with what it is to hold, as `set!("tasks"; "title" => title, "note" if note)`: one
/// given with `if` is left as the row has it, or the table's default, where there is none. A column whose table's own
/// module writes it ([`crate::states`]) doesn't compile.
#[macro_export]
macro_rules! set {
    ($table:literal; $($column:literal $(if $maybe:expr)? $(=> $value:expr)?),* $(,)?) => {{
        #[allow(unused_mut)]
        let mut set = $crate::ledger::Set::of($table);
        $(
            const { $crate::ledger::may_set($table, $column) };
            $(if let Some(value) = $maybe { set = set.with($column, value); })?
            $(set = set.with($column, $value);)?
        )*
        set
    }};
}

/// Holds a column to be one any module may write, for [`crate::set`].
#[doc(hidden)]
pub const fn may_set(table: &str, column: &str) {
    assert!(
        !kept_by_its_module(table, column),
        "this column is its table's own module's to write (althar_record::states)"
    );
}

impl Set {
    /// None yet, of `table`'s.
    #[doc(hidden)]
    pub fn of(table: &'static str) -> Self {
        Self {
            table,
            columns: Vec::new(),
        }
    }

    /// With `column` holding `value`. Called by [`crate::set`], which has checked whose it is.
    #[doc(hidden)]
    #[must_use]
    pub fn with(mut self, column: &'static str, value: impl Into<Value>) -> Self {
        self.columns.push((column, value.into()));
        self
    }

    /// These, then `more`'s.
    #[must_use]
    pub fn and(mut self, more: Set) -> Self {
        self.columns.extend(more.columns);
        self
    }

    /// Whether it says none.
    pub fn is_empty(&self) -> bool {
        self.columns.is_empty()
    }

    fn values(&self) -> impl Iterator<Item = &Value> {
        self.columns.iter().map(|(_, value)| value)
    }
}

/// A table whose rows carry a revision (`revisionedTables`): every row that changes state has one, and a change records
/// its new revision with the change. `tests/schema.rs` holds the list to the schema.
macro_rules! revisioned {
    ($($table:ident = $name:literal by $key:literal,)+) => {
        /// A table whose rows carry a revision.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Table {
            $(#[doc = concat!("`", $name, "`.")] $table,)+
        }

        impl Table {
            /// Every one, in the TypeScript's order.
            pub const ALL: &'static [Table] = &[$(Table::$table,)+];

            /// Its name in the store.
            pub const fn name(self) -> &'static str {
                match self { $(Table::$table => $name,)+ }
            }

            fn named(name: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|table| table.name() == name)
            }

            /// The column its rows are found by.
            const fn key(self) -> &'static str {
                match self { $(Table::$table => $key,)+ }
            }
        }
    };
}

revisioned! {
    ClientDevices = "client_devices" by "device_id",
    Approvers = "approvers" by "id",
    Errands = "errands" by "id",
    FollowedPulls = "followed_pulls" by "id",
    Projects = "projects" by "id",
    ProjectSettings = "project_settings" by "project_id",
    ProjectNotes = "project_notes" by "id",
    Instructions = "instructions" by "id",
    Runnables = "runnables" by "id",
    Tasks = "tasks" by "id",
    TaskRepositoryRequirements = "task_repository_requirements" by "id",
    TaskPlans = "task_plans" by "id",
    Runs = "runs" by "id",
    RunAttempts = "run_attempts" by "id",
    Folders = "folders" by "id",
    WorkflowExecutions = "workflow_executions" by "id",
    Nodes = "nodes" by "id",
    NodeAttempts = "node_attempts" by "id",
    Threads = "threads" by "id",
    UserInputs = "user_inputs" by "id",
    TurnDeliveries = "turn_deliveries" by "id",
    ThreadItems = "thread_items" by "id",
    AgentAccounts = "agent_accounts" by "id",
    AgentInstallations = "agent_installations" by "id",
    ProviderSessions = "provider_sessions" by "id",
    Processes = "processes" by "id",
    PermissionRequests = "permission_requests" by "id",
    AttentionRequests = "attention_requests" by "id",
    Findings = "findings" by "id",
    ChangeSets = "change_sets" by "id",
    RepositoryChanges = "repository_changes" by "id",
    WorkItems = "work_items" by "id",
    MutationReceipts = "mutation_receipts" by "id",
    Connections = "connections" by "id",
    ExternalLinks = "external_links" by "id",
    IssueDrafts = "issue_drafts" by "id",
    IssueChanges = "issue_changes" by "id",
    ConflictResolutions = "conflict_resolutions" by "id",
    ReviewDrafts = "review_drafts" by "id",
    Automations = "automations" by "id",
    AutomationOccurrences = "automation_occurrences" by "id",
    SettingChanges = "setting_changes" by "id",
}

/// The tables whose rows are made by their own modules, where their lifecycles start ([`crate::states`]). A link's is
/// made anywhere, with the columns its module gives (`states::links::seen`).
const MADE_BY_THEIR_MODULES: [&str; 7] = [
    "tasks",
    "task_plans",
    "runs",
    "node_attempts",
    "attention_requests",
    "review_drafts",
    "issue_drafts",
];

/// A table that can't be written this way.
fn not_a_table_to(table: &'static str, write: &str) -> WriteError {
    rusqlite::Error::InvalidParameterName(format!("no module may {write} {table} this way")).into()
}

/// A value a statement is given, as one of the store's.
struct Given<'a>(&'a Value);

impl ToSql for Given<'_> {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::Borrowed(ValueRef::from(self.0)))
    }
}

impl Writing<'_> {
    /// Makes a row.
    pub fn insert(&self, row: &Set) -> Result<(), WriteError> {
        if MADE_BY_THEIR_MODULES.contains(&row.table) {
            return Err(not_a_table_to(row.table, "make a row of"));
        }
        self.insert_kept(row)
    }

    /// Makes a row, whoever's its table is: for `states`.
    pub(crate) fn insert_kept(&self, row: &Set) -> Result<(), WriteError> {
        let columns: Vec<&str> = row.columns.iter().map(|(column, _)| *column).collect();
        let places = vec!["?"; columns.len()].join(", ");
        let sql = format!(
            "INSERT INTO {} ({}) VALUES ({places})",
            row.table,
            columns.join(", ")
        );
        self.transaction
            .prepare_cached(&sql)?
            .execute(params_from_iter(row.values().map(Given)))?;
        Ok(())
    }

    /// Changes a row and moves its revision on, in one statement: its new revision. `RowNotFound` where there is none.
    pub fn change(&self, id: &str, set: &Set) -> Result<i64, WriteError> {
        if (set.columns.iter()).any(|(column, _)| kept_by_its_module(set.table, column)) {
            return Err(not_a_table_to(set.table, "move a row of"));
        }
        self.change_there(id, set)
    }

    /// Changes a row, whoever's its columns are: for `states`.
    pub(crate) fn change_there(&self, id: &str, set: &Set) -> Result<i64, WriteError> {
        self.change_kept(id, set, None)?
            .ok_or_else(|| WriteError::RowNotFound {
                table: set.table,
                id: id.to_owned(),
            })
    }

    /// Changes a row that stands in one of the states `from`, or in any: its new revision, or none where there is none.
    pub(crate) fn change_kept(
        &self,
        id: &str,
        set: &Set,
        from: Option<&[&str]>,
    ) -> Result<Option<i64>, WriteError> {
        let table =
            Table::named(set.table).ok_or_else(|| not_a_table_to(set.table, "change a row of"))?;
        let mut assigned = String::new();
        for (column, _) in &set.columns {
            assigned.push_str(column);
            assigned.push_str(" = ?, ");
        }
        let standing = from.map_or_else(String::new, |from| {
            format!(" AND state IN ({})", vec!["?"; from.len()].join(", "))
        });
        let sql = format!(
            "UPDATE {} SET {assigned}revision = revision + 1 WHERE {} = ?{standing} RETURNING revision",
            table.name(),
            table.key()
        );
        let mut given: Vec<Value> = set.values().cloned().collect();
        given.push(Value::Text(id.to_owned()));
        given.extend((from.into_iter().flatten()).map(|state| Value::Text((*state).to_owned())));
        Ok(self
            .transaction
            .prepare_cached(&sql)?
            .query_row(params_from_iter(given.iter().map(Given)), |row| row.get(0))
            .optional()?)
    }

    /// Moves a row from the revision its caller read to the next one (`bumpRevision`), or fails where someone else got
    /// there first.
    pub fn bump(&self, table: Table, id: &str, expected: i64) -> Result<i64, WriteError> {
        let (name, key) = (table.name(), table.key());
        let sql = format!(
            "UPDATE {name} SET revision = revision + 1 WHERE {key} = ? AND revision = ? RETURNING revision"
        );
        let moved = self
            .transaction
            .prepare_cached(&sql)?
            .query_row((id, expected), |row| row.get(0))
            .optional()?;
        if let Some(revision) = moved {
            return Ok(revision);
        }
        let stands = self
            .transaction
            .prepare_cached(&format!("SELECT revision FROM {name} WHERE {key} = ?"))?
            .query_row([id], |row| row.get(0))
            .optional()?;
        let id = id.to_owned();
        Err(match stands {
            None => WriteError::RowNotFound { table: name, id },
            Some(actual) => WriteError::RevisionConflict {
                table: name,
                id,
                expected,
                actual,
            },
        })
    }

    /// Runs a statement written by hand ([`crate::sql`]): how many rows it wrote.
    pub fn run(
        &self,
        statement: Statement,
        params: impl rusqlite::Params,
    ) -> Result<usize, WriteError> {
        Ok(self
            .transaction
            .prepare_cached(statement.text())?
            .execute(params)?)
    }
}
