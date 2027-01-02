//! `move` and `make` (packages/runtime/src/store/records/records.ts), for the modules beside this one.

use althar_domain::{Lifecycle, Vocabulary};
use rusqlite::OptionalExtension;

use crate::ledger::{Set, WriteError, Writing};

/// A move of a row's state along its lifecycle, from wherever it stands.
#[derive(Clone, Debug)]
pub struct Move<S> {
    /// Where it goes.
    pub to: S,
    /// What else changes with its state.
    pub set: Set,
    /// Whose move it is, said with an edge its lifecycle forbids: the module and function that make it, as `Runs.started`.
    pub by: &'static str,
}

/// A move only from where `from` says the row may stand: one that stands anywhere else is left as it is.
#[derive(Clone, Debug)]
pub struct MoveFrom<'a, S> {
    /// Where it may move from.
    pub from: &'a [S],
    /// The move.
    pub edge: Move<S>,
}

impl Writing<'_> {
    /// Makes a row in `state`, one its lifecycle says its rows start in, with what else `columns` holds.
    pub(super) fn make<S: Vocabulary>(
        &self,
        lifecycle: &Lifecycle<S>,
        table: &'static str,
        state: S,
        columns: Set,
        by: &str,
    ) -> Result<(), WriteError> {
        self.making
            .moves()
            .check_make(lifecycle, table, state, by)?;
        self.insert_kept(&columns.with("state", state.as_str().to_owned()))
    }

    /// Moves a row's state from where `from` says, or from wherever it stands, with what else changes and its next
    /// revision, in one statement, so of two moves from one state only one is made. Its new revision, or none where the
    /// row stood elsewhere or isn't there.
    pub(super) fn move_row<S: Vocabulary>(
        &self,
        lifecycle: &Lifecycle<S>,
        table: &'static str,
        id: &str,
        from: Option<&[S]>,
        edge: Move<S>,
    ) -> Result<Option<i64>, WriteError> {
        let Move { to, set, by } = edge;
        let set = set.with("state", to.as_str().to_owned());
        let write = |from: &[&str]| -> Result<Option<i64>, WriteError> {
            if from.is_empty() {
                return Ok(None);
            }
            self.change_kept(id, &set, Some(from))
        };
        let named: Option<Vec<&str>> =
            from.map(|from| from.iter().map(|state| state.as_str()).collect());
        let candidates =
            (named.clone()).unwrap_or_else(|| lifecycle.states().map(S::as_str).collect());
        let drawn: Vec<&str> = (candidates.iter().copied())
            .filter(|state| lifecycle.drawn(state, to))
            .collect();
        let moved = write(&drawn)?;
        if moved.is_some() || (named.is_some() && drawn.len() == candidates.len()) {
            return Ok(moved);
        }
        // It stood where no edge the lifecycle draws starts, or elsewhere than `from`, or isn't there: where it stands says
        // which.
        let stands: Option<String> = self
            .transaction
            .prepare_cached(&format!("SELECT state FROM {table} WHERE id = ?"))?
            .query_row([id], |row| row.get(0))
            .optional()?;
        let Some(stood) = stands
            .filter(|stood| (named.as_ref()).is_none_or(|named| named.contains(&stood.as_str())))
        else {
            return Ok(None);
        };
        self.transaction.execute_batch("SAVEPOINT forbidden_move")?;
        let made = write(&[&stood]).and_then(|revision| {
            // Said once it is made: a move the store refuses fails as it did, and says nothing of an edge.
            let moves = self.making.moves();
            moves.check_move(lifecycle, &stood, to, by, id)?;
            Ok(revision)
        });
        // Refused, the move is taken back, for a caller that goes on past it in its transaction too.
        self.transaction.execute_batch(match made {
            Ok(_) => "RELEASE forbidden_move",
            Err(_) => "ROLLBACK TO forbidden_move; RELEASE forbidden_move",
        })?;
        made
    }

    /// `move_row` from wherever the row stands: `RowNotFound` where it isn't there.
    pub(super) fn move_there<S: Vocabulary>(
        &self,
        lifecycle: &Lifecycle<S>,
        table: &'static str,
        id: &str,
        edge: Move<S>,
    ) -> Result<i64, WriteError> {
        self.move_row(lifecycle, table, id, None, edge)?
            .ok_or_else(|| WriteError::RowNotFound {
                table,
                id: id.to_owned(),
            })
    }
}
