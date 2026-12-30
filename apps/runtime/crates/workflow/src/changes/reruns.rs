//! A commit's checks run again (`host.rerun`, packages/runtime/src/workflow/changes/listening.ts). Once: that it is asked is
//! kept before its host is, so a stop in the middle leaves neither a second run nor an end nobody hears.

use althar_connectors::model::Check;
use althar_kit::errors::ErrorCode;
use althar_record::json::Json;
use althar_record::{Writing, fields, sql};
use althar_rt_place::code_hosts::checks::Outcome;
use althar_rt_read::standing::checks_on;
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, Lane};

use super::checks::{ended_at, ran_again};
use super::heard::{Heard, hear, line};
use super::look::Look;
use super::records::{Link, links_of};
use super::turns::Listening;
use crate::failed::Failed;
use crate::outward::Action;

/// That a host is being asked to run checks again, kept until it has answered.
const ASKED: &str = "checks_rerun_asked";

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
    fn answered(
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

impl Listening {
    /// Whether the checks that failed on a commit of a pull request aren't over yet as far as Althar goes: it runs them again
    /// once itself, in case they failed by chance (ADR-041), or they run again now. It looks at the pull request first, so that
    /// is so whichever of the two sees them fail before the other. For whoever has the task to itself.
    pub(super) async fn run_again_yet(&self, link: &Link, sha: &str) -> bool {
        self.looks_now(link).await;
        let (task, id, sha) = (link.task_id.clone(), link.id.clone(), sha.to_owned());
        let looking = self
            .queries
            .read_afresh(Lane::Background, move |connection, reading| {
                let mut links = links_of(connection, &task)?.into_iter();
                let Some(link) = links.find(|link| link.id == id && link.listening) else {
                    return Ok(false);
                };
                let checks = link.seen()?.checks();
                if !checks
                    .is_some_and(|checks| checks.sha == sha && checks.outcome == Outcome::Running)
                {
                    return Ok(false);
                }
                if ran_again(connection, &id, &sha)?.is_some() {
                    return Ok(true);
                }
                // Others still run: these are run again once all have ended, where they are its lead's to see through.
                let (_, each) = checks_on(connection, reading, &task)?;
                Ok(each.iter().any(|one| one.link_id == id && one.open))
            });
        looking.await.unwrap_or_else(|error| {
            tracing::warn!(%error, "Could not read whether failed checks run again");
            false
        })
    }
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
