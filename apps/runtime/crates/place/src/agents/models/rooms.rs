//! How much room each model has where work on it would start, for the pickers (packages/runtime/src/agents/models/
//! modelRooms.ts): the account Limits would pick for it (as steering does, so the figure a picker shows is the one a step
//! goes by), and that account's tightest window as last read, a model's own window (Opus's week) counted. A model on a key,
//! or on a plan nothing reads, has none; the picker says why from the plan usage itself.

use althar_agents::registry::PaidBy;
use althar_agents::sign_in::SignInStatus;
use althar_rt_store::ActError;
use althar_wire::generated as wire;

use super::names::{is_agent_default, known_model_name};
use super::offered::takes_work;
use crate::agents::accounts::limits::{Limits, Pick, Room, named, on_plan_provider, through};
use crate::agents::accounts::usage::window_kind;

/// A model's room, on the account work on it would start on.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelRoom {
    /// The model.
    pub model: String,
    /// The room, with its agent and its account.
    pub room: Room,
    /// The account's name.
    pub account_name: String,
    /// The agent has several accounts.
    pub several: bool,
    /// Marked out of usage by the one rule steering goes by, until when: the figure is its last read, which the picker
    /// mustn't pass for room.
    pub out_until: Option<String>,
}

impl From<ModelRoom> for wire::ModelRoom {
    fn from(of: ModelRoom) -> Self {
        Self {
            agent_id: of.room.agent_id,
            account_id: of.room.account_id,
            account_name: of.account_name,
            model: of.model,
            several: of.several,
            left_percent: of.room.left_percent.into(),
            resets_at: of.room.resets_at,
            kind: window_kind(of.room.kind),
            label: of.room.label,
            out_until: of.out_until,
            extra: Default::default(),
        }
    }
}

/// The rooms of every model work can be given, in a project where one is named.
pub async fn model_rooms(
    limits: &Limits,
    project_id: Option<&str>,
) -> Result<Vec<ModelRoom>, ActError> {
    let parts = limits.parts();
    let catalog = parts.models.catalog().await?;
    let mut rooms = Vec::new();
    for agent in limits.base().agents.all() {
        // Turned off, no picker offers its models, so none has room to show.
        let offered = catalog.iter().find(|one| one.agent_id == agent.id);
        let Some(offered) = offered.filter(|one| !one.off) else {
            continue;
        };
        if !limits.is_installed(&agent).await
            || parts.sign_ins.of(&agent.id, false).await == SignInStatus::SignedOut
        {
            continue;
        }
        let several = parts.accounts.of(&agent.id).await?.len() > 1;
        for model in &offered.models {
            if is_agent_default(&model.name) || !takes_work(Some(offered), Some(&model.id)) {
                continue;
            }
            // A model's own window counts beside the plan's, by its id or its name, as Limits ranks it.
            let name = known_model_name(named(&agent), model.named());
            let called = format!("{} {name}", model.id);
            let starts = limits.pick(Pick {
                agent_id: &agent.id,
                model: Some(&called),
                project_id,
                ..Pick::default()
            });
            let Ok(starts) = starts.await else {
                continue;
            };
            let check = parts.sign_ins.account(&starts, false).await;
            // On a plan: the account's, or the plan the model's provider is (OpenCode Go).
            let plan = check.paid_by == Some(PaidBy::Plan)
                || on_plan_provider(&agent, through(&agent, &model.id));
            if check.status == SignInStatus::SignedOut || !plan {
                continue;
            }
            let Some(room) = limits.room(&starts.id, Some(&called)).await? else {
                continue;
            };
            let out = limits.out_account(&starts.id).await.unwrap_or_default();
            rooms.push(ModelRoom {
                model: model.id.clone(),
                room,
                account_name: starts.name,
                several,
                out_until: out.map(|out| out.until),
            });
        }
    }
    Ok(rooms)
}
