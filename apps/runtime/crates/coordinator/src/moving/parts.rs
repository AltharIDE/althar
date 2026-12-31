//! One part of a task's shape changed by an agent (`shapeTo`, packages/runtime/src/coordinator/taskActions.ts): who checks it,
//! how it ends, or another preset's parts; and what comes next for it (`nextOf`).

use std::borrow::Cow;

use althar_record::json::Json;
use althar_rt_read::thread::host_and_connected;
use althar_rt_store::reads::first;
use althar_rt_store::{Lane, ReadError};
use althar_rt_workflow::runs::record::{is_skipped, steps_of};

use super::shaping::{Shaping, reads_theirs};
use super::{Moves, Named, NotMoved};
use crate::picks::Pick;

/// Who reads its work before it goes up.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Reads<'a> {
    Nobody,
    /// Who its plan or the project's rules say.
    Usual,
    Named(&'a Pick),
}

/// A part of a task's shape, as an agent asks for it.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Part<'a> {
    CheckedBy(Reads<'a>),
    /// How it ends; `removed`, its pull request dropped as a part, which closes it.
    Ends {
        end: &'a str,
        removed: bool,
    },
    /// A preset by its name, and who reads the work where that isn't as it says.
    Preset(&'a str, Option<Option<&'a Pick>>),
}

impl Moves {
    /// Changes it: what was done, and what changed, in a few words each.
    pub(crate) async fn change_part(
        &self,
        of: Shaping<'_>,
        part: Part<'_>,
    ) -> Result<(Cow<'static, str>, Vec<String>), NotMoved> {
        let its_parts = Cow::Borrowed("changed its parts");
        match part {
            Part::CheckedBy(reads) => {
                let team = self.team(of.task).await?;
                if team.says("reads") {
                    return Err(reads_theirs(&of.task.slug));
                }
                let reviewer = match reads {
                    Reads::Nobody => None,
                    Reads::Usual => Some(self.reviewer(of, &team, None).await?),
                    Reads::Named(pick) => Some(self.reviewer(of, &team, Some(pick)).await?),
                };
                let said = self.review_to(of, &team, (reviewer.as_ref(), false));
                Ok((its_parts, said.await?))
            }
            Part::Ends { end, removed } => {
                // The person asked for it: their choice, as an ending changed on the plan card is, which a preset saved keeps.
                let marked = self.readied(of, Some(end)).await?;
                let said = self.end_to(of, (Some(end), &marked), (true, removed));
                Ok((its_parts, said.await?))
            }
            Part::Preset(named, review) => {
                let shaped = self.preset_to(of, (named, review), true).await?;
                Ok((shaped.made_it().into(), shaped.said))
            }
        }
    }

    /// What comes next for a task whose parts changed: Ship, where what it built isn't up yet as it now ends. `own`: its own
    /// lead asked.
    pub(crate) async fn next_of(
        &self,
        task: &Named,
        project_id: &str,
        own: bool,
    ) -> Result<String, NotMoved> {
        let id = task.id.clone();
        let plan = self.read(move |connection| {
            let plan = "SELECT parameters FROM task_plans WHERE task_id = ?1 AND state IN ('proposed', 'accepted')
            ORDER BY proposed_at DESC LIMIT 1";
            let plan: Option<String> = first(connection, plan, [&id], |row| row.get(0))?;
            let read = |plan: String| {
                Json::parse(&plan).map_err(|error| ReadError::unreadable("a task's plan", error))
            };
            plan.map(read).transpose()
        });
        let plan = plan.await?.unwrap_or(Json::Null);
        // Only one that ends in a pull request opens any.
        if !matches!(plan.text_of("end"), Some("draft" | "ready")) {
            return Ok(String::new());
        }
        // What waits has no open pull request of its own; another of the task's that is open doesn't hide its Ship.
        let commits = self.changes.commits_waiting(&task.id).await;
        if commits.unwrap_or_default() == 0 {
            return Ok(match self.pulls_open(&task.id).await?.is_empty() {
                true => " Commit its work before Ship can open a pull request.".to_owned(),
                false => String::new(),
            });
        }
        let project = project_id.to_owned();
        let host = (self.queries).read_afresh(Lane::Interactive, move |connection, reading| {
            host_and_connected(connection, reading, &project)
        });
        match host.await? {
            Some((_, true)) => {}
            Some((name, false)) => {
                return Ok(format!(
                    " Connect {name} before Ship can open its pull request."
                ));
            }
            None => {
                return Ok(
                    " Set up the repository’s code host before opening its pull request."
                        .to_owned(),
                );
            }
        }
        let steps = steps_of(&plan);
        let reads = |step: &Json| step.text_of("key") == Some("review") && !is_skipped(step);
        let opens = match steps.iter().any(reads) {
            true => "runs its review, then opens",
            false => "opens",
        };
        let own = match own {
            true => ", and it ships once your turn ends",
            false => "",
        };
        Ok(format!(
            " Ship {opens} its pull request: call ship_task (or pass ship) where the person asked for it to go up now{own}; else it waits for their Ship."
        ))
    }
}
