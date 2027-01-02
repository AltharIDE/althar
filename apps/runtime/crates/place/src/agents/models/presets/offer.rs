//! The offer to keep a task's parts as a preset, on its card in the coordinator's thread, as its plan starts. Only plans the
//! person set up themselves count: one the coordinator or a lead proposed counts not, however the person changed it, since
//! changing it teaches the coordinator rather than sets something up. It needs a few alike, with the same lead, among their
//! last, and no preset of theirs or built in with those parts; where a built-in one is a step away, it names that one
//! instead of a new one. Each set of parts is offered once.

use althar_domain::AggregateType;
use althar_record::json::Json;
use althar_record::{Fact, Writing, fields};
use althar_rt_store::ActError;
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::{first, rows};
use althar_wire::generated::{PresetParts, PresetPartsChecked, PresetPartsFolder, TaskEnd};

use super::{Preset, presets_in};
use crate::preset_parts::{alike, of_plan, parts_json};

/// How many plans of the person's own, among their last few, must be alike before a preset is offered for them.
const OFFER_AFTER: usize = 3;
/// Those last few.
const OFFER_WITHIN: i64 = 6;

/// A name for parts in plain words: how they differ from Change, the plain task, two things at most.
pub fn plain_name(parts: &PresetParts) -> String {
    let said = [
        match parts.folder {
            PresetPartsFolder::Local => Some("Local"),
            PresetPartsFolder::Copy => Some("In a copy"),
            _ => None,
        },
        match parts.checked {
            PresetPartsChecked::None => Some("no review"),
            PresetPartsChecked::After => Some("reviewed after merge"),
            _ => None,
        },
        match parts.end {
            Some(TaskEnd::Ready) => Some("ready PR"),
            Some(TaskEnd::None) => Some("no PR"),
            Some(TaskEnd::Here) => Some("not pushed"),
            _ => None,
        },
    ];
    let said: Vec<_> = said.into_iter().flatten().take(2).collect();
    let name = said.join(", ");
    match name.get(..1) {
        None => "My change".to_owned(),
        Some(first) => format!("{}{}", first.to_ascii_uppercase(), &name[1..]),
    }
}

/// How parts differ from a built-in preset, in words, where only how it's checked or how it ends does; none otherwise.
fn nearly(preset: &PresetParts, parts: &PresetParts) -> Option<&'static str> {
    let leads = preset.lead.as_ref().zip(parts.lead.as_ref());
    if preset.folder != parts.folder
        || preset.shelf != parts.shelf
        || preset.reviews.unwrap_or(false) != parts.reviews.unwrap_or(false)
        || leads.is_some_and(|(theirs, own)| theirs != own)
    {
        return None;
    }
    let checked = (preset.checked != parts.checked).then_some(match parts.checked {
        PresetPartsChecked::None if preset.checked == PresetPartsChecked::After => {
            "without its review after merge"
        }
        PresetPartsChecked::None => "without its review before it ships",
        PresetPartsChecked::After => "reviewed after merge",
        _ => "reviewed before it ships",
    });
    // An ending left to the project's setting differs from none.
    let ends = preset.end.as_ref().zip(parts.end.as_ref());
    let ends = ends
        .filter(|(theirs, own)| theirs != own)
        .map(|(_, own)| match own {
            TaskEnd::None => "ending on its branch",
            TaskEnd::Here => "ending with nothing pushed",
            TaskEnd::Ready => "ending in a pull request ready for review",
            _ => "ending in a draft pull request",
        });
    match (checked, ends) {
        (Some(one), None) | (None, Some(one)) => Some(one),
        _ => None,
    }
}

/// A task whose plan starts, to offer its parts.
#[derive(Clone, Copy, Debug)]
pub struct Starts<'a> {
    /// Its project.
    pub project_id: &'a str,
    /// The task.
    pub task_id: &'a str,
    /// The person, whose own plans count.
    pub person_id: &'a str,
    /// Whose word starts it.
    pub actor_id: &'a str,
}

/// Offers to keep a task's parts as a preset, where they are the person's habit and nothing they have holds them.
pub fn offer_preset(writing: &Writing<'_>, starts: Starts<'_>) -> Result<(), ActError> {
    let project_id = starts.project_id;
    let (own, presets, revision) = writing.read(|connection| -> Result<_, ActError> {
        let own: Vec<(String, String, Option<String>)> = rows(
            connection,
            "SELECT p.task_id, p.parameters, k.shelf FROM task_plans p JOIN tasks k ON k.id = p.task_id
             WHERE p.project_id = ?1 AND p.state = 'accepted'
               AND EXISTS (SELECT 1 FROM record_events e WHERE e.aggregate_type = 'task_plan' AND e.aggregate_id = p.id
                 AND e.type = 'task_plan.proposed' AND e.actor_id = ?2)
             ORDER BY p.proposed_at DESC, p.rowid DESC LIMIT ?3",
            (project_id, starts.person_id, OFFER_WITHIN),
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        let revision = "SELECT revision FROM projects WHERE id = ?1";
        let revision = first(connection, revision, [project_id], |row| row.get::<_, i64>(0))?;
        Ok((own, presets_in(connection, Some(project_id))?, revision))
    })?;
    // The plan that starts is the person's own, the newest of them.
    if own.first().is_none_or(|(task, ..)| task != starts.task_id) {
        return Ok(());
    }
    let parts_of = |(_, plan, shelf): &(String, String, Option<String>)| {
        of_plan(
            &Json::parse(plan).unwrap_or(Json::Null),
            shelf.as_deref(),
            "",
        )
    };
    let all: Vec<_> = own.iter().map(parts_of).collect();
    let Some((parts, earlier)) = all.split_first().filter(|(parts, _)| parts.lead.is_some()) else {
        return Ok(());
    };
    let same = |one: &&PresetParts| alike(one, parts) && one.lead == parts.lead;
    if 1 + earlier.iter().filter(same).count() < OFFER_AFTER {
        return Ok(());
    }
    let has =
        |one: &Preset| alike(&one.parts, parts) && (one.builtin || one.parts.lead == parts.lead);
    if presets.iter().any(has) {
        return Ok(());
    }
    let signature = parts_json(parts).text();
    let offered = writing.read(|connection| {
        first(
            connection,
            "SELECT 1 FROM record_events WHERE aggregate_type = 'project' AND aggregate_id = ?1
               AND type = 'project.preset_offered' AND json_extract(payload, '$.signature') = ?2 LIMIT 1",
            (project_id, &signature),
            |_| Ok(()),
        )
        .map_err(ActError::from)
    })?;
    if offered.is_some() {
        return Ok(());
    }
    // One step from a built-in preset; one the person tuned with the same lead fits closer, then one checked the same way.
    let mut built: Vec<_> = presets.iter().filter(|one| one.builtin).collect();
    built.sort_by_key(|one| {
        (
            one.parts.lead != parts.lead,
            one.parts.checked != parts.checked,
        )
    });
    let near = built
        .into_iter()
        .find_map(|one| Some((&one.name, nearly(&one.parts, parts)?)));
    writing.record(&Fact {
        project_id: Some(project_id),
        aggregate_type: AggregateType::Project,
        aggregate_id: project_id,
        revision: revision.unwrap_or(1),
        kind: "project.preset_offered",
        payload: fields! {
            "signature" => signature,
            "name" => plain_name(parts),
            "taskId" => starts.task_id,
            "preset" if near.map(|(preset, _)| preset.as_str()),
            "differs" if near.map(|(_, differs)| differs),
        },
        actor_id: starts.actor_id,
        command_id: None,
    })?;
    touch_card(writing, starts.task_id)?;
    Ok(())
}
