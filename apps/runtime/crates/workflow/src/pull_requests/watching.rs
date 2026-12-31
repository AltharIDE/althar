//! Errands watched on the merge line's sweep, with no agent kept alive for them: open ones' release steps (a tag, an approval,
//! publishing; packages/runtime/src/workflow/pullRequests/errandWatch.ts), and held ones that settle by themselves
//! (errandSettle.ts).

use std::collections::BTreeSet;
use std::time::Duration;

use althar_connectors::code_hosts::releases::ReleaseState;
use althar_connectors::model::ChangeState;
use althar_kit::background::contained;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_place::errands::ReceiptState;
use althar_rt_place::errands::notes::{Happened, UNWATCHED_REASON, yours_note};
use althar_rt_place::errands::step_words::SaidStep;
use althar_rt_read::standing::errands::awaits_a_task;
use althar_rt_store::reads::rows;
use althar_rt_store::{Lane, ReadError};
use serde_json::Value;

use super::outcome::releases::{Approval, where_of};
use super::outcome::{Stands, Walked};
use super::places::{Projects, says};
use crate::errands::kept::steps_of;
use crate::errands::settling::{Closing, Left};
use crate::errands::watched::WATCHED;
use crate::errands::{Errands, Step, WAKES_EVERY};
use crate::failed::Failed;
use crate::runs::outside::all_passed;

/// How often an open errand's release steps are read for what has become of them, whatever their waits say.
const OUTCOME_EVERY: Duration = Duration::from_secs(10 * 60);
/// How often a held errand is read.
const HELD_EVERY: Duration = Duration::from_secs(60 * 60);

/// The steps of a release, which this watches.
const RELEASES: [&str; 3] = ["push_tag", "approve_release_run", "publish_release"];

fn is_release(step: &Step) -> bool {
    RELEASES.contains(&step.said.tool.as_str())
}

/// An errand to watch, as it stood when it was read.
struct Watched {
    id: String,
    thread_id: String,
    reason: Option<String>,
    revision: i64,
}

fn watched(
    connection: &Connection,
    project_id: &str,
    which: &str,
) -> Result<Vec<Watched>, ReadError> {
    let sql = format!(
        "SELECT e.id, e.thread_id, e.reason, e.revision FROM errands e WHERE e.project_id = ?1 AND {which}
          ORDER BY e.created_at, e.rowid"
    );
    rows(connection, &sql, [project_id], |row| {
        Ok(Watched {
            id: row.get(0)?,
            thread_id: row.get(1)?,
            reason: row.get(2)?,
            revision: row.get(3)?,
        })
    })
}

/// What was found done, and where what is left of it stands.
fn closing(errand: &Watched, walked: &Walked, left: Option<Left>) -> Closing {
    let (done, happened) = walked.done.iter().cloned().unzip();
    Closing {
        revision: errand.revision,
        done,
        happened,
        left,
    }
}

fn left(steps: &[Step], at: usize, happened: Happened, can: Option<&'static str>) -> Left {
    Left {
        steps: said(steps, at),
        happened,
        can: can.map(str::to_owned),
    }
}

fn said(steps: &[Step], at: usize) -> Vec<SaidStep> {
    steps[at..].iter().map(|step| step.said.clone()).collect()
}

fn target(wait: &Value) -> &str {
    wait.get("target")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

fn kind(wait: &Value) -> &str {
    wait.get("kind").and_then(Value::as_str).unwrap_or_default()
}

impl Projects {
    /// Whether a release step's waits are met, read from its host now.
    async fn waits_met(
        &self,
        (project_id, errand_id): (&str, &str),
        step: &Step,
    ) -> Result<bool, Failed> {
        let place = Some(where_of(step));
        let (host, repository) = self.repository_of(project_id, place).await?;
        for wait in &step.waits {
            if awaits_a_task(std::slice::from_ref(wait)) {
                continue;
            }
            let target = target(wait);
            let met = match kind(wait) {
                // All of them: a step kept for after a task's merge runs once its last pull request is in.
                "task_merged" => {
                    let pulls = self.task_pulls(project_id, target, Some(errand_id)).await?;
                    let is_in = |state| state == ChangeState::Merged;
                    !pulls.is_empty() && pulls.iter().all(|one| is_in(one.change.state))
                }
                "checks" | "required-check-missing" | "post-merge" => {
                    let checks = host.checks(&repository, target, false).await;
                    all_passed(&checks.map_err(says)?)
                }
                // Its own workflow's run, waiting on its gate, which the account may give: one only the person can give is
                // theirs, said once by the outcome read, and wakes no one, who could only be refused.
                "run" => {
                    let runs = host.runs(&repository, target).await.map_err(says)?;
                    let asked = Approval::of(&step.said.request);
                    asked
                        .waiting(&runs)
                        .is_some_and(|(_, gate)| gate.approvable)
                }
                "draft" => {
                    let release = host.release(&repository, target).await.map_err(says)?;
                    release.is_some_and(|release| release.state == ReleaseState::Draft)
                }
                _ => false,
            };
            if !met {
                return Ok(false);
            }
        }
        Ok(true)
    }

    async fn waiting_steps(&self, errand_id: &str) -> Result<Vec<Step>, ReadError> {
        let id = errand_id.to_owned();
        let read = self.reads.run(Lane::Background, move |connection| {
            steps_of(connection, &id)
        });
        let mut steps = read.await?;
        steps.retain(|step| !step.done);
        Ok(steps)
    }

    /// Open errands' release steps. Every ten minutes each is read for what has become of it, whatever it waits on: done already
    /// by someone else, it is done, with a line, and the errand goes on with its next step or ends done; out of reach, the errand
    /// closes, saying once why and what the person can do; waiting on an approval only the person can give, it says so once.
    /// Otherwise, where its waits are met, its thread is to be woken to take it. `ready` names the steps whose tasks' results have
    /// come; what each thread is to hear is said to `wake`, where anyone `hears`.
    pub(crate) async fn watch_releases(
        &self,
        project_id: &str,
        errands: &Errands,
        (ready, hears): (&BTreeSet<String>, bool),
        wake: &mut (dyn FnMut(&str, String) + Send),
    ) -> Result<(), Failed> {
        let project = project_id.to_owned();
        let open = self.reads.run(Lane::Background, move |connection| {
            let which = "e.state = 'open' AND EXISTS (SELECT 1 FROM errand_steps s WHERE s.errand_id = e.id
                AND s.state = 'waiting' AND s.tool IN ('push_tag', 'approve_release_run', 'publish_release'))";
            watched(connection, &project, which)
        });
        for errand in open.await? {
            let watching = self.watch_release(project_id, errands, (ready, hears), &errand);
            match contained(Box::pin(watching)).await {
                Some(Ok(Some(body))) => wake(&errand.thread_id, body),
                Some(Err(error)) => {
                    tracing::warn!(%error, "Could not read a release errand’s steps");
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// One of them: what its thread is to be woken with, if anything.
    async fn watch_release(
        &self,
        project_id: &str,
        errands: &Errands,
        (ready, hears): (&BTreeSet<String>, bool),
        errand: &Watched,
    ) -> Result<Option<String>, Failed> {
        let steps = self.waiting_steps(&errand.id).await?;
        let id = errand.id.as_str();
        // Its next step is another's to watch (a merge is the merge line's), or waits on a task's result first.
        let is_due = |step: &&Step| {
            !awaits_a_task(&step.waits) || ready.contains(&format!("{id}/{}", step.key))
        };
        let Some(first) = steps.first().filter(|step| is_release(step)).filter(is_due) else {
            return Ok(None);
        };
        let (tool, key) = (&first.said.tool, &first.key);
        let call = || {
            let mut asked = Json::parse(&first.request).unwrap_or(Json::Null);
            asked.set_before("repository", where_of(first), &[]);
            asked.set_before("errand", id, &[]);
            asked.set_before("step", key.as_str(), &[]);
            format!("{tool} with {}", asked.text())
        };
        // Its own call is under way, or its answer was lost (or Althar stopped before it closed the step): only that call finishes
        // it, so, lost, it is woken once to read the host back, whatever its waits say now. An approval clears its gate and
        // publishing ends its draft, so its waits would never wake it again.
        if let Some((receipt, state)) = self.receipt_of(project_id, first).await? {
            let word = match state {
                ReceiptState::Intended => return Ok(None),
                ReceiptState::Uncertain => "uncertain",
                ReceiptState::Unsaid => "unsaid",
            };
            let read_back = (project_id, "errand_read_back", receipt.as_str());
            if !hears || !errands.once(read_back, word).await? {
                return Ok(None);
            }
            errands.news(id).await?;
            return Ok(Some(format!(
                "- Errand {id}, step {key}: its last call's answer was lost. Take it again now, which reads back what happened and finishes it, doing nothing twice: {}.",
                call()
            )));
        }
        if errands
            .once_in((project_id, "errand_outcome", id), OUTCOME_EVERY)
            .await?
        {
            let stop = |step: &Step| !is_release(step);
            let walked = self.walk((project_id, id), &steps, stop).await?;
            let at = walked.at;
            if let Stands::Ended(happened, can) = &walked.next {
                let left = left(&steps, at, happened.clone(), Some(can));
                errands
                    .settle(id, closing(errand, &walked, Some(left)))
                    .await?;
                return Ok(None);
            }
            if !walked.done.is_empty() {
                // Its next step is read on the next sweep, from where it stands now.
                errands.settle(id, closing(errand, &walked, None)).await?;
                return Ok(None);
            }
            // Only the person can give what it waits for: said once for that run's gate, and nothing wakes for it.
            if let Stands::Yours(happened, gate) = &walked.next {
                if errands.once((project_id, "errand_yours", id), gate).await? {
                    let can = "Approve it on the host; the errand goes on once it is.";
                    errands
                        .tell(id, yours_note(&said(&steps, at), happened, can))
                        .await?;
                }
                return Ok(None);
            }
        }
        if !hears || !self.waits_met((project_id, id), first).await? {
            return Ok(None);
        }
        // A separate observation is not a mutation receipt: only its own call can confirm the action.
        let step = format!("{id}/{key}");
        if !errands
            .once_in((project_id, "errand_wake", &step), WAKES_EVERY)
            .await?
        {
            return Ok(None);
        }
        errands.news(id).await?;
        Ok(Some(format!(
            "- Errand {id}, step {key}: its waits are met. Take it now: {}.",
            call()
        )))
    }

    /// A held errand settles by itself, with a line, rather than stay on hold for nothing: done, where each step left was done
    /// already, or going on held with the next, those done said once; closed, where the next step can't go on; closed too, where
    /// it was held for a wait Althar couldn't watch, on the step that has that wait, and every wait of that step has come since,
    /// so that step and those after it are the person's to ask for again. One held for any other reason otherwise waits for the
    /// person. Each is read at most once an hour, and settled only where nothing moved it while it was read.
    pub(crate) async fn settle_held(
        &self,
        project_id: &str,
        errands: &Errands,
    ) -> Result<(), Failed> {
        let project = project_id.to_owned();
        let held = self.reads.run(Lane::Background, move |connection| {
            watched(connection, &project, "e.state = 'paused'")
        });
        for errand in held.await? {
            let settling = contained(Box::pin(self.settle_one(project_id, errands, &errand)));
            if let Some(Err(error)) = settling.await {
                tracing::warn!(%error, "Could not read a held errand’s steps");
            }
        }
        Ok(())
    }

    async fn settle_one(
        &self,
        project_id: &str,
        errands: &Errands,
        errand: &Watched,
    ) -> Result<(), Failed> {
        let id = errand.id.as_str();
        if !errands
            .once_in((project_id, "errand_settle", id), HELD_EVERY)
            .await?
        {
            return Ok(());
        }
        let steps = self.waiting_steps(id).await?;
        let walked = self.walk((project_id, id), &steps, |_| false).await?;
        let at = walked.at;
        let left = match &walked.next {
            Stands::Ended(happened, can) => Some(left(&steps, at, happened.clone(), Some(can))),
            Stands::Met(happened) => {
                let is_watched = |wait| WATCHED.contains(&kind(wait));
                let unwatched = steps[at].waits.iter().any(|wait| !is_watched(wait));
                let why = errand.reason.as_deref().unwrap_or_default();
                (unwatched && why.starts_with(UNWATCHED_REASON))
                    .then(|| left(&steps, at, happened.clone(), None))
            }
            _ => None,
        };
        if left.is_some() || !walked.done.is_empty() {
            errands.settle(id, closing(errand, &walked, left)).await?;
        }
        Ok(())
    }
}
