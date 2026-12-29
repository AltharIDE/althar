//! The person's presets, of the `settings` area (packages/runtime/src/api/settings.ts): theirs saved, edited and removed,
//! those built in tuned as their own, an offer to keep one turned away, and all of them listed.

use std::collections::HashMap;

use althar_rt_place::agents::models::preferences::agents_off;
use althar_rt_place::agents::models::presets as listed;
use althar_rt_place::agents::models::usable::usable_models;
use althar_rt_place::preset_parts::built_in;
use althar_rt_place::presets::{self, Save};
use althar_rt_store::reads::rows;
use althar_wire::generated::{
    DeclinePresetOfferPayload, EditPresetPayload, ListPresetsPayload, Preset, PresetAsBuilt,
    RemovePresetPayload, ResetPresetPayload, SavePresetPayload, SavePresetSuccess,
    TunePresetPayload,
};
use althar_wire::server::Answered;

use crate::commanded::{Commanded, act};
use crate::{Asked, read};

/// `ListPresets`: each with its lead as people know its model, where the agents offer it, and the projects it is kept to, or
/// can be, by name, for Settings to say.
pub async fn list_presets(asked: Asked<ListPresetsPayload>) -> Answered<Vec<Preset>> {
    let agents = &asked.0.agents;
    let project_id = asked.2.project_id.as_deref();
    let usable = usable_models(&agents.limits, &agents.plan_usage, project_id).await;
    let usable = usable.unwrap_or_default();
    read("ListPresets", asked, move |connection, _, payload| {
        let all = listed::presets_in(connection, payload.project_id.as_deref())?;
        let off = agents_off(connection)?;
        let models = listed::PresetModels::new(&usable, &off);
        let names = "SELECT id, name FROM projects";
        let names: Vec<(String, String)> =
            rows(connection, names, [], |row| Ok((row.get(0)?, row.get(1)?)))?;
        let names: HashMap<String, String> = names.into_iter().collect();
        let named = |id: &Option<String>| names.get(id.as_ref()?).cloned();
        let one = |one: listed::Preset| {
            let built = built_in()
                .into_iter()
                .find(|built| one.tuned && built.id == one.id);
            let (lead_name, reviewer_name) = listed::preset_names(&one.parts, &models);
            Preset {
                about: listed::describe(&one.parts, &models),
                as_built: built.map(|built| PresetAsBuilt {
                    about: listed::describe(&built.parts, &models),
                    parts: built.parts,
                    extra: Default::default(),
                }),
                kept_to: named(&one.project_id),
                from: named(&one.from_project_id),
                lead_name,
                reviewer_name,
                tuned: one.tuned.then_some(true),
                id: one.id,
                name: one.name,
                parts: one.parts,
                builtin: one.builtin,
                project_id: one.project_id,
                extra: Default::default(),
            }
        };
        Ok(all.into_iter().map(one).collect())
    })
    .await
}

/// `EditPreset`.
pub async fn edit_preset(asked: Commanded<EditPresetPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        presets::edit(
            writing,
            &given.id,
            &given.name,
            &given.parts,
            given.project_only,
        )
    })
    .await
}

/// `SavePreset`.
pub async fn save_preset(asked: Commanded<SavePresetPayload>) -> Answered<SavePresetSuccess> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        let save = Save {
            name: &given.name,
            parts: given.parts.as_ref(),
            task_id: given.task_id.as_deref(),
            project_only: given.project_only == Some(true),
            as_new: given.as_new == Some(true),
        };
        Ok(SavePresetSuccess {
            name: presets::save(writing, &save)?,
            extra: Default::default(),
        })
    })
    .await
}

/// `TunePreset`.
pub async fn tune_preset(asked: Commanded<TunePresetPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        presets::tune(writing, &asked.payload.id, &asked.payload.tuning)
    })
    .await
}

/// `ResetPreset`.
pub async fn reset_preset(asked: Commanded<ResetPresetPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        presets::reset(writing, &asked.payload.id)
    })
    .await
}

/// `RemovePreset`.
pub async fn remove_preset(asked: Commanded<RemovePresetPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        presets::remove(writing, &asked.payload.id)
    })
    .await
}

/// `DeclinePresetOffer`.
pub async fn decline_preset_offer(asked: Commanded<DeclinePresetOfferPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let actor_id = &asked.caller.identity.actor_id;
        presets::decline(writing, &asked.payload.task_id, actor_id)
    })
    .await
}
