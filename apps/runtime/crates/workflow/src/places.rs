//! The places agents take on this computer, and the line for them (packages/runtime/src/workflow/busy/busy.ts), as far as
//! they are known with no agent at work and nothing waiting: which is all there is until sessions and runs are ported. Where
//! the record says otherwise, both are refused rather than said wrong.

use althar_kit::machine::at_once::{AtOnce, MOST, at_once_for};
use althar_kit::machine::size::Size;
use althar_record::rusqlite::Connection;
use althar_record::{Writing, sql};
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

/// The person's number as it is kept: only digits, held within what may be.
fn own(kept: &str) -> Option<i64> {
    let digits = !kept.is_empty() && kept.bytes().all(|byte| byte.is_ascii_digit());
    // One too long to read is more than the most.
    digits.then(|| kept.parse::<i64>().unwrap_or(MOST).clamp(1, MOST))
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

/// Refuses where the record has an agent at work or on its way, or anything that waits for a place.
pub fn none_at_work(connection: &Connection) -> Result<(), ReadError> {
    let sql = "SELECT 1 WHERE EXISTS (SELECT 1 FROM runs WHERE state IN ('admitted', 'running', 'suspended'))
        OR EXISTS (SELECT 1 FROM threads WHERE waits_for_place IS NOT NULL)
        OR EXISTS (SELECT 1 FROM provider_sessions WHERE state IN ('starting', 'active'))
        OR EXISTS (SELECT 1 FROM conflict_resolutions WHERE state = 'resolving')
        OR EXISTS (SELECT 1 FROM merge_reviews WHERE state IN ('owed', 'running'))
        OR EXISTS (SELECT 1 FROM attention_requests WHERE state = 'answered' AND json_extract(payload, '$.waitsForPlace') IS NOT NULL)";
    match first(connection, sql, [], |_| Ok(()))? {
        Some(()) => Err(ReadError::Owed("agents at work and what waits for a place")),
        None => Ok(()),
    }
}

/// Puts a project's tasks in the order they would stand in the line without the person's: those that wait are told, and
/// none does while nothing waits.
pub fn oldest_first(writing: &Writing<'_>, project_id: &str) -> Result<(), ActError> {
    writing.read(|connection| Ok::<_, ActError>(none_at_work(connection)?))?;
    writing.run(
        sql!("UPDATE tasks SET line_at = NULL WHERE project_id = ?1 AND line_at IS NOT NULL"),
        [project_id],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::own;

    #[test]
    fn keeps_the_persons_number_within_what_may_be() {
        let kept = [
            "",
            "4",
            "0",
            "40",
            "4.5",
            " 4",
            "-1",
            "99999999999999999999",
        ];
        let read = kept.map(own);
        let all = [None, Some(4), Some(1), Some(16), None, None, None, Some(16)];
        assert_eq!(read, all);
    }
}
