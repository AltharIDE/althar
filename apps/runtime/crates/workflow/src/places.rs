//! How many agents may work at once on this computer, as Settings has it (`atOnce`,
//! packages/runtime/src/workflow/busy/busy.ts), and the person's own number set.

use althar_kit::machine::at_once::{AtOnce, at_once_for, clamp};
use althar_kit::machine::size::Size;
use althar_record::rusqlite::Connection;
use althar_record::{Writing, sql};
use althar_rt_read::standing::line::on_workers::at_once_key;
use althar_rt_read::standing::line::{KEY, own};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

/// How many agents work at once, as Settings has it: the person's own number, else the machine's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capacity {
    pub count: i64,
    /// The person's own, where they set one.
    pub own: Option<i64>,
    /// What this machine is good for.
    pub machine: AtOnce,
}

/// How many agents may work at once on `machine` (`atOnce`).
pub fn at_once(connection: &Connection, machine: Size) -> Result<Capacity, ReadError> {
    let kept = "SELECT value FROM settings WHERE key = 'agents_at_once'";
    let kept: Option<String> = first(connection, kept, [], |row| row.get(0))?;
    let own = kept.as_deref().and_then(own);
    let machine = at_once_for(machine);
    Ok(Capacity {
        count: own.unwrap_or(machine.count),
        own,
        machine,
    })
}

/// Sets the person's own number, or, none, goes back to the machine's. Those told look at what waits again.
pub fn set_at_once(writing: &Writing<'_>, count: Option<i64>) -> Result<(), ActError> {
    keep(writing, KEY, count)
}

/// Sets the person's own number for one of the workspace's workers, or, none, goes back to what it is good for. The cards of what
/// waits for it say so once they are read again ([`crate::busy::Busy::says_again`]).
pub fn set_worker_at_once(
    writing: &Writing<'_>,
    worker_id: &str,
    count: Option<i64>,
) -> Result<(), ActError> {
    keep(writing, &at_once_key(worker_id), count)
}

/// The person's own number for one of the workspace's workers, where they set one.
pub fn worker_own(connection: &Connection, worker_id: &str) -> Result<Option<i64>, ReadError> {
    let kept = "SELECT value FROM settings WHERE key = ?1";
    let kept: Option<String> = first(connection, kept, [at_once_key(worker_id)], |row| row.get(0))?;
    Ok(kept.as_deref().and_then(own))
}

fn keep(writing: &Writing<'_>, key: &str, count: Option<i64>) -> Result<(), ActError> {
    let Some(count) = count else {
        writing.run(sql!("DELETE FROM settings WHERE key = ?1"), [key])?;
        return Ok(());
    };
    let (count, at) = (clamp(count).to_string(), writing.timestamp()?);
    writing.run(
        sql!(
            "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
              ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at"
        ),
        [key, &count, &at],
    )?;
    Ok(())
}
