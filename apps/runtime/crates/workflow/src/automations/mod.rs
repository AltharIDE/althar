//! Automations: work that starts by itself on a schedule or an event, on this computer (packages/runtime/src/workflow/tasks/
//! automations.ts; docs/plans/automations.md). Here is what each is and where it stands: made, changed, turned on, paused and
//! deleted, with its cards in the coordinator's thread. One an agent makes, or changes to reach further, waits for the person
//! to turn it on. `running` starts one as its time comes, as what it listens for happens (`events`), or as
//! the person says.

mod approval;
mod cards;
mod definition;
mod events;
mod making;
pub mod running;
mod standing;

use althar_domain::AggregateType;
use althar_record::json::Json;
use althar_record::{Fact, Set, Writing};
use althar_rt_read::automations::Automation;
use althar_rt_store::{ActError, ReadError};

pub use approval::is_approved;
pub use definition::Definition;
pub use making::{Changed, Seen, change, change_for, make, propose, undo};
pub use standing::{Asked, ask, find, pause, remove, set_all_paused, set_posts_reviews, turn_on};

/// Who makes or moves one, and in which of a thread's items it shows.
#[derive(Clone, Copy, Debug)]
pub struct By<'a> {
    pub actor_id: &'a str,
    pub device_id: &'a str,
}

/// Why one can't be made or changed so, in the TypeScript's name for it.
fn refused(words: impl Into<String>) -> ActError {
    ActError::Read(ReadError::Refused {
        by: "AutomationRefused",
        words: words.into(),
    })
}

/// One's definition, or why there is none.
fn defined(row: &Automation) -> Result<Definition, ActError> {
    Definition::of(&row.defined()?)
        .ok_or_else(|| refused(format!("“{}” can't be read; make it again.", row.name)))
}

/// Said where the person hasn't said yes to what one is now, and a card that shows only its name and when it runs would ask.
fn unseen(name: &str) -> ActError {
    refused(format!(
        "“{name}” waits for the person already: only they turn on what they haven't seen."
    ))
}

/// One that isn't deleted, of a project that is still there.
fn load(writing: &Writing<'_>, automation_id: &str) -> Result<Automation, ActError> {
    writing.read(|connection| Automation::load(connection, automation_id).map_err(ActError::from))
}

/// Writes how one stands now, says what became of it, and shows it on its cards.
fn becomes(
    writing: &Writing<'_>,
    row: &Automation,
    set: &Set,
    (kind, payload): (&'static str, Json),
    actor_id: &str,
) -> Result<(), ActError> {
    let revision = writing.change(&row.id, set)?;
    writing.record(&Fact {
        project_id: Some(&row.project_id),
        aggregate_type: AggregateType::Automation,
        aggregate_id: &row.id,
        revision,
        kind,
        payload,
        actor_id,
        command_id: None,
    })?;
    cards::refresh(writing, &row.id)
}
