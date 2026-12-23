//! The presets, drawn with the kit's rows (`PresetsSection.tsx`), over [`PresetsModel`]: each opens under its row to be
//! tuned or edited.

use std::rc::Rc;

use althar_contract::{AgentModels, AgentStatus, Preset, PresetPartsChecked, calls};
use althar_kit::css::El;
use althar_kit::foundations::{Icon, IconName};
use althar_kit::primitives::{
    Button, ButtonSize, ButtonVariant, Field, FormRow, Problem, Segmented, SegmentedOption, Switch,
};
use althar_kit_setup::{SettingGroup, SettingList, SettingRow};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement, SharedString, Styled as _, Window, canvas,
};

use super::choices::alike;
use super::presets::{Editing, Open, Opened, PresetsModel, Tuning};
use crate::shared::models::Choice;
use crate::shared::models::browser::Browsing;
use crate::shared::models::view::{OnChoice, model_choice};
use crate::shared::words::{preset_about, preset_name};
use crate::state::Saved;

/// What the presets are drawn from.
pub struct PresetsShown<'a> {
    pub model: &'a Rc<PresetsModel>,
    pub agents: &'a [AgentStatus],
    pub models: &'a [AgentModels],
    pub saved: &'a Saved,
    /// Every model behind each picker, a step away.
    pub browsing: &'a Browsing,
}

type Picks = fn(&mut Tuning, Option<Choice>);

fn quiet(id: String, label: &'static str) -> Button {
    Button::new(SharedString::from(id), label)
        .variant(ButtonVariant::Quiet)
        .size(ButtonSize::Small)
}

impl PresetsShown<'_> {
    /// The presets under their heading; none until they are read.
    pub fn draw(&self) -> Option<AnyElement> {
        let t = &words().app.settings.presets;
        let all = self.model.shown()?;
        let opened = self.model.opened().or_else(|| self.model.kept());
        let mut list = SettingList::new();
        for preset in &all {
            let open = opened.as_ref().filter(|one| one.id == preset.id);
            list = list.rows(self.row(preset, open));
        }
        if all.iter().all(|one| one.builtin) {
            list = list.rows(SettingRow::new("presets-none", t.none, |_, _, _| {
                El::new().into_any_element()
            }));
        }
        let mut group = SettingGroup::new("presets", t.title);
        if let Some(why) = self.model.failed() {
            group = group.child(Problem::new("presets-failed", why));
        }
        Some(group.child(list).into_any_element())
    }

    fn row(&self, preset: &Preset, opened: Option<&Opened>) -> SettingRow {
        let t = &words().app.settings.presets;
        let id = |part: &str| format!("preset-{part}-{}", preset.id);
        let about = preset_about(preset);
        let note = match &preset.kept_to {
            Some(project) => t.kept_to_about(project, &about),
            None => about,
        };
        let (toggles, one) = (self.model.clone(), preset.clone());
        let label = if preset.builtin { t.tune } else { t.edit };
        let opens = quiet(id("open"), label).on_click(move |_, _, _| toggles.toggle(&one));
        let (does, of) = (self.model.clone(), preset.id.clone());
        let tuned = preset.tuned == Some(true);
        let mut row = if preset.builtin {
            let said = if tuned { t.tuned } else { t.built_in };
            let mut row = SettingRow::new(
                SharedString::from(id("row")),
                preset_name(&preset.id, &preset.name, true),
                move |_, _, _| El::new().tag("span").text(said).into_any_element(),
            )
            .beside(opens);
            if tuned && self.model.takes::<calls::ResetPreset>() {
                let resets = quiet(id("reset"), t.reset);
                row = row.beside(resets.on_click(move |_, _, _| does.resets(&of)));
            }
            row
        } else {
            let mut row = SettingRow::new(
                SharedString::from(id("row")),
                preset.name.clone(),
                move |_, _, _| opens.into_any_element(),
            );
            if self.model.takes::<calls::RemovePreset>() {
                let removes = quiet(id("remove"), t.remove);
                row = row.beside(removes.on_click(move |_, _, _| does.removes(&of)));
            }
            row
        };
        row = row.note(note).glyph(Icon::new(IconName::List).size(15.));
        match opened {
            Some(opened) => row.under(self.under(preset, opened)),
            None => row,
        }
    }

    fn under(&self, preset: &Preset, opened: &Opened) -> AnyElement {
        let t = &words().app.settings.presets;
        let form = match &opened.open {
            Open::Tune(tuning) => self.tuner(preset, tuning),
            Open::Edit(editing) => self.editor(preset, editing),
        };
        let (saves, closes) = (self.model.clone(), self.model.clone());
        // Kept: it goes with the frame after this one.
        let form = match self.model.kept().is_some() {
            true => {
                let leaves = self.model.clone();
                let drawn = move |_, window: &mut Window, _: &mut App| {
                    window.on_next_frame(move |_, _| leaves.left());
                };
                form.element(canvas(drawn, |_, (), _, _| {}).absolute().size_0())
            }
            false => form,
        };
        {
            match opened.failed.clone() {
                Some(why) => form.element(Problem::new("preset-unkept", why)),
                None => form,
            }
        }
        .child(
            El::new()
                .style("display", "flex")
                .style("gap", "4px")
                .element(
                    Button::new("preset-save", t.save)
                        .size(ButtonSize::Small)
                        .on_click(move |_, _, _| saves.save()),
                )
                .element(
                    quiet("preset-cancel".to_owned(), t.cancel)
                        .on_click(move |_, _, _| closes.close()),
                ),
        )
        .into_any_element()
    }

    /// A built-in preset's lead, reviewer, their efforts and its brief, as the person's own.
    fn tuner(&self, preset: &Preset, tuning: &Tuning) -> El {
        let t = &words().app.settings.presets;
        let mut form = El::new().element(self.pick("lead", t.lead, &tuning.lead, |tuning, to| {
            tuning.lead = to;
        }));
        if preset.parts.checked != PresetPartsChecked::None {
            let picks: Picks = |tuning, to| tuning.reviewer = to;
            form = form.element(self.pick("reviewer", t.reviewer, &tuning.reviewer, picks));
        }
        let briefs = self.model.clone();
        form.element(self.brief(&preset.id, &tuning.brief, move |to| {
            briefs.tune(|tuning| tuning.brief = to);
        }))
    }

    /// Who leads or reviews: picked for each task, or a model of theirs.
    fn pick(
        &self,
        part: &'static str,
        owner: &'static str,
        value: &Option<Choice>,
        put: Picks,
    ) -> FormRow {
        let t = &words().app.settings.presets;
        let (sets, clears) = (self.model.clone(), self.model.clone());
        let id = |what: &str| SharedString::from(format!("preset-{part}-{what}"));
        match value {
            None => {
                let first = self.agents.first().map(|agent| Choice {
                    agent_id: agent.id.clone(),
                    model: None,
                    effort: None,
                });
                let set = first.map(|first| {
                    quiet(format!("preset-{part}-set"), t.set_one).on_click(move |_, _, _| {
                        sets.tune(|tuning| put(tuning, Some(first.clone())));
                    })
                });
                let mut said = El::new()
                    .tag("span")
                    .style("display", "flex")
                    .style("align-items", "center")
                    .style("gap", "4px")
                    .child(El::new().tag("span").text(t.picked));
                if let Some(set) = set {
                    said = said.element(set);
                }
                FormRow::new(id("row"), owner, said).note(t.picked_note)
            }
            Some(choice) => {
                let on_change: OnChoice = Rc::new(move |choice, _, _| {
                    sets.tune(|tuning| put(tuning, Some(choice.clone())));
                });
                let picker = model_choice(
                    id("choice"),
                    owner,
                    self.models,
                    self.agents,
                    choice,
                    self.saved,
                    on_change.clone(),
                )
                .in_a_row(Some(t.unset.into()))
                .on_remove(move |_, _| clears.tune(|tuning| put(tuning, None)));
                let picker =
                    (self.browsing).offer(picker, self.models, self.agents, choice, on_change);
                // As wide as what it says, as a button in a page is.
                let picker = El::new().style("display", "flex").element(picker);
                FormRow::new(id("row"), owner, picker)
            }
        }
    }

    fn brief(&self, preset: &str, brief: &str, on: impl Fn(String) + 'static) -> FormRow {
        let t = &words().app.settings.presets;
        FormRow::new(
            "preset-brief-row",
            t.brief,
            Field::area(SharedString::from(format!("preset-brief-{preset}")))
                .rows(3)
                .default_value(brief.to_owned())
                .on_change(move |to, _, _| on(to.to_string())),
        )
        .note(t.brief_note)
    }

    /// One of the person's own: its name, parts and brief, and whether it is kept to the project it came from.
    fn editor(&self, preset: &Preset, editing: &Editing) -> El {
        let t = &words().app.settings.presets;
        let parts = &editing.parts;
        let names = self.model.clone();
        let choosing = |part: &'static str,
                        label: &'static str,
                        value: &str,
                        options: Vec<(&'static str, &'static str)>,
                        put: fn(&mut Editing, &str)| {
            let edits = self.model.clone();
            let options = options
                .into_iter()
                .map(|(value, label)| SegmentedOption::new(value, label))
                .collect();
            FormRow::new(
                SharedString::from(format!("preset-{part}-row")),
                label,
                Segmented::new(
                    SharedString::from(format!("preset-{part}")),
                    options,
                    Some(value.to_owned().into()),
                )
                .on_change(move |to, _, _| edits.edit(|editing| put(editing, &to))),
            )
        };
        let mut form = El::new()
            .element(FormRow::new(
                "preset-name-row",
                t.name,
                Field::new(SharedString::from(format!("preset-name-{}", preset.id)))
                    .max_length(40)
                    .default_value(editing.name.clone())
                    .on_change(move |to, _, _| names.edit(|one| one.name = to.to_string())),
            ))
            .element(choosing(
                "folder",
                t.folder,
                parts.folder.as_str(),
                vec![
                    ("copy", t.folders.copy),
                    ("worktree", t.folders.worktree),
                    ("local", t.folders.local),
                ],
                |one, to| one.parts.folder = alike(&to).unwrap_or(one.parts.folder),
            ))
            .element(choosing(
                "checked",
                t.checked,
                parts.checked.as_str(),
                vec![
                    ("before", t.checks.before),
                    ("after", t.checks.after),
                    ("none", t.checks.none),
                ],
                |one, to| one.parts.checked = alike(&to).unwrap_or(one.parts.checked),
            ))
            .element(choosing(
                "end",
                t.end,
                parts.end.as_ref().map_or("project", |end| end.as_str()),
                ENDS.map(|end| (end, end_words(end))).to_vec(),
                // As the project has it, it says none of its own.
                |one, to| one.parts.end = alike(&to),
            ))
            .element(choosing(
                "shelf",
                t.shelf,
                parts.shelf.as_str(),
                vec![("board", t.shelves.board), ("scratch", t.shelves.scratch)],
                |one, to| one.parts.shelf = alike(&to).unwrap_or(one.parts.shelf),
            ));
        let briefs = self.model.clone();
        form = form
            .element(self.brief(&preset.id, &parts.brief, move |to| {
                briefs.edit(|one| one.parts.brief = to);
            }))
            .child(
                El::new()
                    .tag("p")
                    .text(t.team(parts.lead.as_deref(), parts.reviewer.as_deref())),
            );
        if let Some(from) = &preset.from {
            let (label, keeps) = (t.only_in(from), self.model.clone());
            let only = Switch::new("preset-only", editing.only)
                .on_change(move |on, _, _| keeps.edit(|one| one.only = on));
            form = form.element(FormRow::new("preset-only-row", label, only).note(t.only_in_note));
        }
        form
    }
}

/// How a task of it ends, by the words' own keys.
const ENDS: [&str; 4] = ["project", "draft", "ready", "none"];

fn end_words(end: &str) -> &'static str {
    let t = &words().app.settings.presets.ends;
    match end {
        "draft" => t.draft,
        "ready" => t.ready,
        "none" => t.none,
        _ => t.project,
    }
}
