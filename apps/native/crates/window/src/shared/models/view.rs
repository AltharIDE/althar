//! The model picker as every screen draws it (the renderer's `shared/models/ModelChoice.tsx`): the kit's `ModelPick` on
//! the models the workspace's agents offer, the person's pins first, each effort by its name.

use std::rc::Rc;

use althar_contract::{AgentModels, AgentStatus, ProjectWorker};
use althar_kit_composer::model_pick::{ModelPick, ModelPickProps};
use gpui_kit::{App, ElementId, SharedString, Window};

use super::Choice;
use super::catalog::{
    Catalog, Keeping, ModelPrefs, catalog_of, default_effort_of, default_pins, effort_id,
    effort_name, info_of, offers_effort, on_worker,
};
use super::choice::choice_of;
use crate::shared::thread::kit;
use crate::state::Saved;

/// Hears what is picked.
pub type OnChoice = Rc<dyn Fn(Choice, &mut Window, &mut App)>;

/// The choice a model picked is: at the person's default effort for it, or the one in use where the same agent keeps it
/// and the model offers it.
fn picked(catalog: &Catalog, value: &Choice, key: &str) -> Choice {
    let (agent_id, model) = choice_of(key);
    let kept = value
        .effort
        .clone()
        .filter(|effort| agent_id == value.agent_id && offers_effort(catalog, key, Some(effort)));
    Choice {
        effort: catalog.defaults.get(key).cloned().or(kept),
        agent_id,
        model,
    }
}

/// The choice a model picked from the whole list is, by its key, in place of `value`.
pub fn choice_picked(
    known: &[AgentModels],
    agents: &[AgentStatus],
    value: &Choice,
    key: &str,
) -> Choice {
    picked(&catalog_of(known, agents, Keeping::default()), value, key)
}

/// The picker of who leads on a worker: only the agents and models it offers there. None of whose models the person
/// pinned, what it offers is the list: a worker has few.
#[allow(clippy::too_many_arguments, reason = "the picker's, and the worker")]
pub fn worker_choice(
    id: impl Into<ElementId>,
    owner: &str,
    known: &[AgentModels],
    agents: &[AgentStatus],
    worker: Option<&ProjectWorker>,
    value: &Choice,
    saved: &Saved,
    on_change: OnChoice,
) -> ModelPick {
    let Some(worker) = worker else {
        return model_choice(id, owner, known, agents, value, saved, on_change);
    };
    let (known, agents) = on_worker(known, agents, worker);
    choice_among(id, owner, (&known, &agents, true), value, saved, on_change)
}

/// The picker of who leads: `value` as it stands, among what `agents` offer.
pub fn model_choice(
    id: impl Into<ElementId>,
    owner: &str,
    known: &[AgentModels],
    agents: &[AgentStatus],
    value: &Choice,
    saved: &Saved,
    on_change: OnChoice,
) -> ModelPick {
    choice_among(id, owner, (known, agents, false), value, saved, on_change)
}

/// The key of the model `value` stands for: its agent's own default where it names none and that is known.
pub fn current_key(known: &[AgentModels], agents: &[AgentStatus], value: &Choice) -> String {
    let keeping = Keeping {
        apart: true,
        ..Keeping::default()
    };
    let catalog = catalog_of(known, agents, keeping);
    info_of(&catalog, &value.agent_id, value.model.as_deref()).id
}

/// `few`: with none of them pinned, all are listed.
fn choice_among(
    id: impl Into<ElementId>,
    owner: &str,
    (known, agents, few): (&[AgentModels], &[AgentStatus], bool),
    value: &Choice,
    saved: &Saved,
    on_change: OnChoice,
) -> ModelPick {
    let catalog = Rc::new(catalog_of(
        known,
        agents,
        Keeping {
            apart: true,
            ..Keeping::default()
        },
    ));
    let current = info_of(&catalog, &value.agent_id, value.model.as_deref());
    let pins = ModelPrefs::read(saved)
        .pins
        .unwrap_or_else(|| default_pins(&catalog));
    let mut pinned: Vec<_> = pins
        .iter()
        .filter_map(|key| catalog.models.iter().find(|info| info.id == *key))
        .map(kit::model)
        .collect();
    if few && pinned.is_empty() {
        pinned = catalog.models.iter().map(kit::model).collect();
    }
    let default_effort = default_effort_of(&catalog, &current);
    let effort = effort_name(&catalog, &current.id, value.effort.as_deref())
        .or_else(|| default_effort.clone());
    let props = ModelPickProps {
        model: kit::model(&current),
        pinned,
        effort: effort.map(Into::into),
        default_effort: default_effort.map(Into::into),
        count: Some(catalog.models.len() as f64),
        owner: owner.to_owned().into(),
        ..ModelPickProps::default()
    };
    let (choosing, choice, choose) = (catalog.clone(), value.clone(), on_change.clone());
    let (value, key) = (value.clone(), current.id.clone());
    ModelPick::new(id, props)
        .on_change(move |key: SharedString, window, cx| {
            choose(picked(&choosing, &choice, &key), window, cx)
        })
        .on_effort(move |name: SharedString, window, cx| {
            let effort = effort_id(&catalog, &key, &name);
            on_change(value.with_effort(Some(&effort)), window, cx)
        })
}
