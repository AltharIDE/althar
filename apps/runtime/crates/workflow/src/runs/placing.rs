//! A plan's first step placed where its plan says it works, before its lead starts (`placeFirst` and `lookAgain`,
//! packages/runtime/src/workflow/runs/runCheckouts.ts; ADR-091): in worktrees of its own, or Local, its repositories'
//! checkouts taken, or held for them, with what it waits for, or the person asked. Held, it gives up its place among the agents
//! at work, and is looked at again with the checkouts.

use std::sync::Arc;

use althar_domain::{AggregateType, NodeAttemptState, WorksIn, kinds};
use althar_kit::clock::iso_of_millis;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::Move;
use althar_record::states::attention::open_attention;
use althar_record::states::node_attempts::move_attempt;
use althar_record::{Writing, fields, set};
use althar_rt_place::worktrees::local::{Agreed, CheckoutConsent, CheckoutSeen, Placed};
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};
use althar_wire::generated::{CheckoutAsk, CheckoutAskHoldup, CheckoutMidway};
use futures_util::future::BoxFuture;

use super::admission::Attempt;
use super::checkouts::LooksAtHeld;
use super::leading::Onto;
use super::record::{Run, current_run};
use super::service::{Inner, Runs};
use super::waiting::{Waiting, picked_in, starts_on};
use super::watching::Called;

/// A first step held for its checkout.
struct HeldFirst {
    task: String,
    attempt: Attempt,
    output: Option<String>,
}

/// The first steps held for a checkout with nothing asked of the person about it, oldest first.
fn held_first(connection: &Connection) -> Result<Vec<HeldFirst>, ReadError> {
    rows(
        connection,
        "SELECT r.task_id, a.id, a.node_id, a.output FROM runs r JOIN workflow_executions e ON e.run_id = r.id
          JOIN nodes n ON n.execution_id = e.id JOIN node_attempts a ON a.node_id = n.id
          JOIN tasks k ON k.id = r.task_id JOIN projects p ON p.id = r.project_id
          WHERE r.state = 'running' AND a.state = 'held' AND a.hold_reason = 'checkout'
            AND k.state IN ('draft', 'open') AND p.archived_at IS NULL
            AND NOT EXISTS (SELECT 1 FROM attention_requests q WHERE q.task_id = r.task_id AND q.kind = 'checkout' AND q.state = 'open')
          ORDER BY a.admitted_at",
        [],
        |row| {
            Ok(HeldFirst {
                task: row.get(0)?,
                attempt: Attempt {
                    id: row.get(1)?,
                    node: row.get(2)?,
                },
                output: row.get(3)?,
            })
        },
    )
}

/// An attempt as it stands: its state, what it is held for, and what it keeps.
type Stands = (String, Option<String>, Option<String>);

fn stands(connection: &Connection, attempt: &str) -> Result<Option<Stands>, ReadError> {
    let now = "SELECT state, hold_reason, output FROM node_attempts WHERE id = ?1";
    first(connection, now, [attempt], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?))
    })
}

/// The person's answers as the hold keeps them; one that can't be read is asked again.
fn consents_of(kept: Option<&Json>) -> Vec<CheckoutConsent> {
    let Some(Json::List(kept)) = kept else {
        return Vec::new();
    };
    let consent = |one: &Json| {
        let text = |name: &str| one.text_of(name).map(str::to_owned);
        Some(CheckoutConsent {
            seen: CheckoutSeen {
                spot_id: text("spotId")?,
                branch: text("branch"),
                head: text("head")?,
            },
            holdup: match one.text_of("holdup")? {
                "changes" => CheckoutAskHoldup::Changes,
                _ => CheckoutAskHoldup::Branch,
            },
            answer: match one.text_of("answer")? {
                "wait" => Agreed::Wait,
                "switch" => Agreed::Switch,
                _ => Agreed::FromBranch,
            },
        })
    };
    kept.iter().filter_map(consent).collect()
}

/// What a first step waits for, as its hold and its card say it; none where it waits on the person's answer.
fn waits_for(placed: &Placed) -> Option<Json> {
    match placed {
        Placed::Ready | Placed::Asks { .. } => None,
        Placed::Taken { task_id, title } => Some(fields! {
            "why" => "taken",
            "by" => fields! { "taskId" => task_id, "title" => title },
        }),
        Placed::Changes { repository, midway } => Some(fields! {
            "why" => "changes",
            "repository" => repository,
            "midway" if midway.map(|midway| midway.as_str()),
        }),
        Placed::Overwrites { repository, files } => Some(fields! {
            "why" => "changes",
            "repository" => repository,
            "overwrites" => files.clone(),
        }),
    }
}

/// What the person is asked, as its call keeps it: its fields in the order the TypeScript writes them.
fn ask_json(ask: &CheckoutAsk) -> Json {
    let untracked = ask.untracked.as_ref().map(|untracked| {
        fields! { "count" => untracked.count, "folders" => untracked.folders.clone() }
    });
    fields! {
        "repository" => &ask.repository,
        "holdup" => ask.holdup.as_str(),
        "files" => ask.files.clone(),
        "branch" => ask.branch.clone(),
        "base" => &ask.base,
        "untracked" if untracked,
        "midway" if ask.midway.as_ref().map(CheckoutMidway::as_str),
    }
}

/// Asks the person about a checkout before the task takes it, once, keeping what was seen, which the answer holds for.
fn asks_checkout(
    writing: &Writing<'_>,
    run: &Run,
    attempt: &str,
    (ask, seen): (&CheckoutAsk, &CheckoutSeen),
    (system, person): (&str, &str),
) -> Result<(), ActError> {
    let open = writing.read(|connection| {
        let open = "SELECT 1 FROM attention_requests WHERE task_id = ?1 AND kind = 'checkout' AND state = 'open'";
        first(connection, open, [&run.task], |_| Ok(())).map_err(ActError::from)
    })?;
    if open.is_some() {
        return Ok(());
    }
    let id = writing.id::<kinds::AttentionRequest>()?;
    let asked = ask_json(ask);
    let mut kept = asked.clone();
    let seen = fields! {
        "spotId" => &seen.spot_id,
        "branch" => seen.branch.clone(),
        "head" => &seen.head,
    };
    kept.set_before("seen", seen, &[]);
    let call = set!("attention_requests";
        "id" => id.clone(),
        "project_id" => run.project.clone(),
        "task_id" => run.task.clone(),
        "node_attempt_id" => attempt.to_owned(),
        "kind" => "checkout".to_owned(),
        "addressee_actor_id" => person.to_owned(),
        "payload" => kept.text(),
        "created_at" => writing.timestamp()?,
    );
    open_attention(writing, call, "RunCheckouts.askCheckout")?;
    let of = (AggregateType::AttentionRequest, id.as_str(), 1);
    run.record(writing, system, of, ("attention_request.opened", asked))
}

/// How a first step comes to be placed.
#[derive(Clone, Copy, Default)]
pub(super) struct Placing<'a> {
    /// What it was held with, looked at again.
    pub held: Option<&'a Waiting>,
    /// The lead picked for it, where not its plan's: kept with what it waits for.
    pub lead: Option<&'a Onto>,
    /// It needed the person, and was let go on: it asks them anew.
    pub carried_on: bool,
}

impl Inner {
    /// Places a plan's first step: whether it is where it works. Otherwise it is held, and looked at again. A worktree that
    /// can't be made leaves the step needing the person, as a lead that can't start does.
    pub async fn places_first(
        &self,
        run: &Run,
        attempt: &str,
        Placing {
            held,
            lead,
            carried_on,
        }: Placing<'_>,
    ) -> Result<bool, ActError> {
        let works_in = match run.is_local() {
            true => WorksIn::Checkout,
            false => WorksIn::Worktree,
        };
        let consents = held.and_then(|held| held.consents.clone());
        let agreed = consents_of(consents.as_ref());
        let placed = match self.checkouts.place(&run.task, works_in, &agreed).await {
            Ok(Placed::Ready) => return Ok(true),
            Ok(placed) => placed,
            Err(error) => {
                self.could_not_start(run, (attempt, carried_on), lead, error.into())
                    .await?;
                return Ok(false);
            }
        };
        let waits = waits_for(&placed);
        let since = match held {
            Some(held) => held.since.clone(),
            None => iso_of_millis(self.now_millis()),
        };
        let next = fields! {
            "place" => starts_on(lead),
            "since" => since,
            "consents" if consents,
            "waits" if waits.clone(),
        };
        let (of, attempt) = (run.clone(), attempt.to_owned());
        let (system, person) = (
            self.instance.system_id.clone(),
            self.instance.person_id.clone(),
        );
        let changed = self.write(move |writing| {
            let now = writing.read(|connection| {
                stands(connection, &attempt).map_err(ActError::from)
            })?;
            let Some((state, reason, output)) = now else {
                return Ok(false);
            };
            let is_held = state == "held" && reason.as_deref() == Some("checkout");
            // Carried on after it stopped before it was placed, it may wait on the person, or run again already.
            let starts = matches!(state.as_str(), "admitted" | "waiting_attention" | "running");
            if !starts && !is_held {
                return Ok(false);
            }
            let kept = next.text();
            let asks = match &placed {
                Placed::Asks { ask, seen } => Some((&**ask, seen)),
                _ => None,
            };
            if is_held && output.as_ref() == Some(&kept) && asks.is_none() {
                return Ok(false);
            }
            let held = Move {
                to: NodeAttemptState::Held,
                set: set!("node_attempts"; "hold_reason" => "checkout".to_owned(), "output" => kept),
                by: "runCheckouts.holdForCheckout",
            };
            let revision = move_attempt(writing, &attempt, held)?;
            let held = (AggregateType::NodeAttempt, attempt.as_str(), revision);
            let payload = fields! { "reason" => "checkout", "waits" => waits };
            of.record(writing, &system, held, ("node_attempt.held", payload))?;
            if let Some(asks) = asks {
                asks_checkout(writing, &of, &attempt, asks, (&system, &person))?;
            }
            Ok(true)
        });
        if changed.await? {
            self.touched(run).await?;
            // The place among the agents at work it had is another's meanwhile.
            self.busy.wake();
        }
        Ok(false)
    }

    /// A first step held for its checkout, looked at again: placed now, it waits for a place among the agents at work, as any
    /// first step, from when it began waiting, so it keeps its place in the line.
    async fn looks_again(&self, held: &HeldFirst) -> Result<(), ActError> {
        let Some(run) = self.current(&held.task).await? else {
            return Ok(());
        };
        let now = iso_of_millis(self.now_millis());
        let waiting = Waiting::read(held.output.as_deref(), &now);
        let lead = picked_in(&waiting.place);
        let placing = Placing {
            held: Some(&waiting),
            lead: lead.as_ref(),
            carried_on: false,
        };
        if !(self.places_first(&run, &held.attempt.id, placing)).await? {
            return Ok(());
        }
        let (on, attempt, task) = (self.own(), held.attempt.clone(), held.task.clone());
        let moved = self.write(move |writing| {
            let (still, run) = writing.read(|connection| {
                let still = stands(connection, &attempt.id)?;
                Ok::<_, ActError>((still, current_run(connection, &task)?))
            })?;
            let waits = still.is_some_and(|(state, reason, _)| {
                state == "held" && reason.as_deref() == Some("checkout")
            });
            let Some(run) = run.filter(|_| waits) else {
                return Ok(false);
            };
            let place = starts_on(lead.as_ref());
            let since = Some(waiting.since.as_str());
            on.admitting()
                .wait_for_place(writing, &run, &attempt.id, place, since)?;
            touch_card(writing, &run.task)?;
            Ok(true)
        });
        if moved.await? {
            self.busy.wake();
        }
        Ok(())
    }
}

impl LooksAtHeld for Called {
    fn look(&self) -> BoxFuture<'_, Result<bool, ActError>> {
        Box::pin(async move {
            let Some(runs) = self.runs() else {
                return Ok(false);
            };
            let held = runs.0.read(held_first).await?;
            for one in &held {
                if let Err(error) = runs.0.looks_again(one).await {
                    tracing::warn!(%error, "Could not place a task waiting for its checkout");
                }
            }
            Ok(!held.is_empty())
        })
    }

    fn places(&self) -> BoxFuture<'_, Result<bool, ActError>> {
        Box::pin(async move {
            match self.runs() {
                Some(runs) => runs.0.places_waiting().await,
                None => Ok(false),
            }
        })
    }
}

impl Runs {
    /// Has the first steps held for a checkout looked at with the checkouts, from here on.
    pub(super) fn looks_at_held(&self) {
        self.0.checkouts.looks_at_held(Arc::new(self.called()));
    }
}
