//! The statements the store's readers run, each with the lane it was read in, for a harness that asks whether each finds its
//! rows by an index: heard from the first ask on. Only in a build with the `heard` feature, which none for people has.

use std::sync::{Mutex, PoisonError};

use rusqlite::Connection;
use rusqlite::trace::{TraceEvent, TraceEventCodes};

use crate::readers::Lane;

static HEARD: Mutex<Option<Vec<(&'static str, String)>>> = Mutex::new(None);

/// Each statement read since last asked and its lane, as often as it was run, in order; none the first time, when it begins to
/// hear.
pub fn heard() -> Vec<(&'static str, String)> {
    let mut heard = HEARD.lock().unwrap_or_else(PoisonError::into_inner);
    heard.replace(Vec::new()).unwrap_or_default()
}

/// Hears what a lane's connection reads.
pub(crate) fn hear(lane: Lane, connection: &mut Connection) -> rusqlite::Result<()> {
    let hear = match lane {
        Lane::Interactive => |event: TraceEvent<'_>| said(Lane::Interactive, event),
        Lane::Background => |event: TraceEvent<'_>| said(Lane::Background, event),
    };
    connection.trace_v2(TraceEventCodes::SQLITE_TRACE_STMT, Some(hear))
}

fn said(lane: Lane, event: TraceEvent<'_>) {
    if let TraceEvent::Stmt(statement, _) = event
        && let Some(heard) = &mut *HEARD.lock().unwrap_or_else(PoisonError::into_inner)
    {
        heard.push((lane.name(), statement.sql().into_owned()));
    }
}
