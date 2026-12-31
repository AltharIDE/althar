//! What becomes of a review's findings as its lead ends settling them (`settleFindings`, `carriedOn` and the settling part of
//! `finishStep`, packages/runtime/src/workflow/runs/runTools.ts), and where its task goes from there. A fix is checked only where
//! it needs it, never by another whole review (a task is a conversation plus parts): a tiny one isn't read again, and the pull
//! request names it; a bigger one gets one short check by the same reviewer, of the fixes alone. A finding that check reopened is
//! the lead's once more, and that second fix isn't read again.

use althar_domain::AggregateType;
use althar_record::json::Json;
use althar_record::{Writing, fields, set};
use althar_rt_place::settings::plans_and_reviews;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError, content};
use althar_wire::generated::PlansAndReviewsRoundsOut;
use futures_util::future::BoxFuture;

use super::Tools;
use crate::changes::review_shown::{Tiny, unreviewed_line};
use crate::failed::{Failed, refusal};
use crate::runs::record::Run;
use crate::runs::reviewing::{Reviewing, unsettled};
use crate::runs::service::Runs;
use crate::runs::steps::Now;
use crate::runs::stuck_info::{On, StepKind, StuckInfo};

/// What became of a finding, as the lead says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Settled {
    id: String,
    outcome: String,
    reason: Option<String>,
    commit: Option<String>,
}

/// What a report says became of each finding.
pub(super) fn settled_in(given: Option<&Json>) -> Vec<Settled> {
    let Some(Json::List(given)) = given else {
        return Vec::new();
    };
    let settled = given.iter().filter_map(|one| {
        let text = |name: &str| one.text_of(name).map(str::to_owned);
        Some(Settled {
            id: text("id")?,
            outcome: text("outcome")?,
            reason: text("reason"),
            commit: text("commit"),
        })
    });
    settled.collect()
}

/// Records what the lead did about each of the run's open findings it names: fixed, or set aside with its reason.
pub(super) fn settles(
    writing: &Writing<'_>,
    (run, actor): (&Run, &str),
    attempt_id: &str,
    settled: &[Settled],
) -> Result<(), ActError> {
    let at = writing.timestamp()?;
    for one in settled {
        let open = "SELECT 1 FROM findings f JOIN node_attempts a ON a.id = f.review_attempt_id JOIN nodes n ON n.id = a.node_id
          WHERE f.id = ?1 AND f.state = 'open' AND n.execution_id = ?2";
        let open = writing.read(|connection| {
            first(connection, open, [&one.id, &run.execution], |_| Ok(())).map_err(ActError::from)
        })?;
        if open.is_none() {
            continue;
        }
        let set = set!("findings";
            "state" => one.outcome.clone(),
            "settled_in_attempt_id" => attempt_id.to_owned(),
            "response" => one.reason.clone(),
            "settled_at" => at.clone(),
        );
        let revision = writing.change(&one.id, &set)?;
        let (kind, commit) = match one.outcome.as_str() {
            "fixed" => ("finding.fixed", Some(one.commit.clone())),
            _ => ("finding.set_aside", None),
        };
        let payload = fields! { "reason" => one.reason.clone(), "commit" if commit };
        let of = (AggregateType::Finding, one.id.as_str(), revision);
        run.record(writing, actor, of, (kind, payload))?;
    }
    Ok(())
}

impl Tools {
    /// Where a task goes from its lead's settling, `changed` where that changed the work: what the lead is told of it.
    pub(super) async fn goes_on_from_settling(
        &self,
        (run, now): (&Run, &Now),
        summary: &str,
        changed: bool,
    ) -> Result<&'static str, ActError> {
        let conclude = || -> BoxFuture<'_, Result<(), ActError>> {
            let runs = Runs(self.runs.clone());
            Box::pin(async move { runs.conclude(run).await })
        };
        if !changed {
            conclude().await?;
            return Ok("Althar has your summary. The task is ready for the person.");
        }
        let (its, attempt) = (run.clone(), now.attempt.id.clone());
        // Unsettled: open still, or set aside by this settle with no word why (a decline is deliberate only when explained).
        let left = self.read(move |connection| unsettled(connection, &its, &attempt));
        let left = left.await?;
        let changes = &self.runs.changes;
        let next = now.iteration + 1;
        if now.iteration == 0 {
            // Not read again only once every finding is settled: one left open, or set aside with no word why, gets the check as
            // a bigger fix does, and what's still unsettled after it goes back to the lead, then to the person.
            let tiny = match left {
                0 => changes.tiny_fix(run).await,
                _ => None,
            };
            if let Some(tiny) = tiny {
                self.keeps_tiny(&now.attempt.id, summary, &tiny).await?;
                self.accepts_ship_work(run).await?;
                conclude().await?;
                return Ok(
                    "Althar has your summary. Your fixes are small enough to need no check, so the task goes on to its end.",
                );
            }
            let reviewing = Reviewing {
                settled: Some(summary.to_owned()),
                ..Reviewing::default()
            };
            self.runs.reviews(run, next, reviewing).await?;
            return Ok("Althar has your summary. The reviewer checks your fixes, and only them.");
        }
        // After the check, a second fix no one reads: it goes on to its ending where the person's setting says it may, once every
        // finding is settled; else it's their call (05: Stuck, findings open).
        let carries = self.read(|connection| Ok(plans_and_reviews(connection)?.rounds_out));
        if left == 0 && carries.await? == PlansAndReviewsRoundsOut::Settled {
            self.goes_on_unreviewed(run, (&now.attempt.id, next), summary)
                .await?;
            self.accepts_ship_work(run).await?;
            conclude().await?;
            return Ok(
                "Althar has your summary. The check is done; the task goes on to its end with this fix not read again, and the person decides on any merge.",
            );
        }
        let reviewer = run.steps()?.review;
        let on = On {
            step: StepKind::Review,
            round: next,
            agent_id: reviewer.as_ref().map(|one| one.agent_id.as_str()),
        };
        let asks = StuckInfo::new(on, "round_limit", Some(summary)).with("open", left as i64);
        self.runs.stuck(run, None, asks).await?;
        Ok(
            "Althar has your summary. The check is done and a finding is still open, so the person decides what comes next.",
        )
    }

    async fn accepts_ship_work(&self, run: &Run) -> Result<(), ActError> {
        let accepted = self.runs.changes.accepts_ship_work(run).await;
        accepted.map_err(|failed| match failed {
            Failed::Act(error) => error,
            Failed::Git(failed) => ReadError::Git(failed).into(),
            other => refusal(other.says()),
        })
    }

    async fn keeps_tiny(
        &self,
        attempt_id: &str,
        summary: &str,
        tiny: &Tiny,
    ) -> Result<(), ActError> {
        let output = fields! {
            "summary" => summary,
            "tiny" => fields! { "files" => tiny.files.clone(), "lines" => tiny.lines },
        };
        let attempt = attempt_id.to_owned();
        let keeps = self.write(move |writing| {
            let set = set!("node_attempts"; "output" => output.text());
            writing
                .change(&attempt, &set)
                .map(drop)
                .map_err(ActError::from)
        });
        keeps.await
    }

    /// The task goes on after its rounds of review ran out, the lead's last fixes never read by a reviewer: the settle that made
    /// them says so, which its pull request tells, and the thread does.
    async fn goes_on_unreviewed(
        &self,
        run: &Run,
        (attempt_id, reviews): (&str, i64),
        summary: &str,
    ) -> Result<(), ActError> {
        let output = fields! { "summary" => summary, "unreviewed" => 1 };
        let said = content!(Notice;
            "source" => "runtime",
            "severity" => "info",
            "title" => unreviewed_line(usize::try_from(reviews).ok()),
        );
        let (run, attempt) = (run.clone(), attempt_id.to_owned());
        self.write(move |writing| {
            let set = set!("node_attempts"; "output" => output.text());
            writing.change(&attempt, &set)?;
            run.say(writing, &said)
        })
        .await
    }
}
