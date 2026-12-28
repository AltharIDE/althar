//! The person's presets, as they are kept (packages/runtime/src/agents/models/presets.ts): a named set of a task's
//! starting parts, only a start. Theirs are saved, edited and removed; one built in stays as it is, naming no model, and
//! the person tunes it as their own. Each write is said on the log of the project the preset is kept to, else on the
//! workspace's own.

use althar_domain::{AggregateType, kinds};
use althar_kit::errors::{ErrorCode, PresetRefusedWhy};
use althar_kit::js;
use althar_record::json::Json;
use althar_record::{Change, Fact, WriteError, Writing, fields, sql};
use althar_rt_store::ActError;
use althar_rt_store::ReadError;
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::first;
use althar_wire::generated::{PresetParts, PresetTuning};

use crate::preset_parts::{of_plan, parts_json};

/// The kind it is refused by, where it isn't there.
const KIND: &str = "preset";

/// A preset Althar has built in, as far as tuning it reads it: its id, its name and its brief.
struct BuiltIn {
    id: &'static str,
    name: &'static str,
    brief: &'static str,
}

const BUILT_IN: [BuiltIn; 5] = [
    BuiltIn {
        id: "builtin:chat",
        name: "Chat",
        brief: "",
    },
    BuiltIn {
        id: "builtin:change",
        name: "Change",
        brief: "",
    },
    BuiltIn {
        id: "builtin:small-change",
        name: "Small change",
        brief: "",
    },
    BuiltIn {
        id: "builtin:review",
        name: "Review a PR",
        brief: "",
    },
    BuiltIn {
        id: "builtin:prototype",
        name: "Prototype",
        brief: "A prototype: show the idea working, quickly. Its effort follows its size.",
    },
];

/// The built-in preset of an id, or of a name however it is written.
fn built_in(id: &str) -> Result<&'static BuiltIn, ActError> {
    let named = js::trim(id).to_lowercase();
    (BUILT_IN.iter())
        .find(|one| one.id == id || one.name.to_lowercase() == named)
        .ok_or_else(|| ActError::not_found(KIND, id))
}

/// Says a preset was kept, changed or removed. Nothing counts them: each is the first.
fn say(writing: &Writing<'_>, id: &str, project_id: Option<&str>) -> Result<(), WriteError> {
    writing.notify(&Change {
        project_id,
        aggregate_type: AggregateType::Preset,
        aggregate_id: id,
        revision: 1,
    })?;
    Ok(())
}

/// A preset's name as it is kept: its first forty characters, and never none.
fn name_of(given: &str) -> String {
    match js::slice_to(js::trim(given), 40) {
        name if name.is_empty() => "Preset".to_owned(),
        name => name,
    }
}

/// Refuses a name another preset of the same place has.
fn free(
    writing: &Writing<'_>,
    name: &str,
    project_id: Option<&str>,
    but: Option<&str>,
) -> Result<(), ActError> {
    let taken = writing.read(|connection| {
        first(
            connection,
            "SELECT 1 FROM presets WHERE id IS NOT ?1 AND coalesce(project_id, '') = ?2 AND lower(name) = lower(?3)",
            (but, project_id.unwrap_or_default(), name),
            |_| Ok(()),
        )
        .map_err(ActError::from)
    })?;
    match taken {
        None => Ok(()),
        Some(()) => {
            let name = Some(name.to_owned());
            let why = PresetRefusedWhy::NameTaken;
            // As the TypeScript refuses one: with what it refuses of a task's changes.
            let code = Box::new(ErrorCode::PresetRefused { why, name });
            Err(ActError::Called {
                reason: "ChangeRefused",
                code,
            })
        }
    }
}

/// Tunes a built-in preset as the person's own: only what differs from it is kept, and nothing differing, it is back to
/// its default.
pub fn tune(writing: &Writing<'_>, id: &str, tuning: &PresetTuning) -> Result<(), ActError> {
    let preset = built_in(id)?;
    let said = |value: &Option<Option<String>>| {
        let value = value.as_ref()?.as_deref().map(js::trim)?;
        (!value.is_empty()).then(|| value.to_owned())
    };
    let brief = (tuning.brief.as_deref().map(js::trim)).filter(|brief| *brief != preset.brief);
    let kept = fields! {
        "lead" if said(&tuning.lead),
        "reviewer" if said(&tuning.reviewer),
        "effort" if said(&tuning.effort),
        "reviewerEffort" if said(&tuning.reviewer_effort),
        "brief" if brief,
    };
    if kept.fields().is_none_or(<[_]>::is_empty) {
        return reset(writing, preset.id);
    }
    writing.run(
        sql!(
            "INSERT INTO preset_tunings (preset_id, parts, updated_at) VALUES (?1, ?2, ?3)
      ON CONFLICT (preset_id) DO UPDATE SET parts = excluded.parts, updated_at = excluded.updated_at"
        ),
        (preset.id, kept.text(), writing.timestamp()?),
    )?;
    Ok(say(writing, preset.id, None)?)
}

/// Takes a built-in preset back to its default, the person's tuning gone.
pub fn reset(writing: &Writing<'_>, id: &str) -> Result<(), ActError> {
    let preset = built_in(id)?;
    writing.run(
        sql!("DELETE FROM preset_tunings WHERE preset_id = ?1"),
        [preset.id],
    )?;
    Ok(say(writing, preset.id, None)?)
}

/// Edits one of the person's presets: its name, its parts, and whether it is kept to the project of the task it was saved
/// from.
pub fn edit(
    writing: &Writing<'_>,
    id: &str,
    name: &str,
    parts: &PresetParts,
    project_only: Option<bool>,
) -> Result<(), ActError> {
    let kept: Option<(Option<String>, Option<String>)> = writing.read(|connection| {
        first(
            connection,
            "SELECT p.project_id, (SELECT k.project_id FROM tasks k WHERE k.id = p.from_task_id)
      FROM presets p WHERE p.id = ?1 AND p.builtin = 0",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(ActError::from)
    })?;
    let (was, from) = kept.ok_or_else(|| ActError::not_found(KIND, id))?;
    let project_id = match project_only {
        None => was.clone(),
        Some(true) => was.clone().or(from),
        Some(false) => None,
    };
    // Looked for as it is given: one left empty is named only after.
    let given = js::slice_to(js::trim(name), 40);
    free(writing, &given, project_id.as_deref(), Some(id))?;
    writing.run(
        sql!("UPDATE presets SET name = ?1, parts = ?2, project_id = ?3, updated_at = ?4 WHERE id = ?5"),
        (
            name_of(name),
            parts_json(parts).text(),
            &project_id,
            writing.timestamp()?,
            id,
        ),
    )?;
    // Kept to a project or taken from one, the log it leaves hears it too.
    say(writing, id, project_id.as_deref())?;
    if was != project_id {
        say(writing, id, was.as_deref())?;
    }
    Ok(())
}

/// What to save as a preset.
pub struct Save<'a> {
    pub name: &'a str,
    /// Its parts; without them, those of the task it is saved from.
    pub parts: Option<&'a PresetParts>,
    pub task_id: Option<&'a str>,
    /// Kept to the task's project.
    pub project_only: bool,
    /// Only as a new preset: a name another has is refused rather than replaced.
    pub as_new: bool,
}

/// Saves a preset, and answers its name.
pub fn save(writing: &Writing<'_>, save: &Save<'_>) -> Result<String, ActError> {
    let from = (save.task_id.map(|task_id| of_task(writing, task_id))).transpose()?;
    let (project_id, its_parts) = from.unzip();
    let Some(parts) = save.parts.or(its_parts.as_ref()) else {
        let why = PresetRefusedWhy::NothingKept;
        return Err(ActError::Called {
            reason: "Invalid",
            code: Box::new(ErrorCode::PresetRefused { why, name: None }),
        });
    };
    let project_id = project_id.filter(|_| save.project_only);
    let project_id = project_id.as_deref();
    let name = name_of(save.name);
    if save.as_new {
        free(writing, &name, project_id, None)?;
    }
    let made = writing.id::<kinds::Artifact>()?.to_string();
    let id = format!("pst_{}", made.split_once('_').map_or("", |(_, rest)| rest));
    let at = writing.timestamp()?;
    writing.run(
        sql!(
            "INSERT INTO presets (id, name, parts, project_id, from_task_id, created_at, updated_at)
      VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
      ON CONFLICT (coalesce(project_id, ''), lower(name)) DO UPDATE SET parts = excluded.parts, updated_at = excluded.updated_at"
        ),
        (id, &name, parts_json(parts).text(), project_id, save.task_id, at),
    )?;
    // The one there is where its name was another's, its parts now these.
    let saved: Option<String> = writing.read(|connection| {
        first(
            connection,
            "SELECT id FROM presets WHERE coalesce(project_id, '') = ?1 AND lower(name) = lower(?2)",
            (project_id.unwrap_or_default(), &name),
            |row| row.get(0),
        )
        .map_err(ActError::from)
    })?;
    if let Some(saved) = saved {
        say(writing, &saved, project_id)?;
    }
    // Kept from a task, its card, which may have offered it, says so.
    if let Some(task_id) = save.task_id {
        touch_card(writing, task_id)?;
    }
    Ok(name)
}

/// Removes one of the person's presets; a built-in one stays.
pub fn remove(writing: &Writing<'_>, id: &str) -> Result<(), ActError> {
    let kept: Option<(Option<String>, Option<String>)> = writing.read(|connection| {
        first(
            connection,
            "SELECT from_task_id, project_id FROM presets WHERE id = ?1 AND builtin = 0",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(ActError::from)
    })?;
    let Some((from, project_id)) = kept else {
        return Ok(());
    };
    writing.run(
        sql!("DELETE FROM presets WHERE id = ?1 AND builtin = 0"),
        [id],
    )?;
    say(writing, id, project_id.as_deref())?;
    // Kept from a task's offer, its card offers it again.
    if let Some(task_id) = from {
        touch_card(writing, &task_id)?;
    }
    Ok(())
}

/// The person said not to offer a task's parts as a preset: its card stops offering, and they aren't offered again.
pub fn decline(writing: &Writing<'_>, task_id: &str, actor_id: &str) -> Result<(), ActError> {
    let task: Option<(String, i64)> = writing.read(|connection| {
        first(
            connection,
            "SELECT k.project_id, p.revision FROM tasks k JOIN projects p ON p.id = k.project_id WHERE k.id = ?1",
            [task_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(ActError::from)
    })?;
    let (project_id, revision) = task.ok_or_else(|| ActError::not_found("task", task_id))?;
    writing.record(&Fact {
        project_id: Some(&project_id),
        aggregate_type: AggregateType::Project,
        aggregate_id: &project_id,
        revision,
        kind: "project.preset_declined",
        payload: fields! { "taskId" => task_id },
        actor_id,
        command_id: None,
    })?;
    touch_card(writing, task_id)
}

/// A task's project and parts, as Save as preset takes them: its newest plan's, where it sits, and its brief's first lines.
fn of_task(writing: &Writing<'_>, task_id: &str) -> Result<(String, PresetParts), ActError> {
    type Task = (String, String, Option<String>, Option<String>);
    let task: Option<Task> = writing.read(|connection| {
        first(
            connection,
            "SELECT k.project_id, k.description, k.shelf,
        (SELECT p.parameters FROM task_plans p WHERE p.task_id = k.id ORDER BY p.proposed_at DESC LIMIT 1)
      FROM tasks k WHERE k.id = ?1",
            [task_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .map_err(ActError::from)
    })?;
    let (project_id, brief, shelf, parameters) =
        task.ok_or_else(|| ActError::not_found("task", task_id))?;
    let plan = Json::parse(parameters.as_deref().unwrap_or(r#"{"steps":[]}"#))
        .map_err(|error| ReadError::unreadable(format!("the plan of {task_id}"), error))?;
    Ok((project_id, of_plan(&plan, shelf.as_deref(), &brief)))
}
