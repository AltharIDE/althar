//! A Ship that couldn't go up, tried again or taken the place of by a fresh press (`shipWaits`, `shipAgain`,
//! packages/runtime/src/workflow/runs/runShipping.ts): a fresh press goes with what waits as the person presses, and so does one
//! tried again where its lead mended the branch meanwhile, as after the commits it was to send were written again.

use std::sync::Arc;

use althar_kit::errors::{ErrorCode, ShipRefusal};
use althar_record::ledger::Cause;
use althar_record::rusqlite::Connection;
use althar_record::{Writing, sql};
use althar_rt_read::thread::ship::Route;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

use super::parameters::{Ship, has_review};
use super::pressing::{Asked, Pressed, refused, texts};
use super::records::Run;
use super::recovery::Answering;
use crate::changes::open_change::is_coming;
use crate::changes::shipping::Heads;
use crate::changes::turns::Listening;
use crate::failed::Failed;

/// Whether a Ship couldn't go up and waits for the person at its publishing, with none of its stops after it begun: what it was
/// to send may be anew what waits now. A pull request whose opening's answer was lost is still opened once, as its key is its
/// branch's, not the Ship's.
pub(super) fn ship_waits(connection: &Connection, run_id: &str) -> Result<bool, ReadError> {
    let waits: Option<i64> = first(
        connection,
        "SELECT 1 AS one FROM runs r JOIN workflow_executions e ON e.run_id = r.id JOIN nodes n ON n.execution_id = e.id
            JOIN node_attempts a ON a.node_id = n.id
            WHERE r.id = ?1 AND r.state = 'running' AND n.node_key = 'publish' AND a.state = 'waiting_attention'
              AND json_type(r.parameters, '$.ships') = 'object' AND json_extract(r.parameters, '$.ships.reviewOnly') IS NOT 1
              AND json_extract(r.parameters, '$.ships.at') IS NULL
              AND coalesce(json_extract(r.parameters, '$.ships.rebranching'), '{}') = '{}' LIMIT 1",
        [run_id],
        |row| row.get(0),
    )?;
    Ok(waits.is_some())
}

/// What a Ship tried again is to send, and what the person saw as they said so.
#[derive(Clone)]
pub(super) struct Mended {
    heads: Heads,
    seen: Heads,
}

impl Mended {
    pub fn keep(&self, writing: &Writing<'_>, run: &Run) -> Result<(), ActError> {
        writing.run(
            sql!(
                "UPDATE runs SET parameters = json_remove(json_set(parameters, '$.ships.heads', json(?1), '$.ships.seen', json(?2)),
                    '$.ships.snapshots'), revision = revision + 1 WHERE id = ?3"
            ),
            (texts(&self.heads).text(), texts(&self.seen).text(), &run.id),
        )?;
        Ok(())
    }
}

/// What a Ship that couldn't go up does as the person tries it again.
pub(super) enum Again {
    /// What it was to send still goes, and no commit after it.
    AsItWas,
    Mended(Mended),
    /// Its lead mended the branch since, and it has a review: a fresh Ship took its place, whose review reads that first.
    Afresh(Box<Run>),
}

impl Listening {
    /// What a Ship that couldn't go up does as the person tries it again. Where what it was to send can't go any more, as where
    /// its lead mended the branch since, what waits as they press goes, as for a fresh press.
    pub(super) async fn mended(
        &self,
        run: &Run,
        (cause, answering): (&Cause, &Arc<Answering>),
    ) -> Result<Again, Failed> {
        let (its, task) = (run.clone(), run.task.as_str());
        let read = self.read(move |connection| {
            let waits = ship_waits(connection, &its.id)?;
            let threads = "SELECT id FROM threads WHERE task_id = ?1";
            let threads: Vec<String> = rows(connection, threads, [&its.task], |row| row.get(0))?;
            let coming = is_coming(connection, &its.task)?;
            Ok((waits, its.plan(connection)?, threads, coming))
        });
        let (waits, plan, threads, coming) = read.await?;
        let ship = Ship::of(&plan);
        let was = ship.as_ref().and_then(|ship| ship.heads.clone());
        let (Some(ship), Some(mut heads), true) = (ship, was, waits) else {
            return Ok(Again::AsItWas);
        };
        let over = self.overtaken(task, &heads).await?;
        if over.is_empty() {
            return Ok(Again::AsItWas);
        }
        if coming || self.is_at_work(&threads) {
            return Err(refused(ShipRefusal::Working).into());
        }
        self.on_its_branches(task).await?;
        if has_review(&plan) {
            let asked = Asked {
                at: self.heads_at_press(task).await?,
                ..asked_as(ship, answering)
            };
            let admitting = self.admits(task, &cause.actor_id, &asked);
            match cause.clone().over(Box::pin(admitting)).await {
                Ok(Pressed::Admitted(run)) => return Ok(Again::Afresh(run)),
                // What takes the place of a Ship that waits is always one of its own.
                Ok(Pressed::Sent(_)) => return Ok(Again::AsItWas),
                // All of it is there already, as where the lead pushed it: this one ends, saying so.
                Err(failed) if is_nothing(&failed) => {}
                Err(failed) => return Err(failed),
            }
        }
        for (folder, now) in self.ship_heads(task, Some(&over)).await? {
            if let Some((_, head)) = heads.iter_mut().find(|(one, _)| *one == folder) {
                *head = now;
            }
        }
        let seen = self.seen_open(task).await?;
        Ok(Again::Mended(Mended { heads, seen }))
    }
}

/// A Ship as `ship` was asked, which answers the call on it.
fn asked_as(ship: Ship, answering: &Arc<Answering>) -> Asked {
    let merges = ship.merges.then(|| Route {
        review: true,
        far: "merge".to_owned(),
    });
    let next_heads = ship.next_heads.unwrap_or_default();
    let next = ship.next;
    let queued = ship.only.map(|only| {
        let mut queued = vec![only.join(",")];
        queued.extend(next);
        queued
    });
    Asked {
        route: ship.route.or(merges),
        open_draft: ship.open_draft,
        queued_heads: match queued {
            Some(_) => next_heads,
            None => Heads::default(),
        },
        queued,
        pressed: true,
        answers: Some(answering.clone()),
        ..Asked::default()
    }
}

fn is_nothing(failed: &Failed) -> bool {
    let Failed::Act(ActError::Refused(code)) = failed else {
        return false;
    };
    let nothing = ErrorCode::ShipRefused {
        why: ShipRefusal::Nothing,
    };
    **code == nothing
}
