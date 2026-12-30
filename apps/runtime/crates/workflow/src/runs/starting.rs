//! A plan's run made, and its lead on its first step (`run`, packages/runtime/src/workflow/runs/runs.ts).

use althar_rt_store::ActError;
use althar_rt_store::cards::touch_card;

use super::admission::{Begun, Made};
use super::service::Runs;

impl Runs {
    /// Runs an accepted plan: its first step has its place, and its lead is on it, or it waits for its place or its checkout.
    /// None where no run was made: the plan has one, isn't accepted any more, or its task is over.
    pub async fn run(&self, plan_id: &str, task_id: &str) -> Result<Option<Begun>, ActError> {
        let (admits, id) = (self.0.own(), plan_id.to_owned());
        let made = self
            .0
            .write(move |writing| admits.admitting().run(writing, &id));
        let Some(Made {
            run,
            attempt,
            place,
        }) = made.await?
        else {
            return Ok(None);
        };
        let Some(_place) = place else {
            self.0.busy.wake();
            // Its card says so, after what it says is written.
            let task = task_id.to_owned();
            self.0
                .write(move |writing| touch_card(writing, &task))
                .await?;
            return Ok(Some(Begun::Waiting));
        };
        // Local, held for its checkout, it waits as one with no place does (ADR-091).
        Ok(Some(match self.0.starts_first(&run, &attempt).await? {
            true => Begun::Running,
            false => Begun::Waiting,
        }))
    }
}
