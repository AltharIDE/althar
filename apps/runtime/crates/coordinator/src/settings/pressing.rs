//! The person's press on what an agent changed or asks to change: yes or no on its card, and Undo on its line (`answer`,
//! `undo`, packages/runtime/src/coordinator/tools/settingsTools.ts).

use althar_record::json::Json;
use althar_record::{Cause, Writing};
use althar_rt_store::ActError;

use super::making::{self, After};
use super::rows::{self, Decided, Ends, Kept};
use super::sections::{Section, section_of};
use super::values::{holds, moved};
use super::{Settings, Unmade, all_hold, taken};

/// How the person's press on a line or card went.
enum Pressed {
    Made(After, String),
    /// The setting isn't as it stood when it was asked or made.
    Moved,
}

/// Whether what moves is what the card said would, whole, and nothing beside it.
fn is_as_said(section: &Section, card: &Kept, now: &Json) -> bool {
    // What a card kept that named more than it moved said of the rest was that it stays.
    let said = (card.after.fields().unwrap_or_default().iter()).filter_map(|(key, after)| {
        let map = section
            .field(key)
            .map(|field| field.map)
            .unwrap_or_default();
        let before = card.before.get(key).unwrap_or(&Json::Null);
        moved(map, before, after).map(|(_, after)| (key.clone(), after))
    });
    let said = Json::Fields(said.collect());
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
    within(&said, now) && within(now, &said)
}

/// Whether the accounts work runs on are said now as the card said them: a list whose accounts are gone since lets in every
/// one, though it is the same list.
fn accounts_are_as_said(
    writing: &Writing<'_>,
    card: &Kept,
    made: &Decided,
) -> Result<bool, ActError> {
    const KEY: &str = "onlyAccounts";
    let Some(now) = made.moves.iter().find(|one| one.key == KEY) else {
        return Ok(true);
    };
    let said = writing.read(|connection| Ok::<_, ActError>(rows::lines_of(connection, card, KEY)?));
    Ok(said? == now.changes)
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
                self.brings_files(&row);
                Ok(())
            }
            Pressed::Moved => self.settles(cause, row, MOVED).await,
        }
    }

    /// A setup a task's lead asked for, once the person says yes to it, copies the files it names into that task's folder too:
    /// a later one's are as it is made.
    fn brings_files(&self, row: &Kept) {
        let (Some(task_id), "project/running") = (&row.by.task, row.section.as_str()) else {
            return;
        };
        let setup = row.after.get("setup").and_then(Json::fields);
        let agreed = setup
            .unwrap_or_default()
            .iter()
            .filter_map(|(name, setup)| {
                let copy = making::words(setup.get("copy"));
                (!copy.is_empty()).then(|| (name.clone(), copy))
            });
        let agreed: Vec<_> = agreed.collect();
        if !agreed.is_empty() {
            self.0.parts.setups.bring_agreed(task_id, agreed);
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
        let mut change = Json::Fields(taken(section, change)?);
        let mut ready = ready;
        let is_skills = section.id == "althar/skills";
        if is_skills {
            change = making::skills_moved(&change, &mut ready)?;
            // Looked at before Althar's store changes, which the record then follows.
            if forward && !is_as_said(section, row, &change) {
                return Ok(Pressed::Moved);
            }
        }
        self.know_accounts(&mut ready, [&now, &change]).await?;
        // Looked at again as it is written: what the person changed meanwhile stays theirs.
        let change = (Some(stood.clone()), change);
        let planned = self
            .plan(section, &project_id, change, ready, !forward)
            .await?;
        let turned = match is_skills {
            true => match self.turn_skills(&planned.change).await? {
                Some(turned) => turned,
                None => return Ok(Pressed::Moved),
            },
            false => Vec::new(),
        };
        let instance = self.0.parts.instance.clone();
        let kept = row.clone();
        let make = move |writing: &Writing<'_>| {
            let made = planned.make(writing, &instance.person_id, &instance)?;
            // Their yes is to what the card says: that, and nothing else, still in the one transaction it is made in.
            if forward
                && !(is_as_said(section, &kept, &made.decided.after)
                    && accounts_are_as_said(writing, &kept, &made.decided)?)
            {
                return Err(Unmade::Moot);
            }
            let ends = if forward { Ends::Pressed } else { Ends::Undone };
            rows::settle(writing, &kept, ends, &instance)?;
            Ok(made.after)
        };
        let made = self.0.parts.ledger.write(Some(cause.clone()), make).await;
        if made.is_err() {
            self.turn_back(turned).await;
        }
        match made {
            Ok(after) => Ok(Pressed::Made(after, project_id)),
            Err(Unmade::Failed(error)) => Err(error),
            Err(Unmade::Nothing | Unmade::Moot | Unmade::Waits(..)) => Ok(Pressed::Moved),
        }
    }
}
