//! What an automation that runs on an event has seen (`automation_seen`): what was so already when it was turned on, and what
//! it has run on since, so that nothing starts it twice. A row with no subject says that it has looked since then.

use std::collections::HashSet;

use althar_record::rusqlite::Connection;
use althar_record::{Writing, sql};
use althar_rt_read::automations::Automation;
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, ReadError};

/// What it has seen since it was last turned on; none where it hasn't looked whole since, so its next look keeps what it finds
/// rather than running on it.
pub(super) fn seen(
    connection: &Connection,
    row: &Automation,
) -> Result<Option<HashSet<String>>, ReadError> {
    let sql = "SELECT subject, since FROM automation_seen WHERE automation_id = ?1";
    let kept: Vec<(String, String)> = rows(connection, sql, [&row.id], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?;
    let has_looked = kept
        .iter()
        .any(|(subject, since)| subject.is_empty() && Some(since) == row.since.as_ref());
    let subjects = kept.into_iter().map(|(subject, _)| subject);
    Ok(has_looked.then(|| subjects.filter(|subject| !subject.is_empty()).collect()))
}

/// Keeps something as seen, for an automation turned on at `since`.
pub(super) fn keep(
    writing: &Writing<'_>,
    (automation_id, project_id): (&str, &str),
    since: &str,
    subject: &str,
) -> Result<(), ActError> {
    let at = writing.timestamp()?;
    writing.run(
        sql!(
            "INSERT OR IGNORE INTO automation_seen (automation_id, project_id, subject, since, listed_at)
             VALUES (?1, ?2, ?3, ?4, ?5)"
        ),
        [automation_id, project_id, subject, since, &at],
    )?;
    Ok(())
}

/// Lets go of what isn't so any more, to run on it again once it is.
pub(super) fn let_go(
    writing: &Writing<'_>,
    automation_id: &str,
    subject: &str,
) -> Result<(), ActError> {
    let gone = sql!("DELETE FROM automation_seen WHERE automation_id = ?1 AND subject = ?2");
    writing.run(gone, [automation_id, subject])?;
    Ok(())
}

/// Keeps what was so when it started listening, in place of what was before it was last turned on.
pub(super) fn starts_with(
    writing: &Writing<'_>,
    row: &Automation,
    since: &str,
    subjects: &[String],
) -> Result<(), ActError> {
    let before = sql!("DELETE FROM automation_seen WHERE automation_id = ?1");
    writing.run(before, [&row.id])?;
    let of = (row.id.as_str(), row.project_id.as_str());
    for subject in std::iter::once("").chain(subjects.iter().map(String::as_str)) {
        keep(writing, of, since, subject)?;
    }
    Ok(())
}
