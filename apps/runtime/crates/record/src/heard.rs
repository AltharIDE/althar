//! The statements the screens' reader runs, for a harness that asks whether each finds its rows by an index: heard from the
//! first ask on. Only in a build with the `heard` feature, which none for people has.

use std::sync::{Mutex, PoisonError};

use rusqlite::Connection;
use rusqlite::trace::{TraceEvent, TraceEventCodes};

static HEARD: Mutex<Option<Vec<String>>> = Mutex::new(None);

/// Each statement read since last asked, as often as it was run, in order; none the first time, when it begins to hear.
pub fn heard() -> Vec<String> {
    let mut heard = HEARD.lock().unwrap_or_else(PoisonError::into_inner);
    heard.replace(Vec::new()).unwrap_or_default()
}

/// Hears what a connection reads.
pub(crate) fn hear(connection: &mut Connection) -> rusqlite::Result<()> {
    let hear = |event: TraceEvent<'_>| {
        if let TraceEvent::Stmt(statement, _) = event
            && let Some(heard) = &mut *HEARD.lock().unwrap_or_else(PoisonError::into_inner)
        {
            heard.push(statement.sql().into_owned());
        }
    };
    connection.trace_v2(TraceEventCodes::SQLITE_TRACE_STMT, Some(hear))
}
