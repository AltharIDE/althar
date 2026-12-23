//! The person's own instructions, drawn (the renderer's `shared/instructions/InstructionsSection.tsx`): as Settings shows
//! those for every project and a project's settings show its own. In a project's, those for every project stand under
//! its own, to read, as the agents are given them first.
//!
//! The model is the page's ([`InstructionsModel`]), so what the person writes stays as they look at another section;
//! this draws it on the kit's own parts.

use std::rc::Rc;

use althar_client::Workspace;
use althar_kit::css::El;
use althar_kit::primitives::{HeadingLevel, LinkButton};
use althar_kit_setup::{Instructions, InstructionsShown, SettingGroup};
use althar_words::words;
use gpui_kit::{App, Context, IntoElement, ParentElement, Render, Task, Window};

use super::model::{INSTRUCTIONS_LENGTH, InstructionsModel};
use crate::shared::window::pending_view::part_pending;
use crate::views::live::scope;

/// Goes to Settings.
type Goes = Rc<dyn Fn(&mut Window, &mut App)>;

/// The section, on its model.
pub struct InstructionsSection {
    model: InstructionsModel,
    /// A project's own: those for every project stand under them, to read.
    project: bool,
    /// Settings, where those for every project are changed.
    on_everywhere: Option<Goes>,
    _telling: Task<()>,
}

impl InstructionsSection {
    pub fn new(
        workspace: Rc<Workspace>,
        project_id: Option<String>,
        cx: &mut Context<InstructionsSection>,
    ) -> InstructionsSection {
        let (scope, telling) = scope(&workspace, cx);
        let project = project_id.is_some();
        let model = InstructionsModel::new(workspace, project_id, &scope, true);
        InstructionsSection {
            model,
            project,
            on_everywhere: None,
            _telling: telling,
        }
    }

    /// The way to Settings, where those for every project are changed.
    pub fn on_everywhere(
        mut self,
        on: impl Fn(&mut Window, &mut App) + 'static,
    ) -> InstructionsSection {
        self.on_everywhere = Some(Rc::new(on));
        self
    }

    pub fn model(&self) -> &InstructionsModel {
        &self.model
    }

    pub fn set_shown(&self, shown: bool) {
        self.model.set_shown(shown);
    }
}

impl Render for InstructionsSection {
    fn render(
        &mut self,
        _: &mut Window,
        cx: &mut Context<InstructionsSection>,
    ) -> impl IntoElement {
        let said = &words().app.conversation.instructions_section;
        // The parts of a section, as far apart as the page sets them.
        let parts = El::new().style("display", "grid").style("gap", "30px");
        if self.model.kept().is_none() {
            let reading = words().app.shared.pending.page;
            return parts.child(part_pending("instructions-reading", reading));
        }
        let (title, note, level) = if self.project {
            (said.project.title, said.project.note, HeadingLevel::H3)
        } else {
            (
                said.everywhere.title,
                said.everywhere.note,
                HeadingLevel::H2,
            )
        };
        let does = |does: fn(&InstructionsModel)| {
            let me = cx.entity().downgrade();
            move |_: &mut Window, cx: &mut App| {
                let _ = me.update(cx, |this, _| does(&this.model));
            }
        };
        let typed = cx.entity().downgrade();
        let mut field = Instructions::new("instructions", self.model.value(), INSTRUCTIONS_LENGTH)
            .changed(self.model.changed())
            .on_change(move |text, _, cx| {
                let _ = typed.update(cx, |this, _| this.model.write(&text));
            })
            .on_save(does(InstructionsModel::save))
            .on_cancel(does(InstructionsModel::cancel));
        if let Some(why) = self.model.failed() {
            field = field.error(why);
        }
        let own = parts.element(
            SettingGroup::new("instructions-own", title)
                .note(note)
                .heading_level(level)
                .child(field),
        );
        let everywhere = self
            .model
            .everywhere()
            .filter(|everywhere| self.project && !everywhere.is_empty());
        let Some(everywhere) = everywhere else {
            return own;
        };
        let mut group = SettingGroup::new("instructions-everywhere", said.others.title)
            .note(said.others.note)
            .heading_level(level)
            .child(InstructionsShown::new("instructions-shown", everywhere));
        if let Some(on) = self.on_everywhere.clone() {
            group = group.action(
                LinkButton::new("instructions-edit", said.others.edit)
                    .on_click(move |_, window, cx| on(window, cx)),
            );
        }
        own.element(group)
    }
}
