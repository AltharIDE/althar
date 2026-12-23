//! A task's team as its dialog draws it: each step's picker the composer's own, and how the work ends.

use std::rc::Rc;

use althar_contract::{AgentModels, AgentStatus, BoardTask, PlanStepKey};
use althar_kit::foundations::IconName;
use althar_kit::primitives::{
    Align, IconButton, IconButtonSize, Menu, MenuItem, MenuSeparator, MenuTone,
};
use althar_kit_coordinator::{TeamBusy, TeamDialog, TeamDialogStep};
use althar_words::words;
use gpui_kit::{App, IntoElement as _, ParentElement as _, SharedString, Window};

use super::{Busy, ChangeTeam, TeamStands};
use crate::features::project::card_view::kit_end;
use crate::shared::models::Choice;
use crate::shared::models::browser::Browsing;
use crate::shared::models::view::{OnChoice, model_choice};
use crate::shared::thread::kit::named;
use crate::state::Saved;

/// The dialog of `team`, for its task as the board reads it now, with every model behind its pickers (`browsing`). It says it is closed itself (`ChangeTeam::closed`).
pub fn team_dialog(
    team: &ChangeTeam,
    task: Option<&BoardTask>,
    agents: &[AgentStatus],
    models: &[AgentModels],
    saved: &Saved,
    browsing: &Browsing,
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
            let chosen: OnChoice = Rc::new(move |choice, _, _| chooses.choose(key, choice));
            let picker = model_choice(
                ("team-pick", if reviews { 1usize } else { 0 }),
                one.label,
                models,
                agents,
                &value,
                saved,
                chosen.clone(),
            );
            let mut picker = browsing
                .offer(picker, models, agents, &value, chosen)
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
    .settled(shown.settled.map(Into::into))
    .over(browsing.over("team-models"));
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

/// A task's team opened by its id, as it stands ([`TeamOf`]); `on_again` reads the board again, and `on_close` closes what
/// isn't the team yet.
pub fn team_not_yet(
    stands: TeamStands,
    on_again: impl Fn(&mut Window, &mut App) + 'static,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
) -> Option<TeamDialog> {
    match stands {
        TeamStands::Team(_) => None,
        TeamStands::Not { title, said } => Some(
            TeamDialog::new("change-team", title, Vec::new(), on_close).settled(Some(said.into())),
        ),
        TeamStands::Unread(why) => Some(
            TeamDialog::new("change-team", "", Vec::new(), on_close)
                .error(Some(why.into()))
                .save_text(words().app.task.team.again)
                .on_save(on_again),
        ),
    }
}

type Then = Box<dyn Fn(&mut Window, &mut App)>;

/// What a row's menu does.
pub struct RowTeam {
    pub line: Option<String>,
    pub start: Option<Then>,
    pub hold: Option<Then>,
    pub change: Then,
    /// Abandons it: the consumer asks first, since it settles the task.
    pub abandon: Option<Then>,
}

/// A row's menu, up next: who's on it, then Start where it starts now, Hold where it can be held, Change the team…, and
/// Abandon.
pub fn team_menu(id: &str, team: RowTeam) -> Menu {
    let t = &words().app.task.team;
    let trigger = IconButton::new(
        SharedString::from(format!("{id}-more")),
        IconName::More,
        t.more,
    )
    .size(IconButtonSize::Small);
    let item = |label: &'static str, icon, then: Then| {
        MenuItem::new(label)
            .icon(icon)
            .on_select(move |_, window, cx| then(window, cx))
    };
    let mut menu = Menu::new(SharedString::from(format!("{id}-team")), trigger, t.menu)
        .align(Align::End)
        .width(320.);
    if let Some(line) = team.line {
        menu = menu.note(line);
    }
    if let Some(start) = team.start {
        menu = menu.child(item(t.start, IconName::Play, start));
    }
    if let Some(hold) = team.hold {
        menu = menu.child(item(t.hold, IconName::Hold, hold));
    }
    menu = menu.child(item(t.change, IconName::Agents, team.change));
    if let Some(abandon) = team.abandon {
        menu = menu.child(MenuSeparator::new()).child(
            item(t.abandon, IconName::Close, abandon)
                .tone(MenuTone::Danger)
                .quiet(true),
        );
    }
    menu
}
