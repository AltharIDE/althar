//! Presets as they are read (packages/runtime/src/agents/models/presets.ts; `crate::presets` writes them): the ones built
//! in, each with the person's tuning, and the person's own; what one holds, in words; the models one's plan takes
//! (`choice`), the plan it makes of another (`plan`), and the offer to keep a task's parts as one (`offer`).

pub mod choice;
pub mod offer;
pub mod plan;

use althar_rt_store::ReadError;
use althar_rt_store::device::this_device;
use althar_rt_store::reads::rows;
use althar_wire::generated::{
    PresetParts, PresetPartsChecked, PresetPartsFolder, PresetTuning, TaskEnd,
};
use rusqlite::Connection;

use super::names::tail_of;
use crate::preset_parts::built_in;
use choice::ModelPick;
pub use choice::PresetModels;

/// A preset the person has.
#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    /// Its id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// What it holds.
    pub parts: PresetParts,
    /// Althar's.
    pub builtin: bool,
    /// The project it is kept to; none for every project.
    pub project_id: Option<String>,
    /// The project of the task it was saved from, where it was: the one it can be kept to.
    pub from_project_id: Option<String>,
    /// A built-in one the person tuned: its lead, reviewer, efforts or brief are theirs, until they reset it.
    pub tuned: bool,
}

/// A preset's parts with a tuning over them.
fn tuned_with(mut parts: PresetParts, tuning: PresetTuning) -> PresetParts {
    if let Some(Some(lead)) = tuning.lead {
        parts.lead = Some(lead);
    }
    if let Some(Some(reviewer)) = tuning.reviewer {
        parts.reviewer = Some(reviewer);
    }
    if let Some(Some(effort)) = tuning.effort {
        parts.effort = Some(Some(effort));
    }
    if let Some(Some(effort)) = tuning.reviewer_effort {
        parts.reviewer_effort = Some(Some(effort));
    }
    if let Some(brief) = tuning.brief {
        parts.brief = brief;
    }
    parts
}

/// The built-in presets, each with the person's tuning where they set one.
pub fn built_in_presets(connection: &Connection) -> Result<Vec<Preset>, ReadError> {
    let kept = "SELECT preset_id, parts FROM preset_tunings";
    let kept: Vec<(String, String)> =
        rows(connection, kept, [], |row| Ok((row.get(0)?, row.get(1)?)))?;
    let tuning = |id: &str| {
        let (_, parts) = kept.iter().find(|(preset, _)| preset == id)?;
        serde_json::from_str::<PresetTuning>(parts).ok()
    };
    let presets = built_in().into_iter().map(|one| {
        let tuning = tuning(one.id);
        Preset {
            id: one.id.to_owned(),
            name: one.name.to_owned(),
            tuned: tuning.is_some(),
            parts: match tuning {
                Some(tuning) => tuned_with(one.parts, tuning),
                None => one.parts,
            },
            builtin: true,
            project_id: None,
            from_project_id: None,
        }
    });
    Ok(presets.collect())
}

/// The presets the person has in a project: the built-in ones, then their own, those kept to the project included. With no
/// project, as Settings lists them, every one of theirs, wherever it is kept.
pub fn presets_in(
    connection: &Connection,
    project_id: Option<&str>,
) -> Result<Vec<Preset>, ReadError> {
    let mut presets = built_in_presets(connection)?;
    let own = rows(
        connection,
        "SELECT p.id, p.name, p.parts, p.project_id, (SELECT k.project_id FROM tasks k WHERE k.id = p.from_task_id)
         FROM presets p
         WHERE p.builtin = 0 AND (?1 IS NULL OR p.project_id IS NULL OR p.project_id = ?1)
         ORDER BY p.created_at, p.rowid",
        [project_id],
        |row| {
            let parts: String = row.get(2)?;
            let project_id: Option<String> = row.get(3)?;
            let from: Option<String> = row.get(4)?;
            Ok(serde_json::from_str(&parts).ok().map(|parts| (parts, project_id, from)).zip(Some((
                row.get(0)?,
                row.get(1)?,
            ))))
        },
    )?;
    presets.extend(
        own.into_iter()
            .flatten()
            .map(|((parts, project_id, from), (id, name))| Preset {
                id,
                name,
                parts,
                builtin: false,
                from_project_id: from.or_else(|| project_id.clone()),
                project_id,
                tuned: false,
            }),
    );
    Ok(presets)
}

/// A preset's `agent/model` as a step names its agent and model: `default`, the agent's own.
pub fn pick_of(named: &str) -> ModelPick {
    let (agent_id, model) = named.split_once('/').unwrap_or((named, ""));
    let model = Some(model).filter(|model| !model.is_empty() && *model != "default");
    ModelPick {
        agent_id: agent_id.to_owned(),
        model: model.map(str::to_owned),
    }
}

/// A preset's `agent/model` in words: the model as people know it, else its id, else, on the agent's own model, the agent.
fn who_of(named: &str, models: &PresetModels<'_>) -> String {
    let pick = pick_of(named);
    let known = models.name_of(&pick).map(str::to_owned);
    known.unwrap_or_else(|| match &pick.model {
        None => format!("{}’s own model", pick.agent_id),
        Some(model) => tail_of(model).to_owned(),
    })
}

/// The model a preset's lead is on, as people know it, and its reviewer's, where its parts name them.
pub fn preset_names(
    parts: &PresetParts,
    models: &PresetModels<'_>,
) -> (Option<String>, Option<String>) {
    let named = |named: &Option<String>| named.as_deref().map(|named| who_of(named, models));
    let checked = parts.checked != PresetPartsChecked::None;
    let reviewer = checked.then(|| named(&parts.reviewer)).flatten();
    (named(&parts.lead), reviewer)
}

/// What a preset holds, in words: where it works, how it's checked, how it ends, and who leads, its model as people know it
/// where `models` knows it (Claude Opus 5.5), else as its id.
pub fn describe(parts: &PresetParts, models: &PresetModels<'_>) -> String {
    let effort = |effort: &Option<Option<String>>| {
        let effort = effort.as_ref().and_then(Option::as_ref);
        effort.map(|effort| format!("at {effort} effort"))
    };
    let mut said = vec![
        match parts.folder {
            PresetPartsFolder::Copy => "a copy",
            PresetPartsFolder::Local => "Local",
            _ => "a worktree",
        }
        .to_owned(),
        match parts.checked {
            PresetPartsChecked::None => "no review",
            PresetPartsChecked::After => "reviewed after it merges",
            _ => "reviewed before it ships",
        }
        .to_owned(),
        match &parts.end {
            None => "ends as the project says".to_owned(),
            Some(TaskEnd::None) => "ends here".to_owned(),
            Some(TaskEnd::Here) => format!("kept on {}, nothing pushed", this_device()),
            Some(TaskEnd::Ready) => "a pull request ready for review".to_owned(),
            Some(_) => "a draft pull request".to_owned(),
        },
    ];
    let (lead, reviewer) = preset_names(parts, models);
    let own = effort(&parts.effort);
    said.push(match lead {
        None => {
            let effort = own.map(|effort| format!(", {effort}")).unwrap_or_default();
            format!("the coordinator picks its lead{effort}")
        }
        Some(lead) => {
            let effort = own.map(|effort| format!(" {effort}")).unwrap_or_default();
            format!("led by {lead}{effort}")
        }
    });
    if let Some(reviewer) = reviewer {
        let effort = effort(&parts.reviewer_effort);
        let effort = effort
            .map(|effort| format!(" {effort}"))
            .unwrap_or_default();
        said.push(format!("reviewed by {reviewer}{effort}"));
    }
    said.join(", ")
}
