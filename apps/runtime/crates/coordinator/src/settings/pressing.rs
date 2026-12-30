//! The person's press on what an agent changed or asks to change: yes or no on its card, and Undo on its line (`answer`,
//! `undo`, packages/runtime/src/coordinator/tools/settingsTools.ts).

use althar_record::json::Json;
use althar_record::{Cause, Writing};
use althar_rt_store::ActError;

use super::making::After;
use super::rows::{self, Decided, Ends, Kept};
use super::sections::{Section, section_of};
use super::values::holds;
use super::{Settings, Unmade, all_hold, taken};

/// How the person's press on a line or card went.
enum Pressed {
    Made(After, String),
    /// The setting isn't as it stood when it was asked or made.
    Moved,
}

/// Whether what was made is what the card said, whole, and nothing beside it.
fn is_as_said(section: &Section, card: &Kept, made: &Decided) -> bool {
    let within = |all: &Json, some: &Json| {
        let some = some.fields().unwrap_or_default();
        some.iter().all(|(key, value)| {
            let map = section
                .field(key)
                .map(|field| field.map)
                .unwrap_or_default();
            all.get(key)
                .is_some_and(|there| holds(map, Some(there), value))
        })
    };
    within(&card.after, &made.after) && within(&made.after, &card.after)
}

impl Settings {
    /// The person's answer to an agent's card: yes makes what it says, as their own change, where it is still that.
    pub async fn answer(&self, cause: Cause, item_id: &str, yes: bool) -> Result<(), ActError> {
        let answering = Box::pin(self.answers(cause, item_id, yes));
        self.0.one.with_lock("settings", answering).await
    }

    async fn answers(&self, cause: Cause, item_id: &str, yes: bool) -> Result<(), ActError> {
        let Some(row) = self.row(item_id, "asked").await? else {
            return Ok(());
        };
        if !yes {
            return self.settles(cause, row, Ends::Declined).await;
        }
        const MOVED: Ends = Ends::Moot("It changed since it was asked, so nothing was done.");
        let made = self.presses(&cause, &row, true).await?;
        match made {
            Pressed::Made(after, project_id) => {
                self.goes_on(&project_id, after).await;
                Ok(())
            }
            Pressed::Moved => self.settles(cause, row, MOVED).await,
        }
    }

    /// The person's Undo on an agent's line: what it changed goes back at once, as their own change.
    pub async fn undo(&self, cause: Cause, item_id: &str) -> Result<(), ActError> {
        let undoing = Box::pin(self.undoes(cause, item_id));
        self.0.one.with_lock("settings", undoing).await
    }

    async fn undoes(&self, cause: Cause, item_id: &str) -> Result<(), ActError> {
        let Some(row) = self.row(item_id, "done").await? else {
            return Ok(());
        };
        const MOVED: Ends = Ends::Moot("It changed again since, so Undo left it as it is.");
        match self.presses(&cause, &row, false).await? {
            Pressed::Made(after, project_id) => {
                self.goes_on(&project_id, after).await;
                Ok(())
            }
            Pressed::Moved => self.settles(cause, row, MOVED).await,
        }
    }

    /// The change a line or card stands for, where it still stands so.
    async fn row(&self, item_id: &str, state: &'static str) -> Result<Option<Kept>, ActError> {
        let item_id = item_id.to_owned();
        let row = self.read(move |connection| rows::of_item(connection, &item_id));
        Ok(row.await?.filter(|row| row.state == state))
    }

    async fn settles(&self, cause: Cause, row: Kept, ends: Ends) -> Result<(), ActError> {
        let instance = self.0.parts.instance.clone();
        let settles = move |writing: &Writing<'_>| rows::settle(writing, &row, ends, &instance);
        self.0.parts.ledger.write(Some(cause), settles).await
    }

    /// Makes what a card asks (`forward`), or puts back what a change was, as the person's press; nothing where the setting
    /// moved since.
    async fn presses(&self, cause: &Cause, row: &Kept, forward: bool) -> Result<Pressed, ActError> {
        let Some(section) = section_of(&row.section) else {
            return Ok(Pressed::Moved);
        };
        let project_id = match &row.project_id {
            Some(project_id) => project_id.clone(),
            None => {
                let thread = row.thread_id.clone();
                let of = self.read(move |connection| rows::project_of(connection, &thread));
                of.await?
            }
        };
        let (stood, change) = match forward {
            true => (&row.before, &row.change),
            false => (&row.after, &row.before),
        };
        let (ready, now) = self.look(section, &project_id).await?;
        if !all_hold(section, &now, stood) {
            return Ok(Pressed::Moved);
        }
        let change = Json::Fields(taken(section, change)?);
        let planned = self
            .plan(section, &project_id, change, ready, !forward)
            .await?;
        if section.id == "althar/skills" {
            self.turn_skills(&planned).await?;
        }
        let instance = self.0.parts.instance.clone();
        let kept = row.clone();
        let make = move |writing: &Writing<'_>| {
            let made = planned.make(writing, &instance.person_id, &instance)?;
            // Their yes is to what the card says: that, and nothing else, still in the one transaction it is made in.
            if forward && !is_as_said(section, &kept, &made.decided) {
                return Err(Unmade::Moot);
            }
            let ends = if forward { Ends::Pressed } else { Ends::Undone };
            rows::settle(writing, &kept, ends, &instance)?;
            Ok(made.after)
        };
        match self.0.parts.ledger.write(Some(cause.clone()), make).await {
            Ok(after) => Ok(Pressed::Made(after, project_id)),
            Err(Unmade::Failed(error)) => Err(error),
            Err(Unmade::Nothing | Unmade::Moot | Unmade::Waits(..)) => Ok(Pressed::Moved),
        }
    }
}
