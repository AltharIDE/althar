//! A Ship that couldn't go up, tried again or taken the place of by a fresh press (`shipWaits`, `shipAgain`,
//! packages/runtime/src/workflow/runs/runShipping.ts): a fresh press goes with what waits as the person presses, and so does one
//! tried again where its lead mended the branch meanwhile, as after the commits it was to send were written again.

use althar_kit::errors::ShipRefusal;
use althar_record::rusqlite::Connection;
use althar_record::{Writing, sql};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

use super::parameters::{Ship, has_review};
use super::pressing::{refused, texts};
use super::records::Run;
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

impl Listening {
    /// What a Ship that couldn't go up is to send as the person tries it again, where what it was to can't go any more, as where
    /// its lead mended the branch since: what waits as they press, as for a fresh press. None where that still goes, and no
    /// commit after it. What was committed since is read first where it has a review, by an agent.
    pub(super) async fn mended(&self, run: &Run) -> Result<Option<Mended>, Failed> {
        let (its, task) = (run.clone(), run.task.as_str());
        let read = self.read(move |connection| {
            let waits = ship_waits(connection, &its.id)?;
            let threads = "SELECT id FROM threads WHERE task_id = ?1";
            let threads: Vec<String> = rows(connection, threads, [&its.task], |row| row.get(0))?;
            let coming = is_coming(connection, &its.task)?;
            Ok((waits, its.plan(connection)?, threads, coming))
        });
        let (waits, plan, threads, coming) = read.await?;
        let was = Ship::of(&plan).and_then(|ship| ship.heads);
        let (Some(mut heads), true) = (was, waits) else {
            return Ok(None);
        };
        let over = self.overtaken(task, &heads).await?;
        if over.is_empty() {
            return Ok(None);
        }
        if coming || self.is_at_work(&threads) {
            return Err(refused(ShipRefusal::Working).into());
        }
        self.on_its_branches(task).await?;
        if has_review(&plan)
            && (self.waits_on_open(task, None).await? > 0
                || !self.unshipped_of(task).await?.is_empty())
        {
            return Err(ActError::owed("the review before a Ship").into());
        }
        for (folder, now) in self.ship_heads(task, Some(&over)).await? {
            if let Some((_, head)) = heads.iter_mut().find(|(one, _)| *one == folder) {
                *head = now;
            }
        }
        let seen = self.seen_open(task).await?;
        Ok(Some(Mended { heads, seen }))
    }
}
