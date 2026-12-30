//! A lead's turn that ends with what stands open of its round, its last message or its report where nothing follows it, only
//! pointing back at what folded ("the proposal is above"), is told once to say it again in full (`restate`,
//! packages/runtime/src/workflow/runs/runs.ts; ADR-099). A turn that answered that isn't told again. Nothing for another
//! thread, a turn more input waits behind, or a round with nothing said before what stands open.

use althar_kit::js;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_store::follow_ups::TurnEnd;
use althar_rt_store::last_message::{RESTATE_START, RoundItem, restate_words, to_restate};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

use super::super::service::Runs;
use super::reads::is_queued;

/// What a round's items say, in order: whether each is a report, its text, and whether the turn that ended wrote it.
type Said = (bool, String, bool);

/// The words of the turn's last message that only point back, where it is to be said again.
fn pointing(
    connection: &Connection,
    thread_id: &str,
    turn_id: &str,
) -> Result<Option<String>, ReadError> {
    let task = "SELECT kind = 'task' FROM threads WHERE id = ?1";
    let of_task: Option<bool> = first(connection, task, [thread_id], |row| row.get(0))?;
    if of_task != Some(true) || is_queued(connection, thread_id)? {
        return Ok(None);
    }
    let answering = first(
        connection,
        "SELECT 1 FROM turn_delivery_inputs d JOIN user_inputs u ON u.id = d.user_input_id
            WHERE d.delivery_id = ?1 AND substr(u.body, 1, ?2) = ?3 LIMIT 1",
        (turn_id, js::length(RESTATE_START) as i64, RESTATE_START),
        |_| Ok(()),
    )?;
    if answering.is_some() {
        return Ok(None);
    }
    let began = "SELECT min(sequence) FROM thread_items WHERE delivery_id = ?1";
    let began: Option<Option<i64>> = first(connection, began, [turn_id], |row| row.get(0))?;
    let Some(began) = began.flatten() else {
        return Ok(None);
    };
    // The round, since what was last said to the lead: what it said, and its reports on its work.
    let said: Vec<(String, i64, String)> = rows(
        connection,
        "SELECT kind, sequence, content FROM thread_items
            WHERE thread_id = ?1
              AND sequence > coalesce((SELECT max(sequence) FROM thread_items WHERE thread_id = ?1 AND kind = 'user_message'), 0)
              AND (kind = 'agent_message' OR (kind = 'step_result' AND step IN ('implement', 'settle')))
            ORDER BY sequence",
        [thread_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let mut round: Vec<Said> = Vec::new();
    for (kind, sequence, content) in said {
        let content = Json::parse(&content)
            .map_err(|error| ReadError::unreadable("what a lead said", error))?;
        let report = kind != "agent_message";
        let text = match report {
            false => content.text_of("text"),
            true => content.text_of("built").or(content.text_of("summary")),
        };
        round.push((
            report,
            text.unwrap_or_default().to_owned(),
            sequence >= began,
        ));
    }
    let items = round.iter().map(|(report, text, this_turn)| RoundItem {
        report: *report,
        text,
        this_turn: *this_turn,
    });
    Ok(to_restate(&items.collect::<Vec<_>>()))
}

impl Runs {
    /// Whether the turn's lead was told to say its last message again.
    pub(super) async fn restates(&self, turn: &TurnEnd) -> bool {
        let told = async {
            let (thread, id) = (turn.thread_id.clone(), turn.turn_id.clone());
            let read = self
                .0
                .read(move |connection| pointing(connection, &thread, &id));
            let Some(pointing) = read.await? else {
                return Ok::<_, ActError>(false);
            };
            let words = restate_words(&pointing);
            self.tells_quietly(&turn.thread_id, ("restate", &turn.turn_id), &words)
                .await?;
            Ok(true)
        };
        told.await.unwrap_or_else(|error| {
            tracing::warn!(%error, "Could not read whether a turn’s last message stands alone");
            false
        })
    }
}
