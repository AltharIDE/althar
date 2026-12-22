//! A task's team as its dialog draws it: each step's picker the composer's own, and how the work ends.

use std::rc::Rc;

use althar_contract::{AgentModels, AgentStatus, BoardTask, PlanStepKey};
use althar_kit_coordinator::{TeamBusy, TeamDialog, TeamDialogStep};
use gpui_kit::{App, IntoElement as _, Window};

use super::{Busy, ChangeTeam};
use crate::features::project::card_view::kit_end;
use crate::shared::models::Choice;
use crate::shared::models::view::model_choice;
use crate::shared::thread::kit::named;
use crate::state::Saved;

/// The dialog of `team`, for its task as the board reads it now. It says it is closed itself (`ChangeTeam::closed`).
pub fn team_dialog(
    team: &ChangeTeam,
    task: Option<&BoardTask>,
    agents: &[AgentStatus],
    models: &[AgentModels],
    saved: &Saved,
) -> TeamDialog {
    let shown = team.shown(task, agents);
    let steps = shown
        .steps
        .into_iter()
        .map(|one| {
            let (key, step) = (one.step.key, one.step);
            let value = Choice {
                agent_id: step.agent_id,
                model: step.model,
                effort: step.effort.flatten(),
            };
            let (chooses, removes, adds) = (team.clone(), team.clone(), team.clone());
            let reviews = key == PlanStepKey::Review;
            let mut picker = model_choice(
                ("team-pick", if reviews { 1usize } else { 0 }),
                one.label,
                models,
                agents,
                &value,
                saved,
                Rc::new(move |choice, _, _| chooses.choose(key, choice)),
            )
            .in_a_row(None);
            if reviews {
                picker = picker.on_remove(move |_, _| removes.skip(true));
            }
            TeamDialogStep {
                id: key.as_str().to_owned().into(),
                label: one.label.into(),
                picker: Some(picker.into_any_element()),
                why: one.why.map(Into::into),
                skipped: step.skipped,
                on_add: reviews.then(|| {
                    Rc::new(move |_: &mut Window, _: &mut App| adds.skip(false))
                        as Rc<dyn Fn(&mut Window, &mut App)>
                }),
                locked: None,
            }
        })
        .collect();
    let closes = team.clone();
    let mut dialog = TeamDialog::new("change-team", shown.title, steps, move |_, _| {
        closes.close()
    })
    .busy(shown.busy.map(|busy| match busy {
        Busy::Save => TeamBusy::Save,
        Busy::Start => TeamBusy::Start,
    }))
    .error(shown.error.map(Into::into))
    .settled(shown.settled.map(Into::into));
    if let Some(end) = shown.end {
        let ends = team.clone();
        dialog = dialog.end(kit_end(end), move |end, _, _| {
            if let Some(end) = named(end.as_str()) {
                ends.end(end);
            }
        });
    }
    let saves = |start: bool| {
        let (team, task, agents) = (team.clone(), task.cloned(), agents.to_vec());
        move |_: &mut Window, _: &mut App| team.save(start, task.as_ref(), &agents)
    };
    if shown.saves {
        dialog = dialog.on_save(saves(false));
    }
    if shown.starts {
        dialog = dialog.on_start(saves(true));
    }
    dialog
}
