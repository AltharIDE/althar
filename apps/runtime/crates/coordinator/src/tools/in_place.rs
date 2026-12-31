//! `make_it_a_change` of a task that isn't a quick one any more (`changeInPlace`, packages/runtime/src/coordinator/coordinator.ts;
//! a task is a conversation plus parts): renamed for what it does, its review put on by the model named or taken off, and its
//! ending a pull request; Ship then reviews and opens it.

use althar_record::fields;
use althar_record::json::Json as Kept;
use althar_rt_store::cards::touch_card;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::task_title::retitle_task;
use althar_rt_store::{ActError, content};
use althar_rt_workflow::runs::reshaping::Reshape;
use althar_rt_workflow::runs::team::TeamAsked;
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::failure::Failure;
use althar_tools::registry::Answer;

use super::changing::{Change, Task};
use super::planner::Planner;

impl Change {
    fn ending(&self) -> &'static str {
        match self.end.as_deref() {
            None => "ending on its branch: its repository isn’t on a code host Althar knows",
            Some("ready") => "ending in a pull request ready for review",
            Some(_) => "ending in a draft pull request",
        }
    }

    /// What its lead is told of a task made a change where it stands.
    fn answer_in_place(&self) -> String {
        let (title, who, ends) = (&self.title, self.who(), self.ending());
        let is_reviewed = self.review.is_some();
        let next = match (self.end.is_some(), is_reviewed) {
            (false, false) => "it stays on its branch here, with no pull request to open.",
            (false, true) => {
                "its review reads it, and it stays on its branch here, with no pull request to open."
            }
            (true, false) => {
                "Ship opens its pull request, where the person asked for it to go up now with ship_task (it ships once your turn ends), else with their Ship. Don't push or open it yourself."
            }
            (true, true) => {
                "Ship runs its review, then opens its pull request, where the person asked for it to go up now with ship_task (it ships once your turn ends), else with their Ship. Don't push or open it yourself."
            }
        };
        format!(
            "The task is a change now, called “{title}”, {who}, {ends}. Commit your work: {next}"
        )
    }
}

impl Planner {
    pub(super) async fn changes_in_place(
        &self,
        access: &Access,
        given: &Json,
        task: &Task,
    ) -> Result<Answer, Failure> {
        self.titled(given)?;
        let team = self.runs.team(&task.id, &task.thread).await;
        let team = team.map_err(|error| self.failed(error))?;
        let Some(team) = team.filter(|team| team.lead.is_some()) else {
            return Err(Failure::Refused(
                "This task has no lead in its plan to make a change of.".to_owned(),
            ));
        };
        let asked = self.asked_for(access, given, task).await?;
        let branched = self.runs.branches_change(&task.id).await;
        branched.map_err(|error| self.failed(error))?;
        if asked.title != task.title {
            self.retitles(task, &asked.title).await?;
        }
        let system = &self.parts.instance.system_id;
        // Its review reads what its lead builds now, at Ship, not a pull request's head as it stood while it was a prototype.
        let steps = match &asked.review {
            Some(review) => vec![review.planned("review")],
            None => Vec::from_iter(team.review.map(|mut own: Kept| {
                own.set_before("skipped", true, &[]);
                own
            })),
        };
        let changing = TeamAsked {
            task_id: task.id.clone(),
            steps,
            actor_id: system.clone(),
            at_ship: true,
            word: true,
        };
        let changed = Box::pin(self.runs.change_team(changing)).await;
        changed.map_err(|error| self.failed(error))?;
        let change = Reshape {
            end: Some(asked.end.clone()),
            after_merge: asked.review.is_some().then_some(None),
            ..Reshape::default()
        };
        let reshaped = self.runs.reshape(&task.id, system, change).await;
        reshaped.map_err(|error| self.failed(error))?;
        let line = content!(Notice;
            "source" => "runtime",
            "severity" => "info",
            "title" => format!("This task is a change now: {}, {}.", asked.who(), asked.ending()),
            "role" => "aside",
        );
        let (at, id) = (At::of(&task.project, &task.thread), task.id.clone());
        let said = self.write(move |writing| {
            add_item(writing, &at, &line)?;
            touch_card(writing, &id)
        });
        said.await?;
        Ok(Answer::Text(asked.answer_in_place()))
    }

    /// Renamed by Althar for what it does; a pull request of its keeps the title it has.
    async fn retitles(&self, task: &Task, title: &str) -> Result<(), Failure> {
        let mut envelope = self
            .command(
                "task.rename",
                fields! { "taskId" => task.id.as_str(), "title" => title },
            )
            .await?;
        envelope.actor_id = self.parts.instance.system_id.clone();
        let (id, title) = (task.id.clone(), title.to_owned());
        let renamed = self.parts.ledger.write(None, move |writing| {
            retitle_task(writing, &envelope, &id, &title).map(drop)
        });
        renamed.await.map_err(|error: ActError| self.failed(error))
    }
}
