//! What an earlier launch left being sent, settled as the next starts (packages/runtime/src/workflow/reviews/reviews.ts,
//! coordinator/issueDrafts.ts and workflow/tasks/issueChanges.ts, as each is made): a draft Althar closed while sending may or
//! may not be on its host or its tracker, so it says so, for the person to look before sending it again. Nothing is sent, or
//! sent again.

use althar_domain::{IssueDraftState, ReviewDraftState};
use althar_record::rusqlite::Connection;
use althar_record::{Ledger, Writing};
use althar_rt_place::going::Going;
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, Lane, Reads};

use super::changes::left_applying;
use super::filing::not_filed;
use super::{issue, review};

const POSTING: &str = "SELECT id FROM review_drafts WHERE state = 'posting'";
const FILING: &str = "SELECT id FROM issue_drafts WHERE state IN ('filing', 'waiting')";
const APPLYING: &str = "SELECT id FROM issue_changes WHERE state = 'applying'";

/// A review posted whose task an older Althar closed before settling it, unless it was settled or reopened since.
const POSTED: &str = "SELECT d.id FROM tasks k
    JOIN review_drafts d ON d.id = (SELECT id FROM review_drafts WHERE task_id = k.id ORDER BY created_at DESC, rowid DESC LIMIT 1)
    JOIN record_events p ON p.aggregate_type = 'review_draft' AND p.aggregate_id = d.id AND p.type = 'review_draft.posted'
    WHERE k.state = 'open' AND d.state = 'posted'
      AND NOT EXISTS (SELECT 1 FROM record_events e WHERE e.aggregate_type = 'task' AND e.aggregate_id = k.id
        AND e.type IN ('task.done', 'task.reopened') AND e.sequence > p.sequence)";

/// Settles every draft left being sent, and every task a posted review should have settled. One that can't be is logged and
/// left, and keeps none of the others back.
pub async fn settle_left(ledger: &Ledger, going: &dyn Going, system_id: &str) {
    for id in left(ledger, POSTING).await {
        let system = system_id.to_owned();
        let settled = ledger.write(None, move |writing| posting(writing, &system, &id));
        logged(settled.await, "a review draft left being posted");
    }
    for id in left(ledger, POSTED).await {
        let system = system_id.to_owned();
        let settled = ledger.write(None, move |writing| posted(writing, &system, &id));
        let settled = logged(settled.await, "a review left posted on an open task");
        if let Some((project_id, task_id)) = settled.flatten() {
            going.task_settled(project_id, task_id, false).await;
        }
    }
    for id in left(ledger, FILING).await {
        let system = system_id.to_owned();
        let settled = ledger.write(None, move |writing| filing(writing, &system, &id));
        logged(settled.await, "an issue draft left being filed");
    }
    for id in left(ledger, APPLYING).await {
        let system = system_id.to_owned();
        let settled = ledger.write(None, move |writing| left_applying(writing, &system, &id));
        logged(settled.await, "issue changes left being applied");
    }
}

fn logged<T>(settled: Result<T, ActError>, what: &str) -> Option<T> {
    settled
        .inspect_err(|error| tracing::warn!(error = %error, "Could not settle {what}"))
        .ok()
}

async fn left(ledger: &Ledger, sql: &'static str) -> Vec<String> {
    let read = move |connection: &Connection| rows(connection, sql, [], |row| row.get(0));
    let reads = Reads::new(ledger.store().clone());
    let read = reads.run(Lane::Interactive, read).await;
    logged(read.map_err(ActError::from), "what was left").unwrap_or_default()
}

fn posting(writing: &Writing<'_>, system_id: &str, draft_id: &str) -> Result<(), ActError> {
    const ERROR: &str = "Althar closed while posting this. Look on the pull request for it before you post it again.";
    let row = review::Row::load(writing, draft_id)?;
    if row.state != ReviewDraftState::Posting {
        return Ok(());
    }
    let step = review::uncertain(writing, ERROR.to_owned())?;
    row.moved(writing, system_id, step, review::error_of)?;
    touch_card(writing, &row.task_id)
}

/// One it closed while it waited was never sent: not filed, to file again.
fn filing(writing: &Writing<'_>, system_id: &str, draft_id: &str) -> Result<(), ActError> {
    let row = issue::Row::load(writing, draft_id)?;
    let tracker = &row.tracker;
    let step = match row.state {
        IssueDraftState::Filing => not_filed(
            true,
            format!(
                "Althar closed while filing this. Look on {tracker} for it before you file it again."
            ),
        ),
        IssueDraftState::Waiting => not_filed(
            false,
            format!(
                "Althar closed before it asked {tracker}, so nothing was filed. File it again."
            ),
        ),
        _ => return Ok(()),
    };
    row.moved(writing, system_id, step, issue::error_of)?;
    Ok(())
}

/// Settles a review's task, its review posted: which, where it did.
fn posted(
    writing: &Writing<'_>,
    system_id: &str,
    draft_id: &str,
) -> Result<Option<(String, String)>, ActError> {
    let row = review::Row::load(writing, draft_id)?;
    if !review::settle(writing, system_id, &row)? {
        return Ok(None);
    }
    touch_card(writing, &row.task_id)?;
    Ok(Some((row.project_id, row.task_id)))
}
