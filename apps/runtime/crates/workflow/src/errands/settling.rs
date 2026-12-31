//! What the watchers of an errand do of it as they read what has become of its steps (`settle`, `tell`, `retell`, `news`,
//! packages/runtime/src/connections/errands/errands.ts): closed or moved on by what happened without it, said to wait on the
//! person, or heard news of.

use althar_record::{Writing, set};
use althar_rt_place::errands::notes::{Happened, ended_note, progress_note, settled_note};
use althar_rt_place::errands::step_notes::StepNote;
use althar_rt_place::errands::step_receipt;
use althar_rt_place::errands::step_words::SaidStep;
use althar_rt_store::ActError;
use althar_rt_store::reads::first;

use super::kept::{State, errand_of, steps_of};
use super::{Errands, move_saying, say, say_in, seen_in, step_done};

/// The steps left from one that doesn't go on, and what happened that stops it.
#[derive(Clone, Debug)]
pub struct Left {
    pub steps: Vec<SaidStep>,
    pub happened: Happened,
    /// What the person can do, where it can't go on; none where what it waited for came while Althar couldn't watch for it.
    pub can: Option<String>,
}

/// What has become of an errand's steps, as read of it at `revision`.
#[derive(Clone, Debug)]
pub struct Closing {
    pub revision: i64,
    /// Its steps done already by someone else, by their keys, and what happened to each.
    pub done: Vec<String>,
    pub happened: Vec<Happened>,
    pub left: Option<Left>,
}

impl Errands {
    /// Settles an open or held errand by what has become of its steps, each with one line: those done already, and the errand
    /// done with them or going on with its next step; or, with steps left that don't go on, closed. Nothing where it has moved
    /// since it was read (resumed, held anew, closed), or where a step's own call is under way: that call finishes it.
    pub async fn settle(&self, errand_id: &str, closing: Closing) -> Result<(), ActError> {
        let id = errand_id.to_owned();
        let system = self.instance.system_id.clone();
        let settling = move |writing: &Writing<'_>| {
            let read = seen_in(writing, |connection| {
                let revision = "SELECT revision FROM errands WHERE id = ?1";
                let revision: Option<i64> = first(connection, revision, [&id], |row| row.get(0))?;
                Ok((
                    errand_of(connection, &id)?,
                    revision,
                    steps_of(connection, &id)?,
                ))
            })?;
            let (Some(row), revision, steps) = read else {
                return Ok(());
            };
            let goes = matches!(row.state, State::Open | State::Paused);
            if !goes || revision != Some(closing.revision) {
                return Ok(());
            }
            let Closing {
                done,
                happened,
                left,
                ..
            } = closing;
            let touched = done.len() + usize::from(left.is_some());
            for step in steps.iter().filter(|step| !step.done).take(touched) {
                let said = &step.said;
                let asked = seen_in(writing, |connection| {
                    step_receipt(connection, &row.project_id, &said.tool, &said.target)
                })?;
                if asked.is_some() {
                    return Ok(());
                }
            }
            for key in &done {
                step_done(writing, &row.id, key)?;
            }
            if let Some(Left {
                steps,
                happened: last,
                can,
            }) = left
            {
                let (note, reason) = match can {
                    Some(can) => {
                        let reason = format!("It can’t go on: {}. {can}", last.said);
                        (ended_note(&happened, &steps, &last, &can), reason)
                    }
                    None => {
                        let note = settled_note(&happened, Some((&steps, &last)));
                        let reason = format!(
                            "What it waited for happened while Althar couldn’t watch for it: {}",
                            note.title
                        );
                        (note, reason)
                    }
                };
                let of = (State::Cancelled, Some(reason.as_str()));
                return move_saying(writing, &row, of, &note, &system);
            }
            let Some(next) = steps
                .into_iter()
                .find(|step| !step.done && !done.contains(&step.key))
            else {
                let note = settled_note(&happened, None);
                return move_saying(writing, &row, (State::Done, None), &note, &system);
            };
            // Done already by someone else, its next step goes on as it was: said once, as those steps are done now.
            if !done.is_empty() {
                say(writing, &row, &progress_note(&happened, &next.said), true)?;
                heard(writing, &row.id)?;
            }
            Ok::<_, ActError>(())
        };
        self.ledger.write(None, settling).await
    }

    /// Says once what an open errand waits for that only the person can do, in its thread and its tasks', as its one reminder,
    /// so nothing says it again while it stays open.
    pub async fn tell(&self, errand_id: &str, note: StepNote) -> Result<(), ActError> {
        let id = errand_id.to_owned();
        let telling = move |writing: &Writing<'_>| {
            let row = seen_in(writing, |connection| errand_of(connection, &id))?;
            let Some(row) = row.filter(|row| row.state == State::Open) else {
                return Ok(());
            };
            say(writing, &row, &note, false)?;
            let at = writing.timestamp()?;
            writing.change(&id, &set!("errands"; "reminded_at" => at))?;
            Ok::<_, ActError>(())
        };
        self.ledger.write(None, telling).await
    }

    /// Says again, quietly and in the errand's own thread only, what a merge errand still has to merge: as a step for a task
    /// finds its pull request, so the thread's merging line follows it from the task's name to its number.
    pub async fn retell(&self, errand_id: &str, note: StepNote) -> Result<(), ActError> {
        let id = errand_id.to_owned();
        let telling = move |writing: &Writing<'_>| match seen_in(writing, |connection| {
            errand_of(connection, &id)
        })? {
            Some(row) => say_in(writing, &row, &note, true),
            None => Ok(()),
        };
        self.ledger.write(None, telling).await
    }

    /// Something was heard of what it waits for, so it isn't quiet: its thread is woken apart, for a fresh read.
    pub async fn news(&self, errand_id: &str) -> Result<(), ActError> {
        let id = errand_id.to_owned();
        let hearing = move |writing: &Writing<'_>| heard(writing, &id);
        self.ledger.write(None, hearing).await
    }
}

fn heard(writing: &Writing<'_>, id: &str) -> Result<(), ActError> {
    let at = writing.timestamp()?;
    writing.change(id, &set!("errands"; "news_at" => at))?;
    Ok(())
}
