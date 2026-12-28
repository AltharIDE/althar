//! The person's presets, of the `settings` area (packages/runtime/src/api/settings.ts): theirs saved, edited and removed,
//! those built in tuned as their own, and an offer to keep one turned away.

use althar_rt_place::presets::{self, Save};
use althar_wire::generated::{
    DeclinePresetOfferPayload, EditPresetPayload, RemovePresetPayload, ResetPresetPayload,
    SavePresetPayload, SavePresetSuccess, TunePresetPayload,
};
use althar_wire::server::Answered;

use crate::commanded::{Commanded, act};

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
