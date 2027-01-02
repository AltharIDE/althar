//! An automation that runs on an event: it looks every few minutes, keeps what was so when it was turned on, and starts a task
//! on each thing that came since, once.

use std::collections::{HashMap, HashSet};

use althar_kit::clock::iso_of_millis;
use althar_kit::time::{Zone, local_of};
use althar_record::rusqlite::Connection;
use althar_rt_read::automations::{Automation, all_paused};
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, Lane};

use super::super::Definition;
use super::super::events::{
    Around, Event, LookAt, ReadThrough, Sighted, Sighting, Unsighted, sight, time_of,
};
use super::occurrences::{self, Begins, Cause, Kept, Occurrence, Slot, Went};
use super::starting::Run;
use super::{Inner, limits, seen};

/// How often it looks.
const LISTEN: i64 = 5 * 60_000;

/// Things one run starts on at most: the rest wait for its next run.
pub(super) const A_RUN: usize = 5;

const NOTHING_YET: &str = "Nothing to run on: it hasn’t happened since it was turned on.";

/// When one that listens last looked, and for the time it was turned on: turned on again, it looks at once. And when each pull
/// request's comments were last read with all found there seen or run on (`LookAt::read`).
pub(super) struct Listened {
    at: i64,
    since: String,
    read: HashMap<String, i64>,
}

/// Each automation that listens.
pub(super) type Heard = HashMap<String, Listened>;

/// What a run starts on, the oldest first; and how many more wait for its next.
pub(super) struct Found {
    pub(super) subjects: Vec<Sighting>,
    pub(super) left: usize,
    /// Whether any place listed one at all.
    pub(super) has_any: bool,
    /// The repositories a listing of pull requests to review couldn't read to their end, each with how many were read.
    pub(super) short: Vec<(String, usize)>,
}

impl Found {
    /// A few of those found, as a run takes them.
    pub(super) fn of(mut fresh: Vec<Sighting>, most: usize) -> Self {
        let left = fresh.len().saturating_sub(most);
        fresh.truncate(most);
        Self {
            has_any: !fresh.is_empty(),
            subjects: fresh,
            left,
            short: Vec::new(),
        }
    }
}

/// A look's slot: its local time to the millisecond, `2026-10-21T09:05:00.250`, so two looks are never one.
pub(super) fn look_of(at: i64, zone: &Zone) -> String {
    let (second, milli) = (at.div_euclid(1_000) % 60, at.rem_euclid(1_000));
    format!("{}:{second:02}.{milli:03}", local_of(at, zone))
}

/// A look's slot for the hour it is in, where it is said once an hour at most: `2026-10-21T09`.
pub(super) fn hour_of(slot: &str) -> &str {
    slot.get(..13).unwrap_or(slot)
}

impl Inner {
    /// A look of one that runs on an event, or reviews pull requests as they open, where it is time for one: when it looks next. What it can't read is said once an
    /// hour, where it waits on the person; nothing is kept of a look that found nothing.
    pub(super) async fn listen(
        &self,
        (row, definition, since): (&Automation, &Definition, &str),
        event: &Event,
        (at, settled): (i64, i64),
        heard: &mut Heard,
    ) -> Result<i64, ActError> {
        // The clock set back since, it looks now: what it said then may be long to come.
        let last = heard.get(&row.id).filter(|last| last.since == since);
        let last = last.filter(|last| at >= last.at);
        if let Some(last) = last.filter(|last| at - last.at < LISTEN) {
            return Ok(last.at + LISTEN);
        }
        // Back from sleep, it waits for the computer to settle, as a time it slept through does.
        if at < settled {
            return Ok(settled);
        }
        let looks = Listened {
            at,
            since: since.to_owned(),
            read: last.map(|last| last.read.clone()).unwrap_or_default(),
        };
        let looks = heard.entry(row.id.clone()).insert_entry(looks).into_mut();
        let kept = row.clone();
        let read = move |connection: &Connection| {
            Ok((all_paused(connection)?, seen::seen(connection, &kept)?))
        };
        let (is_paused, seen) = self.reads.run(Lane::Background, read).await?;
        if !is_paused {
            let read = &mut looks.read;
            let of = (row, definition, since);
            if definition.hears() {
                self.hear(of, event, (at, read), seen).await?;
            } else {
                Box::pin(self.looks_for_reviews(of, at, seen)).await?;
            }
        }
        Ok(at + LISTEN)
    }

    /// Whether a run of it is going.
    pub(super) async fn is_going(&self, automation_id: &str) -> Result<bool, ActError> {
        let id = automation_id.to_owned();
        let going = move |connection: &Connection| limits::is_going(connection, &id);
        Ok(self.reads.run(Lane::Background, going).await?)
    }

    async fn sight(
        &self,
        event: &Event,
        at: &LookAt,
    ) -> Result<Result<Sighted, Unsighted>, ActError> {
        let around = Around {
            reads: &self.reads,
            connections: &self.connections,
        };
        Ok(Box::pin(sight(around, event, at)).await?)
    }

    /// Its first look since it was turned on keeps what is so already; each after runs on what it hasn't seen, as a slot of its
    /// own, and keeps it as seen once its run has it. Where the look read everything, what no longer holds is let go, to run
    /// again once it holds again.
    async fn hear(
        &self,
        (row, definition, since): (&Automation, &Definition, &str),
        event: &Event,
        (at, read): (i64, &mut HashMap<String, i64>),
        seen: Option<HashSet<String>>,
    ) -> Result<(), ActError> {
        let look = LookAt {
            automation_id: row.id.clone(),
            project_id: row.project_id.clone(),
            since: since.to_owned(),
            read: read.clone(),
            is_first: seen.is_none(),
            seen: seen.clone().unwrap_or_default(),
        };
        let sighted = match self.sight(event, &look).await? {
            Ok(sighted) => sighted,
            Err(unsighted) => {
                if !unsighted.is_passing {
                    self.could_not_read(row, at, &unsighted.why).await?;
                }
                return Ok(());
            }
        };
        if !sighted.is_passing && !sighted.failed.is_empty() {
            self.could_not_read(row, at, &sighted.failed.join(" "))
                .await?;
        }
        let Some(seen) = seen else {
            if !sighted.failed.is_empty() {
                return Ok(());
            }
            let keys: Vec<String> = sighted.sightings.into_iter().map(|one| one.key).collect();
            let (row, since) = (row.clone(), since.to_owned());
            let keeping = self.ledger.write(None, move |writing| {
                seen::starts_with(writing, &row, &since, &keys)
            });
            keeping.await?;
            read.extend(sighted.read.into_iter().map(|one| (one.on, at)));
            return Ok(());
        };
        let mut handled = self.keeps_up((row, since), &sighted, seen).await?;
        let through = sighted.read;
        read_through(&through, &handled, (at, read));
        let fresh = fresh(sighted.sightings, &handled);
        // Its last run still going, what came waits for the next look, which finds it again.
        if fresh.is_empty() || self.is_going(&row.id).await? {
            return Ok(());
        }
        let slot = look_of(at, &self.zone());
        let found = Some(Ok(Found::of(fresh, A_RUN)));
        let of = (Cause::Schedule, Some(slot.as_str()));
        self.fire(row, definition, of, at, found).await?;
        handled.extend(self.keep_what_ran((row, since), slot).await?);
        read_through(&through, &handled, (at, read));
        Ok(())
    }

    /// Lets go of what isn't so any more, and keeps as seen what its own runs did, which it never runs on, and what was so
    /// before it was turned on, past where its first look read. All it has seen, then.
    async fn keeps_up(
        &self,
        (row, since): (&Automation, &str),
        sighted: &Sighted,
        mut seen: HashSet<String>,
    ) -> Result<HashSet<String>, ActError> {
        let now: HashSet<&str> = sighted
            .sightings
            .iter()
            .map(|one| one.key.as_str())
            .collect();
        let gone = seen.iter().filter(|key| !now.contains(key.as_str()));
        let gone: Vec<String> = gone.filter(|_| sighted.is_whole).cloned().collect();
        let on = time_of(since);
        let was_before = |one: &Sighting| one.by.as_ref().is_some_and(|by| time_of(by) <= on);
        let known = sighted.sightings.iter();
        let known = known.filter(|one| one.is_own || was_before(one));
        let known = known.filter(|one| !seen.contains(&one.key));
        let known: Vec<String> = known.map(|one| one.key.clone()).collect();
        if gone.is_empty() && known.is_empty() {
            return Ok(seen);
        }
        seen.extend(known.iter().cloned());
        let (row, since) = (row.clone(), since.to_owned());
        let keeping = self.ledger.write(None, move |writing| {
            for key in &gone {
                seen::let_go(writing, &row.id, key)?;
            }
            for key in &known {
                seen::keep(writing, (&row.id, &row.project_id), &since, key)?;
            }
            Ok::<_, ActError>(())
        });
        keeping.await?;
        Ok(seen)
    }

    /// Keeps what its run has as seen, one whose task couldn't start too: the next look doesn't run on it again.
    async fn keep_what_ran(
        &self,
        (row, since): (&Automation, &str),
        slot: String,
    ) -> Result<Vec<String>, ActError> {
        let (row, since) = (row.clone(), since.to_owned());
        let keeping = self.ledger.write(None, move |writing| {
            let had = "SELECT subject FROM automation_occurrences WHERE automation_id = ?1 AND slot = ?2 AND subject <> ''";
            let had: Vec<String> = writing.read(|connection| {
                rows(connection, had, [&row.id, &slot], |row| row.get(0)).map_err(ActError::from)
            })?;
            for subject in &had {
                seen::keep(writing, (&row.id, &row.project_id), &since, subject)?;
            }
            Ok::<_, ActError>(had)
        });
        keeping.await
    }

    /// A look that couldn't read what it listens to, where that waits on the person: said once an hour, as a run that failed.
    pub(super) async fn could_not_read(
        &self,
        row: &Automation,
        at: i64,
        why: &str,
    ) -> Result<(), ActError> {
        let slot = local_of(at, &self.zone()).to_string();
        let (row, system) = (row.clone(), self.instance.system_id.clone());
        let keeping = self.ledger.write(None, move |writing| {
            let failed = Occurrence {
                row: &row,
                cause: Cause::Schedule,
                slot: Slot::At(hour_of(&slot)),
                subject: None,
                due: at,
                begins: Begins::Starting,
                reason: None,
            };
            occurrences::record(writing, &system, &failed)
        });
        match keeping.await? {
            Kept::As(id) => self.end(&id, Went::Failed, Some(why)).await,
            Kept::Had | Kept::Moved => Ok(()),
        }
    }

    /// What it runs on when asked to run now: the latest thing the event is so of that it hasn't run on.
    pub(super) async fn latest(
        &self,
        row: &Automation,
        event: &Event,
    ) -> Result<Result<Found, Unsighted>, ActError> {
        let look = LookAt {
            automation_id: row.id.clone(),
            project_id: row.project_id.clone(),
            since: row.since.clone().unwrap_or_else(|| iso_of_millis(0)),
            read: HashMap::new(),
            is_first: false,
            seen: HashSet::new(),
        };
        let sighted = match self.sight(event, &look).await? {
            Ok(sighted) => sighted,
            Err(unsighted) => return Ok(Err(unsighted)),
        };
        let id = row.id.clone();
        let had = move |connection: &Connection| {
            let had = "SELECT subject FROM automation_occurrences
                WHERE automation_id = ?1 AND subject <> '' AND state NOT IN ('skipped', 'missed')";
            rows(connection, had, [&id], |row| row.get(0))
        };
        let had: Vec<String> = self.reads.run(Lane::Background, had).await?;
        let had: HashSet<String> = had.into_iter().collect();
        let has_any = !sighted.sightings.is_empty();
        let mut fresh = sighted.sightings;
        fresh.retain(|one| !had.contains(&one.key) && !one.is_own);
        fresh.sort_by_key(|one| std::cmp::Reverse(time_of(&one.at)));
        fresh.truncate(1);
        Ok(Ok(Found {
            has_any,
            ..Found::of(fresh, 1)
        }))
    }

    /// Starts a task on each thing an event happened to, a run each; the slot's says what waits for later.
    pub(super) async fn start_tasks(
        &self,
        row: &Automation,
        definition: &Definition,
        run: Run<'_>,
        found: Found,
    ) -> Result<(), ActError> {
        if found.subjects.is_empty() {
            return self.end(run.id, Went::Nothing, Some(NOTHING_YET)).await;
        }
        let left = found.left;
        let left = (left > 0).then(|| format!("{left} more wait for its next run."));
        self.end(run.id, Went::Made, left.as_deref()).await?;
        for subject in found.subjects {
            let Kept::As(id) = self.keeps_one(row, run, &subject).await? else {
                continue;
            };
            let of = (row.project_id.as_str(), definition);
            self.start_or_fail(of, (&id, run.due), Some(&subject))
                .await?;
        }
        Ok(())
    }
}

/// Keeps each pull request whose comments a look read, at `at`, as read, where all found there was seen or run on: else a later
/// look finds what is left again.
fn read_through(
    through: &[ReadThrough],
    handled: &HashSet<String>,
    (at, read): (i64, &mut HashMap<String, i64>),
) {
    let is_read = |one: &&ReadThrough| one.found.iter().all(|key| handled.contains(key));
    read.extend(
        through
            .iter()
            .filter(is_read)
            .map(|one| (one.on.clone(), at)),
    );
}

/// What a look found that it hasn't seen, the oldest first, and the same thing twice in one look (a pull request in two of its
/// repositories' listings) once.
fn fresh(sightings: Vec<Sighting>, seen: &HashSet<String>) -> Vec<Sighting> {
    let mut fresh = sightings;
    fresh.retain(|one| !seen.contains(&one.key) && !one.is_own);
    fresh.sort_by_key(|one| time_of(&one.at));
    let mut had = HashSet::new();
    fresh.retain(|one| had.insert(one.key.clone()));
    fresh
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sighted(key: &str, at: &str, is_own: bool) -> Sighting {
        Sighting {
            key: key.to_owned(),
            title: key.to_owned(),
            at: at.to_owned(),
            is_own,
            ..Sighting::default()
        }
    }

    #[test]
    fn a_run_takes_the_oldest_of_what_came_since_a_few_at_once_and_none_twice() {
        let seen = HashSet::from(["seen".to_owned()]);
        let mut came = vec![
            sighted("seen", "2026-12-01T08:00:00Z", false),
            sighted("own", "2026-12-01T08:00:00Z", true),
            // An hour ahead, so it came before the next.
            sighted("second", "2026-12-01T10:02:00.500+01:00", false),
            sighted("third", "2026-12-01T09:03:00Z", false),
            sighted("first", "2026-12-01T09:01:00Z", false),
            sighted("first", "2026-12-01T09:01:00Z", false),
        ];
        for later in 4..=6 {
            came.push(sighted(
                &later.to_string(),
                &format!("2026-12-01T09:0{later}:00Z"),
                false,
            ));
        }
        let found = Found::of(fresh(came, &seen), A_RUN);
        let subjects: Vec<&str> = found.subjects.iter().map(|one| one.key.as_str()).collect();
        assert_eq!(subjects, ["first", "second", "third", "4", "5"]);
        assert_eq!(found.left, 1);
    }

    #[test]
    fn two_looks_are_never_one_slot_and_what_is_said_once_an_hour_has_its_hours() {
        let zone = Zone::named("Europe/Budapest");
        let at = 1_796_115_845_250;
        assert_eq!(look_of(at, &zone), "2026-12-01T10:04:05.250");
        assert_eq!(hour_of(&look_of(at, &zone)), "2026-12-01T10");
    }
}
