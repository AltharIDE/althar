//! The person's own order of a project's Up next (`move` and `oldestFirst`, packages/runtime/src/workflow/busy/busy.ts; ADR-065):
//! what continues and the line are one, and it is kept on each task (`line_at`), so a restart keeps it and a task that joins
//! later goes to its end.

use althar_kit::clock::iso_of_millis;
use althar_kit::js::date_parse;
use althar_record::{Writing, sql};
use althar_rt_read::standing::line::Places;
use althar_rt_read::standing::line::minding::Minds;
use althar_rt_read::standing::line::queue::{self, Standing};
use althar_rt_store::ActError;
use althar_rt_store::cards::touch_task;
use althar_rt_store::reads::first;

use super::Busy;

/// A task in its project's Up next, as it stands.
struct InBand {
    task_id: String,
    at: String,
    natural: Option<Standing>,
}

/// What a time a millisecond later is, as the store keeps times.
fn after(at: &str) -> String {
    let millis = date_parse(at).unwrap_or_default();
    iso_of_millis(millis as i64 + 1)
}

impl Busy {
    fn band(&self, writing: &Writing<'_>, project_id: &str) -> Result<Vec<InBand>, ActError> {
        let inner = &self.0;
        let on_their_way = inner.mind.on_their_way();
        writing.read(|connection| {
            let all = queue::waiters(connection, &*inner.mind, Some(project_id))?;
            if all.is_empty() {
                return Ok(Vec::new());
            }
            let places = Places::read(connection, inner.machine, &inner.minding, on_their_way)?;
            let ranked = queue::rank(connection, &places.asides, &inner.mind.standings(), all)?;
            let band = queue::band(&ranked, project_id, &places.working());
            let band = band.into_iter().map(|one| InBand {
                task_id: one.task_id.to_owned(),
                at: one.standing.at.clone(),
                natural: Some(one.natural.clone()),
            });
            Ok(band.collect())
        })
    }

    /// Puts a task in its project's Up next at a place, from 0, the rest keeping their order; one past the end is its end.
    /// False, and nothing moved, where it doesn't wait there; `joining`, one about to wait is put there for when it does.
    pub fn move_to(
        &self,
        writing: &Writing<'_>,
        task_id: &str,
        to: i64,
        joining: bool,
    ) -> Result<bool, ActError> {
        let project: Option<String> = writing.read(|connection| {
            let project = "SELECT project_id FROM tasks WHERE id = ?1";
            first(connection, project, [task_id], |row| row.get(0)).map_err(ActError::from)
        })?;
        let Some(project) = project else {
            return Ok(false);
        };
        let _deciding = self.0.mind.decide();
        let mut order = self.band(writing, &project)?;
        // In the order nobody changed: back in it, nothing of the project's is the person's.
        let mut natural: Vec<&InBand> = order.iter().collect();
        natural.sort_by(|a, b| a.natural.cmp(&b.natural));
        let natural: Vec<String> = natural.into_iter().map(|one| one.task_id.clone()).collect();
        let mut times: Vec<String> = order.iter().map(|one| one.at.clone()).collect();
        let it = match order.iter().position(|one| one.task_id == task_id) {
            Some(at) => order.remove(at),
            // One about to join, such as a plan the person starts by moving it.
            None if joining => {
                let at = writing.timestamp()?;
                times.push(at.clone());
                InBand {
                    task_id: task_id.to_owned(),
                    at,
                    natural: None,
                }
            }
            None => return Ok(false),
        };
        let at = usize::try_from(to).unwrap_or(0).min(order.len());
        order.insert(at, it);
        // What the person put somewhere is the order up to the last task not where it would stand by default; those after it
        // stand where they would anyway, and are put nowhere.
        let moved = (order.iter().enumerate())
            .rposition(|(nth, one)| natural.get(nth) != Some(&one.task_id));
        let put = moved.map_or(0, |last| last + 1);
        if put == 0 {
            in_no_order(writing, &project)?;
        }
        // Each put takes one of the times the band stands at now, in its new order, rising: its work keeps the places it stands
        // at among other projects', and a task that joins later goes after them.
        let mut last = String::new();
        for (nth, one) in order.iter().enumerate() {
            if nth < put {
                let stands = times.get(nth).unwrap_or(&one.at);
                last = match *stands > last {
                    true => stands.clone(),
                    false => after(&last),
                };
                writing.run(
                    sql!("UPDATE tasks SET line_at = ?1 WHERE id = ?2"),
                    [&last, &one.task_id],
                )?;
            } else if put > 0 {
                super::look::unplace(writing, &one.task_id)?;
            }
        }
        self.moved(writing, &order)?;
        Ok(true)
    }

    /// Puts a project's line back in the order its tasks began waiting.
    pub fn oldest_first(&self, writing: &Writing<'_>, project_id: &str) -> Result<(), ActError> {
        let _deciding = self.0.mind.decide();
        let band = self.band(writing, project_id)?;
        in_no_order(writing, project_id)?;
        self.moved(writing, &band)
    }

    /// Each one's place in the line changed: their cards are read again, and the queue is looked at.
    fn moved(&self, writing: &Writing<'_>, band: &[InBand]) -> Result<(), ActError> {
        for one in band {
            touch_task(writing, &one.task_id)?;
        }
        let busy = self.clone();
        writing.once_kept(move || busy.wake());
        Ok(())
    }
}

fn in_no_order(writing: &Writing<'_>, project_id: &str) -> Result<(), ActError> {
    writing.run(
        sql!("UPDATE tasks SET line_at = NULL WHERE project_id = ?1 AND line_at IS NOT NULL"),
        [project_id],
    )?;
    Ok(())
}
