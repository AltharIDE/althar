//! What the watchers of errands noted already, so a restart or another sweep doesn't say it again (packages/runtime/src/
//! connections/errands/errandWake.ts).

use std::time::Duration;

use althar_domain::kinds;
use althar_record::{Writing, set};
use althar_rt_store::ActError;
use althar_rt_store::reads::first;

use super::{Errands, seen_in};

/// How often its thread is woken again for a step still waiting to be taken.
pub(crate) const WAKES_EVERY: Duration = Duration::from_secs(60 * 60);

/// What is noted, by its project, its kind and what it is of.
type Of<'a> = (&'a str, &'static str, &'a str);

/// Whether it is the first time for this one and `bucket`, noted then.
fn once_for(
    writing: &Writing<'_>,
    (project_id, kind, subject): Of<'_>,
    bucket: &str,
) -> Result<bool, ActError> {
    let before: Option<i64> = seen_in(writing, |connection| {
        let before = "SELECT 1 FROM observations WHERE subject_type = ?1 AND subject_id = ?2 AND kind = ?3 LIMIT 1";
        first(connection, before, [kind, subject, bucket], |row| {
            row.get(0)
        })
    })?;
    if before.is_some() {
        return Ok(false);
    }
    writing.insert(&set!("observations";
        "id" => writing.id::<kinds::Observation>()?,
        "project_id" => project_id.to_owned(),
        "subject_type" => kind.to_owned(),
        "subject_id" => subject.to_owned(),
        "kind" => bucket.to_owned(),
        "payload" => "{}".to_owned(),
        "source" => "althar".to_owned(),
        "observed_at" => writing.timestamp()?,
    ))?;
    Ok(true)
}

/// Whether it is the first time in each `every`.
pub(super) fn once_in(
    writing: &Writing<'_>,
    of: Of<'_>,
    every: Duration,
) -> Result<bool, ActError> {
    let bucket = writing.millis() / every.as_millis() as i64;
    once_for(writing, of, &bucket.to_string())
}

impl Errands {
    /// Whether it is the first time for this one and `bucket`, noted then.
    pub(crate) async fn once(
        &self,
        (project_id, kind, subject): Of<'_>,
        bucket: &str,
    ) -> Result<bool, ActError> {
        let (project, subject) = (project_id.to_owned(), subject.to_owned());
        let bucket = bucket.to_owned();
        let noting =
            move |writing: &Writing<'_>| once_for(writing, (&project, kind, &subject), &bucket);
        self.ledger.write(None, noting).await
    }

    /// Whether it is the first time in each `every`, noted then.
    pub(crate) async fn once_in(
        &self,
        (project_id, kind, subject): Of<'_>,
        every: Duration,
    ) -> Result<bool, ActError> {
        let (project, subject) = (project_id.to_owned(), subject.to_owned());
        let noting =
            move |writing: &Writing<'_>| once_in(writing, (&project, kind, &subject), every);
        self.ledger.write(None, noting).await
    }
}
