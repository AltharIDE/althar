//! A commit's checks run again (`host.rerun`, packages/runtime/src/workflow/changes/listening.ts). Once: that it is asked is
//! kept before its host is, so a stop in the middle leaves neither a second run nor an end nobody hears.

use althar_connectors::dates::date_parse;
use althar_connectors::model::{Check, CheckState};
use althar_kit::errors::ErrorCode;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Writing, fields, sql};
use althar_rt_place::code_hosts::checks::Outcome;
use althar_rt_read::Reading;
use althar_rt_read::standing::{STUCK_AFTER, checks_on};
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, Lane, ReadError};

use super::checks::{ended_at, ran_again, running_since};
use super::heard::{Heard, hear, line};
use super::look::Look;
use super::records::{Link, links_of};
use super::turns::Listening;
use crate::conflicts::rounds::is_under_way;
use crate::failed::Failed;
use crate::outward::Action;

/// That a host is being asked to run checks again, kept until it has answered.
pub(super) const ASKED: &str = "checks_rerun_asked";

/// Checks run again: how that is heard, and the line that says which.
#[derive(Clone, Debug)]
pub(super) struct Rerun {
    pub id: String,
    pub payload: Json,
    pub said: String,
}

impl Rerun {
    /// What was asked, as it was kept.
    fn read(kept: &str) -> Option<Self> {
        let kept = Json::parse(kept).ok()?;
        Some(Self {
            id: kept.text_of("id")?.to_owned(),
            payload: kept.get("rerun")?.clone(),
            said: kept.text_of("said")?.to_owned(),
        })
    }

    /// Its host has answered: they run again from now, or none of them does and nothing is kept of it.
    pub(super) fn answered(
        &self,
        writing: &Writing<'_>,
        (system_id, link): (&str, &Link),
        began: bool,
    ) -> Result<(), ActError> {
        writing.run(
            sql!(
                "DELETE FROM observations WHERE subject_type = 'external_link' AND subject_id = ?1 AND kind = ?2
                    AND json_extract(payload, '$.id') = ?3"
            ),
            (&link.id, ASKED, &self.id),
        )?;
        if began {
            let heard = Heard::new("checks_rerun", self.id.as_str(), self.payload.clone());
            hear(writing, system_id, link, &heard, Some(line(&self.said)))?;
        }
        Ok(())
    }
}

/// Whether checks that failed on a commit aren't over yet as far as Althar goes: it runs them again once itself, in case they
/// failed by chance (ADR-041).
pub(super) enum Again {
    /// They run again now, or will once the others on the commit have ended.
    Yet,
    /// These, by name, are run again no more: they failed again, or aren't Althar's to run.
    Over(Vec<String>),
    /// The pull request couldn't be looked at, or was seen at another commit: not known now.
    Unseen,
}

impl Listening {
    /// Whether the checks that failed on a commit of a pull request run again yet. It looks at the pull request first, so that
    /// is so whichever of the two sees them fail before the other. For whoever has the task to itself.
    pub(super) async fn run_again_yet(&self, link: &Link, sha: &str, failing: Vec<Check>) -> Again {
        if !self.looks_now(link).await {
            return Again::Unseen;
        }
        let (link, sha, now) = (link.clone(), sha.to_owned(), self.now());
        let looking = self
            .queries
            .read_afresh(Lane::Background, move |connection, reading| {
                again_on((connection, reading), &link, &sha, (&failing, now))
            });
        looking.await.unwrap_or_else(|error| {
            tracing::warn!(%error, "Could not read whether failed checks run again");
            Again::Unseen
        })
    }
}

fn names<'c>(checks: impl IntoIterator<Item = &'c Check>) -> Vec<String> {
    let names = checks.into_iter().map(|check| check.name.clone());
    names.collect()
}

fn again_on(
    (connection, reading): (&Connection, &Reading),
    link: &Link,
    sha: &str,
    (failing, now): (&[Check], i64),
) -> Result<Again, ReadError> {
    let mut links = links_of(connection, &link.task_id)?.into_iter();
    let Some(link) = links.find(|one| one.id == link.id && one.listening) else {
        return Ok(Again::Over(names(failing)));
    };
    // Run again already: each is waited for only until its new run shows. One that failed again, or that wasn't run again, is over,
    // whatever else still runs.
    if let Some(reran) = ran_again(connection, &link.id, sha)? {
        let over = names(failing.iter().filter(|check| !reran.is_before(check, now)));
        return Ok(match over.is_empty() {
            true => Again::Yet,
            false => Again::Over(over),
        });
    }
    let seen = link.seen()?;
    match seen.checks().filter(|checks| checks.sha == sha) {
        Some(checks) if checks.outcome == Outcome::Failed => {
            return Ok(Again::Over(names(failing)));
        }
        Some(checks) if checks.outcome == Outcome::Running => {}
        _ => return Ok(Again::Unseen),
    }
    // Others still run, for good where one waits for someone, as a manual approval does: past the time checks are stuck, what
    // failed is over.
    let since = running_since(connection, &link.id, sha)?;
    let since = since.and_then(|(since, _)| date_parse(&since));
    if since.is_some_and(|since| now - since >= STUCK_AFTER) {
        return Ok(Again::Over(names(failing)));
    }
    // Once all have ended the failed ones are run again, where they are its lead's to see through; those only
    // cancelled whoever's they are, and only where none failed.
    if is_under_way(connection, &link.task_id, Some(seen.url()))? {
        return Ok(Again::Over(names(failing)));
    }
    let (cancelled, failed): (Vec<&Check>, Vec<&Check>) =
        (failing.iter()).partition(|check| check.state == CheckState::Cancelled);
    if failed.is_empty() {
        return Ok(Again::Yet);
    }
    if !cancelled.is_empty() {
        return Ok(Again::Over(names(cancelled)));
    }
    let (_, each) = checks_on(connection, reading, &link.task_id)?;
    let theirs = each.iter().any(|one| one.link_id == link.id && one.again);
    Ok(match theirs && seen.conflicts() != Some(true) {
        true => Again::Yet,
        false => Again::Over(names(failed)),
    })
}

impl Look<'_> {
    /// Runs a commit's checks again, its thread saying so; whether its host began any.
    pub(super) async fn rerun(
        &self,
        sha: &str,
        checks: &[&Check],
        again: Rerun,
    ) -> Result<bool, Failed> {
        if checks.is_empty() {
            return Ok(false);
        }
        let asked = fields! { "rerun" => again.payload.clone(), "said" => again.said.as_str() };
        self.hear(ASKED, again.id.clone(), asked, None).await?;
        let began = self.run_again(sha, checks).await?;
        let (link, system) = (self.link.clone(), self.of.instance.system_id.clone());
        let answered =
            move |writing: &Writing<'_>| again.answered(writing, (&system, &link), began);
        self.of.ledger.write(None, answered).await?;
        Ok(began)
    }

    /// What an earlier look was asking when it stopped may be running: it is taken for what is, never asked again, and how it
    /// ends is heard, seen failed still where it never shows so.
    pub(super) async fn take_up_reruns(&self) -> Result<(), Failed> {
        let id = self.link.id.clone();
        let left = self
            .read(move |connection| {
                let kept: Vec<String> = rows(
                    connection,
                    "SELECT payload FROM observations WHERE subject_type = 'external_link' AND subject_id = ?1 AND kind = ?2",
                    [&id, ASKED],
                    |row| row.get(0),
                )?;
                Ok(kept)
            })
            .await?;
        if left.is_empty() {
            return Ok(());
        }
        let (link, system) = (self.link.clone(), self.of.instance.system_id.clone());
        let taking = move |writing: &Writing<'_>| {
            let left = left.iter().filter_map(|kept| Rerun::read(kept));
            for one in left {
                one.answered(writing, (&system, &link), true)?;
            }
            Ok::<_, ActError>(())
        };
        Ok(self.of.ledger.write(None, taking).await?)
    }

    /// Asks the host to run them, one after another; whether it began any. Each is asked once for the time it ended so. One
    /// asked as Althar stopped may be running: it is taken for one that is.
    async fn run_again(&self, sha: &str, checks: &[&Check]) -> Result<bool, Failed> {
        let mut any = false;
        for check in checks {
            let ended = ended_at(check).unwrap_or_default();
            let action = Action {
                project_id: self.link.project_id.clone(),
                subject: ("external_link", self.link.id.clone()),
                target: format!("{}:{}", self.link.product, self.repository.path.join("/")),
                operation: "rerun_check",
                key: format!("rerun:{}:{sha}:{}:{ended}", self.link.id, check.id),
                request: fields! { "sha" => sha, "check" => check.name.as_str() },
                retryable: false,
                again: None,
            };
            let asked = self.host.rerun(self.repository, check);
            any |= match self.of.outside.act(action, None, |_| true, asked).await {
                Ok(began) => began,
                Err(Failed::Host(_)) => false,
                Err(Failed::Act(ActError::Refused(code)))
                    if *code == ErrorCode::OutwardUncertain =>
                {
                    true
                }
                Err(error) => return Err(error),
            };
        }
        Ok(any)
    }
}
