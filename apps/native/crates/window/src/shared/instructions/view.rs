//! The person's own instructions, drawn (the renderer's `shared/instructions/InstructionsSection.tsx`): as Settings shows
//! those for every project and a project's settings show its own. In a project's, those for every project stand under
//! its own, to read, as the agents are given them first.
//!
//! The model is the page's ([`InstructionsModel`]), so what the person writes stays as they look at another section;
//! this draws it on the kit's field and buttons.

use std::rc::Rc;

use althar_client::Workspace;
use althar_kit::primitives::{Button, ButtonVariant, Field};
use althar_words::words;
use gpui_kit::{
    AnyElement, Context, FontWeight, IntoElement, ParentElement, Render, SharedString, Styled,
    Task, Window, div, px,
};

use super::model::{INSTRUCTIONS_LENGTH, InstructionsModel};
use crate::views::live::scope;
use crate::views::style::{self, GAP, colour, theme};

/// The section, on its model.
pub struct InstructionsSection {
    model: InstructionsModel,
    /// A project's own: those for every project stand under them, to read.
    project: bool,
    /// What the field was last given, and how many times the model gave it anew (a save, a cancel): the kit's field
    /// keeps what is typed, so a value the model puts back is a field made anew.
    given: String,
    generation: u64,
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
            given: model.value(),
            model,
            project,
            generation: 0,
            _telling: telling,
        }
    }

    pub fn model(&self) -> &InstructionsModel {
        &self.model
    }

    pub fn set_shown(&self, shown: bool) {
        self.model.set_shown(shown);
    }

    // kit: settings/SettingGroup once ported
    fn group(title: &'static str, note: &'static str, body: AnyElement) -> AnyElement {
        let theme = theme();
        div()
            .flex()
            .flex_col()
            .gap(px(GAP / 2.))
            .child(
                div()
                    .text_size(style::lede())
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colour(theme.t_1))
                    .child(title),
            )
            .child(
                div()
                    .text_size(style::text())
                    .text_color(colour(theme.t_2))
                    .child(note),
            )
            .child(body)
            .into_any_element()
    }
}

impl Render for InstructionsSection {
    fn render(
        &mut self,
        _: &mut Window,
        cx: &mut Context<InstructionsSection>,
    ) -> impl IntoElement {
        let said = &words().app.conversation.instructions_section;
        let theme = theme();
        // kit: settings/PartPending once ported
        if self.model.kept().is_none() {
            return div()
                .text_size(style::text())
                .text_color(colour(theme.t_3))
                .child(words().app.shared.pending.page)
                .into_any_element();
        }
        let value = self.model.value();
        if value != self.given {
            self.given = value.clone();
            self.generation += 1;
        }
        let (title, note) = if self.project {
            (said.project.title, said.project.note)
        } else {
            (said.everywhere.title, said.everywhere.note)
        };
        let typed = cx.entity().downgrade();
        let field = Field::area(SharedString::from(format!(
            "instructions-{}",
            self.generation
        )))
        .aria_label(title)
        .default_value(value.clone())
        .rows(8)
        .invalid(value.chars().count() > INSTRUCTIONS_LENGTH)
        .on_change(move |text, _, cx| {
            let _ = typed.update(cx, |this, _| {
                this.given = text.to_string();
                this.model.write(text);
            });
        });
        let changed = self.model.changed();
        let saving = cx.entity().downgrade();
        let cancelling = cx.entity().downgrade();
        let buttons = div()
            .flex()
            .gap(px(GAP / 2.))
            .child(
                Button::new("instructions-save", words().kit.setup.instructions.save)
                    .variant(ButtonVariant::Ink)
                    .disabled(!changed)
                    .on_click(move |_, _, cx| {
                        let _ = saving.update(cx, |this, _| this.model.save());
                    }),
            )
            .child(
                Button::new("instructions-cancel", words().kit.setup.instructions.cancel)
                    .variant(ButtonVariant::Quiet)
                    .disabled(!changed)
                    .on_click(move |_, _, cx| {
                        let _ = cancelling.update(cx, |this, _| this.model.cancel());
                    }),
            );
        let failed = self.model.failed().map(|why| {
            div()
                .text_size(style::text())
                .text_color(colour(theme.danger))
                .child(SharedString::from(why))
        });
        let own = Self::group(
            title,
            note,
            div()
                .flex()
                .flex_col()
                .gap(px(GAP / 2.))
                .child(field)
                .children(failed)
                .child(buttons)
                .into_any_element(),
        );
        let everywhere = self
            .model
            .everywhere()
            .filter(|everywhere| self.project && !everywhere.is_empty())
            .map(|everywhere| {
                Self::group(
                    said.others.title,
                    said.others.note,
                    div()
                        .text_size(style::text())
                        .text_color(colour(theme.t_1))
                        .child(SharedString::from(everywhere))
                        .into_any_element(),
                )
            });
        div()
            .flex()
            .flex_col()
            .gap(px(GAP * 2.))
            .child(own)
            .children(everywhere)
            .into_any_element()
    }
}
