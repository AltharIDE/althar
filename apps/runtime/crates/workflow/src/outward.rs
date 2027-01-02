//! Doing something outside Althar, such as merging a pull request (docs/architecture/06, "Outbound path"; packages/runtime/
//! src/store/records/outward.ts). The intent is committed first, as a work item this launch holds and a receipt marked
//! intended; then the call is made, outside any transaction; then the receipt is confirmed with what came back, or marked
//! failed, or uncertain when the answer was lost. The same action asked for again, by its key, gets the confirmed answer
//! without calling again. One whose earlier answer was lost is called again only if calling again can't do it twice
//! (`retryable`), such as opening a change, which adopts one already open, or once its service has been read as not having
//! done it for a while (`again`), such as a merge; anything else stays uncertain for the person.
//!
//! One cut short while it is asked, as by the runtime closing, stays intended: nobody knows whether its service did it, so
//! it is as uncertain as one whose answer was lost.

use std::future::Future;
use std::time::Duration;

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_domain::{AggregateType, kinds};
use althar_kit::clock::iso_of_millis;
use althar_kit::errors::ErrorCode;
use althar_kit::js::{self, date_parse};
use althar_record::json::Json;
use althar_record::{Fact, Ledger, Writing, fields, set};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, Reads};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::changes::records::json_of;
use crate::failed::Failed;

/// How long a launch holds an action it is doing.
const LEASE_MILLIS: i64 = 5 * 60_000;

/// How much of a failure's words its work item keeps, in JavaScript's units.
const FAILURE_KEPT: usize = 500;

/// Who does what goes outside: this launch, as Althar itself.
#[derive(Clone)]
pub struct Outside {
    pub ledger: Ledger,
    pub launch_id: String,
    pub system_id: String,
}

/// Something to do outside Althar.
#[derive(Clone, Debug)]
pub struct Action {
    pub project_id: String,
    /// What it is done for: a repository change, an external link.
    pub subject: (&'static str, String),
    /// Where it goes: `github:meridian/api`.
    pub target: String,
    pub operation: &'static str,
    /// The same key is the same action.
    pub key: String,
    /// What is asked, for the record: never a secret.
    pub request: Json,
    pub retryable: bool,
    pub again: Option<Again>,
}

/// When something its service was read just now as not having done is asked for again: once `after` has passed since it was
/// last asked, whatever became of the answer, unless the one kept says it is `done` for good. Before that it may still land.
/// Asked for again by the person, who looked, it has no `after`: at once, whatever the clock says.
#[derive(Clone, Copy, Debug)]
pub struct Again {
    pub after: Option<Duration>,
    pub done: fn(&Json) -> bool,
}

/// Whether what it was wanted for still stands, read in the transaction that records its intent: failing, nothing is
/// recorded or done. So a change of mind made in a transaction of its own lands either before it, and it isn't done, or
/// after its intent is recorded, where that change can read it was sent.
pub type Stands = Box<dyn FnOnce(&Writing<'_>) -> Result<(), ActError> + Send>;

/// How its receipt was begun.
enum Begun {
    Done(Json),
    Uncertain,
    Asked { receipt: String, work: String },
}

/// Whether a failure leaves it unknown if the service did it: the answer, not the request, was lost, or came back in a shape
/// Althar couldn't read, which a service that did it may send as well as one that didn't.
pub(crate) fn lost(failed: &ConnectorFailed) -> bool {
    !failed.undone && matches!(failed.reason, Reason::Unreachable | Reason::InvalidResponse)
}

impl Outside {
    /// Does it, or gives what came back when it was done before. `confirmed` is whether the answer says it is done: a host
    /// may accept work that finishes later, whose receipt stays uncertain until it is read back.
    pub async fn act<A: Serialize + DeserializeOwned>(
        &self,
        action: Action,
        stands: Option<Stands>,
        confirmed: impl FnOnce(&A) -> bool,
        perform: impl Future<Output = Result<A, ConnectorFailed>>,
    ) -> Result<A, Failed> {
        let (project_id, operation) = (action.project_id.clone(), action.operation);
        let (launch, system) = (self.launch_id.clone(), self.system_id.clone());
        let begun = self
            .ledger
            .write(None, move |writing: &Writing<'_>| {
                begin(writing, &launch, &system, &action, stands)
            })
            .await?;
        let uncertain = || Failed::from(ActError::from(ErrorCode::OutwardUncertain));
        let (receipt, work) = match begun {
            Begun::Done(kept) => {
                return serde_json::from_str(&kept.text()).map_err(|_| uncertain());
            }
            Begun::Uncertain => return Err(uncertain()),
            Begun::Asked { receipt, work } => (receipt, work),
        };
        let answer = perform.await;
        let (state, response, error) = match &answer {
            Ok(answer) if confirmed(answer) => ("confirmed", Some(json_of(answer).text()), None),
            Ok(answer) => ("uncertain", Some(json_of(answer).text()), None),
            Err(failed) => {
                let state = if lost(failed) { "uncertain" } else { "failed" };
                let said = js::slice_to(&failed.message, FAILURE_KEPT);
                (state, None, Some(said))
            }
        };
        let system = self.system_id.clone();
        self.ledger
            .write(None, move |writing: &Writing<'_>| {
                let at = writing.timestamp()?;
                let done = state == "confirmed";
                let revision = writing.change(
                    &receipt,
                    &set!("mutation_receipts";
                        "state" => state.to_owned(),
                        "response" => response,
                        "confirmed_at" => done.then(|| at.clone()),
                    ),
                )?;
                writing.change(
                    &work,
                    &set!("work_items";
                        "state" => if done { "done" } else { state }.to_owned(),
                        "claimed_by_instance_id" => None::<String>,
                        "lease_expires_at" => None::<String>,
                        "last_error" => error,
                        "updated_at" => at,
                    ),
                )?;
                let kind = match state {
                    "confirmed" => "mutation_receipt.confirmed",
                    "failed" => "mutation_receipt.failed",
                    _ => UNCERTAIN,
                };
                let payload = fields! { "operation" => operation };
                said(
                    writing,
                    (Some(&project_id), &receipt, revision),
                    kind,
                    payload,
                    &system,
                )
            })
            .await?;
        Ok(answer?)
    }

    /// At launch, an action an earlier launch was doing when it stopped is uncertain: whether the service did it is unknown
    /// until something reads it back, or the action is asked for again.
    pub async fn reconcile(&self) -> Result<(), ActError> {
        let launch = self.launch_id.clone();
        let left: Vec<(String, String, Option<String>)> = Reads::new(self.ledger.store().clone())
            .run(Lane::Background, move |connection| {
                rows(
                    connection,
                    "SELECT w.id AS work_item_id, m.id AS receipt_id, w.project_id FROM work_items w
                        JOIN mutation_receipts m ON m.work_item_id = w.id
                        WHERE w.state = 'claimed' AND w.claimed_by_instance_id <> ?1 AND m.state = 'intended'",
                    [launch],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
            })
            .await?;
        for (work, receipt, project_id) in left {
            let system = self.system_id.clone();
            let settling = move |writing: &Writing<'_>| {
                let at = writing.timestamp()?;
                writing.change(
                    &work,
                    &set!("work_items";
                        "state" => "uncertain".to_owned(),
                        "claimed_by_instance_id" => None::<String>,
                        "lease_expires_at" => None::<String>,
                        "updated_at" => at,
                    ),
                )?;
                let state = set!("mutation_receipts"; "state" => "uncertain".to_owned());
                let revision = writing.change(&receipt, &state)?;
                let of = (project_id.as_deref(), receipt.as_str(), revision);
                said(writing, of, UNCERTAIN, fields! {}, &system)
            };
            self.ledger.write(None, settling).await?;
        }
        Ok(())
    }
}

const UNCERTAIN: &str = "mutation_receipt.uncertain";

fn said(
    writing: &Writing<'_>,
    (project_id, receipt, revision): (Option<&str>, &str, i64),
    kind: &'static str,
    payload: Json,
    system_id: &str,
) -> Result<(), ActError> {
    writing.record(&Fact {
        project_id,
        aggregate_type: AggregateType::MutationReceipt,
        aggregate_id: receipt,
        revision,
        kind,
        payload,
        actor_id: system_id,
        command_id: None,
    })?;
    Ok(())
}

fn begin(
    writing: &Writing<'_>,
    launch_id: &str,
    system_id: &str,
    action: &Action,
    stands: Option<Stands>,
) -> Result<Begun, ActError> {
    let at = writing.timestamp()?;
    let earlier: Option<(String, Option<String>, String)> = writing.read(|connection| {
        let kept = first(
            connection,
            "SELECT state, response, created_at FROM mutation_receipts WHERE idempotency_key = ?1 AND project_id = ?2
                ORDER BY created_at DESC, rowid DESC LIMIT 1",
            [&action.key, &action.project_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        );
        kept.map_err(ActError::from)
    })?;
    if let Some((state, response, asked)) = earlier.filter(|(state, ..)| state != "failed") {
        let kept = response.and_then(|kept| Json::parse(&kept).ok());
        let since = date_parse(&asked).map(|asked| writing.millis() - asked);
        let undone = action.again.is_some_and(|again| {
            let after = again.after.map(|after| after.as_millis() as i64);
            after.is_none_or(|after| since.is_some_and(|since| since >= after))
                && !kept.as_ref().is_some_and(again.done)
        });
        if !undone && state == "confirmed" {
            return Ok(Begun::Done(kept.unwrap_or(Json::Null)));
        }
        if !undone && !action.retryable {
            return Ok(Begun::Uncertain);
        }
    }
    if let Some(stands) = stands {
        stands(writing)?;
    }
    let lease = iso_of_millis(writing.millis() + LEASE_MILLIS);
    let work = writing.id::<kinds::WorkItem>()?;
    writing.insert(&set!("work_items";
        "id" => work.clone(),
        "project_id" => action.project_id.clone(),
        "kind" => action.operation.to_owned(),
        "subject_type" => action.subject.0.to_owned(),
        "subject_id" => action.subject.1.clone(),
        "payload" => action.request.text(),
        "state" => "claimed".to_owned(),
        "claimed_by_instance_id" => launch_id.to_owned(),
        "lease_expires_at" => lease,
        "attempts" => 1,
        "available_at" => at.clone(),
        "created_at" => at.clone(),
        "updated_at" => at.clone(),
    ))?;
    let receipt = writing.id::<kinds::MutationReceipt>()?;
    writing.insert(&set!("mutation_receipts";
        "id" => receipt.clone(),
        "project_id" => action.project_id.clone(),
        "work_item_id" => work.clone(),
        "target" => action.target.clone(),
        "operation" => action.operation.to_owned(),
        "idempotency_key" => action.key.clone(),
        "state" => "intended".to_owned(),
        "request" => action.request.text(),
        "created_at" => at,
    ))?;
    let payload = fields! { "operation" => action.operation, "target" => action.target.as_str() };
    let of = (Some(action.project_id.as_str()), receipt.as_str(), 1);
    said(writing, of, "mutation_receipt.intended", payload, system_id)?;
    Ok(Begun::Asked { receipt, work })
}
