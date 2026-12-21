//! `setup/OwnSetup`: Settings › Agents, under an agent's accounts: the parts of the person's own setup that agent
//! doesn't load, or loads without part of what they set (a settings file, a hook, an agent, a command, a plugin, a
//! config.toml), each a row by its name, with why, in the agent's own words where it said: on a settings page, its
//! first sentence under the name and the rest, with the file it is in, under its ⓘ. One broken file is one row.
//! Nothing shows while everything loads: it is there to act on, and the person changes their own file; Althar never
//! does, and tasks go on without the part. A skill's is on its own module, in Skills.

use althar_kit::{
    ActiveTheme as _,
    css::{Module, el},
    primitives::{HeadingLevel, Path},
    theme::colour,
};
use althar_words::{types::OwnSetupText, words};
use gpui_kit::{
    App, ElementId, Empty, IntoElement, ParentElement as _, RenderOnce, SharedString, Window,
};
use serde::Deserialize;

use crate::{
    preferences::{SettingGroup, SettingList, SettingRow},
    said::{Bit, Said},
    setting_parts::cut_note,
};

static STYLES: Module = Module::new("setup/OwnSetup/OwnSetup.module.css");

/// One part that didn't load as written.
#[derive(Clone, Debug, Deserialize)]
pub struct OwnSetupPart {
    pub id: SharedString,
    /// What it is, as the person names it: review-agent.md, settings.json, hooks.PreToolUse[0], a plugin's name.
    pub name: SharedString,
    /// The file, as the person names it: ~/.claude/agents/review-agent.md.
    #[serde(rename = "where")]
    pub place: SharedString,
    /// Why, in a sentence.
    pub why: SharedString,
}

/// What of the person's own setup an agent doesn't load, a row each, with why; nothing while everything does.
#[derive(IntoElement)]
pub struct OwnSetup {
    id: ElementId,
    parts: Vec<OwnSetupPart>,
    heading_level: HeadingLevel,
    classes: Vec<(&'static Module, &'static str)>,
    text: OwnSetupText,
}

impl OwnSetup {
    pub fn new(id: impl Into<ElementId>, parts: Vec<OwnSetupPart>) -> OwnSetup {
        OwnSetup {
            id: id.into(),
            parts,
            heading_level: HeadingLevel::H3,
            classes: Vec::new(),
            text: words().kit.setup.own_setup,
        }
    }

    pub fn heading_level(mut self, level: HeadingLevel) -> OwnSetup {
        self.heading_level = level;
        self
    }

    /// Adds a class of the consumer's module, as a `className` does.
    pub fn class(mut self, module: &'static Module, class: &'static str) -> OwnSetup {
        self.classes.push((module, class));
        self
    }

    /// Its words, where they aren't the kit's.
    pub fn text(mut self, text: OwnSetupText) -> OwnSetup {
        self.text = text;
        self
    }

    /// Whether it shows anything: nothing while everything loads.
    pub fn shows(&self) -> bool {
        !self.parts.is_empty()
    }
}

/// What a part's ⓘ holds on a settings page: what its why says past its first sentence, then the file it is in.
pub fn under_info(why: &str) -> Option<SharedString> {
    cut_note(why).more
}

impl RenderOnce for OwnSetup {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        // The file's folders quiet and its name plain, as the module's `.dir` and `.name` say.
        let tokens = cx.theme().tokens;
        if self.parts.is_empty() {
            return Empty.into_any_element();
        }
        let id = self.id;
        let list = self
            .parts
            .into_iter()
            .fold(SettingList::new(), |list, part| {
                let row_id: ElementId = (id.clone(), part.id.clone()).into();
                // Its first sentence under its name; the rest, and the file it is in, under its ⓘ on a settings
                // page.
                let mut more = Vec::new();
                if let Some(rest) = under_info(&part.why) {
                    more.push(Bit::Words(format!("{rest} ").into()));
                }
                more.push(Bit::Span(Box::new(
                    el(&STYLES, "path").tag("code").element(
                        Path::new((row_id.clone(), "path"), part.place)
                            .dir_color(colour(tokens.t_3))
                            .name_color(colour(tokens.t_1)),
                    ),
                )));
                list.rows(
                    SettingRow::new(row_id, part.name, |_, _, _| Empty.into_any_element())
                        .note(part.why)
                        .more(Said::Line(more)),
                )
            });
        let group = SettingGroup::new(id, self.text.title)
            .note(self.text.note)
            .heading_level(self.heading_level)
            .class(&STYLES, "group");
        self.classes
            .into_iter()
            .fold(group, |group, (module, class)| group.class(module, class))
            .child(list)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(why: &str) -> OwnSetupPart {
        OwnSetupPart {
            id: "hook".into(),
            name: "hooks.PreToolUse[0]".into(),
            place: "~/.claude/settings.json".into(),
            why: why.to_owned().into(),
        }
    }

    /// Everything loads: nothing shows.
    #[test]
    fn nothing_shows_while_everything_loads() {
        assert!(!OwnSetup::new("own", Vec::new()).shows());
        assert!(OwnSetup::new("own", vec![part("Its frontmatter can’t be read.")]).shows());
    }

    /// Its first sentence stays under its name; the rest goes under its ⓘ, before the file it is in.
    #[test]
    fn the_rest_of_why_goes_under_its_info() {
        assert_eq!(
            under_info(
                "Its matcher “Bashh” matches no tool, so it never runs. Claude Code calls it “Bash”."
            )
            .as_deref(),
            Some("Claude Code calls it “Bash”.")
        );
        assert_eq!(
            under_info("Its frontmatter can’t be read, so Claude Code leaves it out."),
            None
        );
    }

    /// A part reads from what the runtime says of it, its file under `where`.
    #[test]
    fn a_part_reads_from_its_json() {
        let part: OwnSetupPart = serde_json::from_str(
            r#"{"id":"config","name":"config.toml","where":"~/.codex/config.toml","why":"Invalid configuration; using defaults."}"#,
        )
        .expect("a part");
        assert_eq!(part.place.as_ref(), "~/.codex/config.toml");
    }
}
