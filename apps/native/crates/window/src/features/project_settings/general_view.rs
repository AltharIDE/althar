//! What a project is, and where it lives (the renderer's `GeneralSection.tsx`). At its head, the project shown back to
//! itself: its mark and name, the name changed in place, half a year of its merged work in its colour, and its inks as a
//! strip to turn, each change kept at once. Until its merged work is read, or where it couldn't be, its days are drawn
//! empty and nothing is counted. Under it, the computer that keeps it, and where its tasks' folders go.

use std::rc::Rc;

use althar_kit::css::{El, Module, el};
use althar_kit::foundations::{Icon, IconName};
use althar_kit::primitives::{Button, ButtonSize, ButtonVariant, HeadingLevel};
use althar_kit_setup::project_pulse::{ProjectPulse, ProjectPulseProps, pulse::PulseDay};
use althar_kit_setup::{Said, SettingGroup, SettingList, SettingRow};
use althar_words::words;
use gpui_kit::{AnyElement, App, IntoElement as _, ParentElement as _, Window};

use super::model::ProjectSettingsModel;
use crate::features::new_project::view::{contract_ink, kit_ink};
use crate::shared::words::short_folder;

static STYLES: Module = Module::new("renderer/features/projectSettings/GeneralSection.module.css");

/// The section; `home` is the computer it is kept on, as the person knows it: This Mac, or a workspace's name.
pub fn general(
    model: &Rc<ProjectSettingsModel>,
    home: &str,
    on_computers: impl Fn(&mut Window, &mut App) + 'static,
) -> Vec<AnyElement> {
    let t = &words().app.settings.general;
    let pulse = model.pulse();
    let (renaming, inking) = (model.clone(), model.clone());
    let head = ProjectPulse::new(
        "project-pulse",
        ProjectPulseProps {
            name: model.name().unwrap_or_default().into(),
            seed: model.project_id().to_owned().into(),
            ink: kit_ink(model.ink().unwrap_or(althar_contract::ProjectInk::Clay)),
            // Another project's ink says whose it is, and can still be chosen.
            taken: model
                .taken()
                .into_iter()
                .map(|(ink, project)| (kit_ink(ink), project.into()))
                .collect(),
            days: pulse.as_ref().map(|pulse| {
                pulse
                    .days
                    .iter()
                    .map(|one| PulseDay {
                        day: one.day.clone(),
                        merged: u32::try_from(one.merged).unwrap_or_default(),
                    })
                    .collect()
            }),
            since: pulse.and_then(|pulse| pulse.since.parse().ok()),
            error: model.failed().map(Into::into),
            unsent: model.name_unsent().map(Into::into),
            ..ProjectPulseProps::default()
        },
    )
    .on_rename(move |name, _, _| renaming.rename(name))
    .on_ink(move |ink, _, _| inking.set_ink(contract_ink(ink)));
    let computer = el(&STYLES, "computer")
        .tag("span")
        .glyph(Icon::new(IconName::Computer).size(13.))
        .text(home.to_owned());
    let folders: Said = match model.project().and_then(|project| project.worktrees) {
        None => t.no_folders.into(),
        Some(folders) => el(&STYLES, "path")
            .tag("code")
            .text(short_folder(&folders))
            .into(),
    };
    let rows = SettingList::new()
        .rows(
            SettingRow::new("kept-on", t.kept_on, move |_, _, _| {
                Button::new("computers", t.computers)
                    .variant(ButtonVariant::Quiet)
                    .size(ButtonSize::Small)
                    .on_click(move |_, window, cx| on_computers(window, cx))
                    .into_any_element()
            })
            .note(computer)
            .more(t.kept_on_more),
        )
        .rows(
            SettingRow::new("folders", t.folders, |_, _, _| El::new().into_any_element())
                .note(folders)
                .more(t.folders_more),
        );
    vec![
        head.into_any_element(),
        SettingGroup::new("lives", t.lives)
            .heading_level(HeadingLevel::H3)
            .child(rows)
            .into_any_element(),
    ]
}
