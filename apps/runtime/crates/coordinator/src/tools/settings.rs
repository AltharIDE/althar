//! The settings the Settings screens show, read and changed by an agent (`read_settings` and `change_settings`,
//! packages/runtime/src/coordinator/tools/settingsTools.ts; [`crate::settings`]).

use althar_record::json::Json as Kept;
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::catalog::Role;
use althar_tools::failure::Failure;
use althar_tools::registry::{Answer, Call};

use super::planner::{Planning, text};
use crate::settings::{Asked, Asking, Changer};

/// What was given, as the record keeps it: an object's fields in the order JavaScript has them.
pub(super) fn kept(given: &Json) -> Kept {
    match given {
        Json::Null => Kept::Null,
        Json::Bool(is) => Kept::Bool(*is),
        Json::Number(number) => Kept::Number(*number),
        Json::String(text) => Kept::Text(text.clone()),
        Json::Array(all) => Kept::List(all.iter().map(kept).collect()),
        Json::Object(object) => {
            let entries = object.entries().into_iter();
            Kept::Fields(
                entries
                    .map(|(key, value)| (key.to_owned(), kept(value)))
                    .collect(),
            )
        }
    }
}

/// Who asks: a task's lead, or the project's coordinator.
pub(super) fn asking(access: Access) -> Asking {
    let is_lead = access.role == Role::Lead;
    Asking {
        project_id: access.project_id,
        thread_id: access.thread_id,
        by: Changer {
            task: access.task_id.filter(|_| is_lead),
            is_lead,
        },
    }
}

/// `read_settings`: one section, or every one, in the words of its screen.
pub(super) async fn read_settings(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let planner = planning.get()?;
    let given = call.input.unwrap_or_default();
    let section = text(&given, "section");
    let project_id = &call.access.project_id;
    let described = Box::pin(planner.settings.describe(project_id, section)).await;
    Ok(Answer::Text(
        described.map_err(|error| planner.failed(error))?,
    ))
}

/// `change_settings`: a section's settings, made at once or asked of the person, or a change of an agent's undone.
pub(super) async fn change_settings(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let planner = planning.get()?;
    if call.access.role == Role::Reviewer {
        return Err(Failure::Refused("A reviewer only reads.".to_owned()));
    }
    let given = call.input.unwrap_or_default();
    let said = |name: &str| text(&given, name).map(str::to_owned);
    let asked = Asked {
        section: said("section"),
        change: given.field("change").map(kept),
        undo: said("undo"),
        why: said("why"),
        waits: None,
    };
    let changed = Box::pin(planner.settings.change(asking(call.access), asked)).await;
    Ok(Answer::Text(
        changed.map_err(|error| planner.failed(error))?,
    ))
}
