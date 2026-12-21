//! Althar's settings, as far as they are ported (the renderer's `features/settings`, `/settings/$section`): the section
//! asked for, its title, and the sections drawn so far: the person's instructions (`shared::instructions`). The rest of
//! the room is the settings feature's to port.

use gpui_kit::{
    AppContext, Context, Entity, FontWeight, IntoElement, ParentElement, Render, SharedString,
    Styled, Window, div, px,
};

use althar_kit::foundations::device::device;
use althar_words::words;

use super::live::Live;
use super::style::{self, EDGE, GAP, colour, theme};
use crate::navigation::tabs::{FIRST_SECTION, settings_section_of};
use crate::shared::instructions::view::InstructionsSection;

/// A section's title, by its id.
pub fn section_title(section: &str) -> String {
    let sections = &words().app.settings.sections;
    match section {
        "account" => sections.account.to_owned(),
        "agents" => sections.agents.to_owned(),
        "mcp-servers" => sections.mcp_servers.to_owned(),
        "skills" => sections.skills.to_owned(),
        "instructions" => sections.instructions.to_owned(),
        "code-hosts" => sections.code_hosts.to_owned(),
        "tasks" => sections.tasks.to_owned(),
        "pull-requests" => sections.pull_requests.to_owned(),
        "computers" => sections.computers.to_owned(),
        "this-mac" => sections.this_mac(device().this),
        "notifications" => sections.notifications.to_owned(),
        "appearance" => sections.appearance.to_owned(),
        "editor-and-browser" => sections.editor_and_browser.to_owned(),
        _ => sections.about.to_owned(),
    }
}

/// The settings, on a section.
pub struct SettingsScreen {
    section: String,
    instructions: Option<Entity<InstructionsSection>>,
}

impl SettingsScreen {
    pub fn new(
        section: &str,
        live: Entity<Live>,
        cx: &mut Context<SettingsScreen>,
    ) -> SettingsScreen {
        let section = settings_section_of(section)
            .unwrap_or(FIRST_SECTION)
            .to_owned();
        let workspace = live.read(cx).workspace().clone();
        let instructions = (section == "instructions")
            .then(|| cx.new(|cx| InstructionsSection::new(workspace, None, cx)));
        SettingsScreen {
            section,
            instructions,
        }
    }

    pub fn section(&self) -> &str {
        &self.section
    }

    pub fn instructions(&self) -> Option<&Entity<InstructionsSection>> {
        self.instructions.as_ref()
    }

    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<SettingsScreen>) {
        if let Some(instructions) = &self.instructions {
            instructions.read(cx).set_shown(shown);
        }
    }

    pub fn ready(&self) -> bool {
        true
    }
}

impl Render for SettingsScreen {
    fn render(&mut self, _: &mut Window, _: &mut Context<SettingsScreen>) -> impl IntoElement {
        let theme = theme();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(GAP))
            .p(px(EDGE * 2.))
            .bg(colour(theme.n_2))
            .child(
                div()
                    .text_size(style::lede())
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colour(theme.t_1))
                    .child(SharedString::from(section_title(&self.section))),
            )
            .children(self.instructions.clone())
    }
}
