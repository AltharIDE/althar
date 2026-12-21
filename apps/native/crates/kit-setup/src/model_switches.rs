//! `setup/ModelSwitches`: an agent's models, each switched on or off (ADR-015): one switched off is never planned, and
//! no picker offers it. A long list is found in by name.
//!
//! The web's list takes `.list` as its `className`; the engine's style over the list's own loses its `display: flex` and `gap: 2px`
//! (CheckList.module.css), so it is said again here. The web's field is `type="search"`; the kit's `Field` has no such type, so it is a plain text field here.

use std::rc::Rc;

use althar_kit::{
    css::{Module, el},
    primitives::{CheckItem, CheckList, Field, HeadingLevel},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, IntoElement, ParentElement as _, RenderOnce, SharedString, StyleRefinement,
    Styled as _, Window, px,
};
use serde::Deserialize;

use crate::preferences::{SettingGroup, SettingList};

static STYLES: Module = Module::new("setup/ModelSwitches/ModelSwitches.module.css");

/// A list this long is found in by name.
const LONG: usize = 8;

/// A model an agent offers: its id and its name as people know it (Claude Sonnet 5.5).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SwitchedModel {
    pub id: SharedString,
    pub name: SharedString,
}

type Change = Rc<dyn Fn(SharedString, bool, &mut Window, &mut App)>;

/// An agent's models as a section of a settings page, each switched on or off on its panel, found by name where there
/// are many.
#[derive(IntoElement)]
pub struct ModelSwitches {
    id: ElementId,
    agent: SharedString,
    models: Vec<SwitchedModel>,
    off: Vec<SharedString>,
    heading_level: HeadingLevel,
    on_change: Option<Change>,
}

impl ModelSwitches {
    pub fn new(
        id: impl Into<ElementId>,
        agent: impl Into<SharedString>,
        models: Vec<SwitchedModel>,
        off: Vec<SharedString>,
    ) -> ModelSwitches {
        ModelSwitches {
            id: id.into(),
            agent: agent.into(),
            models,
            off,
            heading_level: HeadingLevel::H3,
            on_change: None,
        }
    }

    pub fn heading_level(mut self, level: HeadingLevel) -> ModelSwitches {
        self.heading_level = level;
        self
    }

    /// Switches a model off, or on again.
    pub fn on_change(
        mut self,
        on: impl Fn(SharedString, bool, &mut Window, &mut App) + 'static,
    ) -> ModelSwitches {
        self.on_change = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for ModelSwitches {
    fn render(self, window: &mut Window, cx: &mut App) -> impl gpui_kit::IntoElement {
        let t = words().kit.setup.model_switches;
        let query = window.use_keyed_state((self.id.clone(), "query"), cx, |_, _| String::new());
        // Only while the field to find in shows: a list grown short again shows whole.
        let many = self.models.len() > LONG;
        let wanted = match many {
            true => query.read(cx).trim().to_lowercase(),
            false => String::new(),
        };
        let shown: Vec<&SwitchedModel> = self
            .models
            .iter()
            .filter(|model| model.name.to_lowercase().contains(&wanted))
            .collect();
        let on: Vec<SharedString> = shown
            .iter()
            .filter(|model| !self.off.contains(&model.id))
            .map(|model| model.id.clone())
            .collect();
        let used = self
            .models
            .iter()
            .filter(|model| !self.off.contains(&model.id))
            .count();
        let mut group =
            SettingGroup::new(self.id.clone(), t.title).heading_level(self.heading_level);
        if self.models.is_empty() {
            return group.child(el(&STYLES, "empty").tag("p").text(t.empty));
        }
        group = group.action(
            el(&STYLES, "count")
                .tag("span")
                .text(t.count(used as f64, self.models.len() as f64)),
        );
        let mut panel = SettingList::new().class(&STYLES, "panel");
        if many {
            let kept = query.clone();
            panel = panel.child(
                el(&STYLES, "find").element(
                    Field::new((self.id.clone(), "find"))
                        .aria_label(t.search)
                        .placeholder(t.search)
                        .on_change(move |value, _, cx| {
                            let value = value.to_string();
                            kept.update(cx, |query, cx| {
                                *query = value;
                                cx.notify();
                            });
                        }),
                ),
            );
        }
        if shown.is_empty() {
            panel = panel.child(el(&STYLES, "quiet").tag("p").text(t.none));
        } else {
            let items: Vec<CheckItem> = shown
                .iter()
                .map(|model| CheckItem {
                    id: model.id.clone(),
                    label: model.name.clone(),
                })
                .collect();
            let mut list = CheckList::new((self.id.clone(), "models"), items, on.clone())
                .label(t.list(&self.agent));
            if let Some(change) = self.on_change {
                let shown_ids: Vec<SharedString> = shown.iter().map(|m| m.id.clone()).collect();
                list = list.on_change(move |next, window, cx| {
                    // One changes at a time: the one that was on and isn't, or the other way round.
                    if let Some(turned) = shown_ids
                        .iter()
                        .find(|id| on.contains(id) != next.contains(id))
                    {
                        change(turned.clone(), next.contains(turned), window, cx);
                    }
                });
            }
            panel = panel.child(
                el(&STYLES, "list")
                    .styling(list)
                    .refine(&StyleRefinement::default().flex().flex_col().gap(px(2.))),
            );
        }
        group.child(panel)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{IntoElement, Role};

    use super::{ModelSwitches, SwitchedModel};
    use crate::harness::{app, click, frame, nodes, open};

    fn named(names: &[&str]) -> Vec<SwitchedModel> {
        names
            .iter()
            .map(|name| SwitchedModel {
                id: name.to_lowercase().into(),
                name: (*name).into(),
            })
            .collect()
    }

    fn count(cx: &mut gpui_kit::VisualTestContext, role: Role) -> usize {
        nodes(cx)
            .iter()
            .filter(|node| node.node.role() == role)
            .count()
    }

    // The web's field is a searchbox; the kit's `Field` has no such role, so it is the text field here.
    #[test]
    fn finds_in_a_long_list_and_shows_a_list_grown_short_again_whole_whatever_was_being_found() {
        let long = named(&[
            "GLM-5.3",
            "GLM-5.3-Flash",
            "Kimi K3",
            "Qwen3 Coder",
            "MiniMax M3",
            "Grok 5",
            "DeepSeek V4",
            "Gemini 3",
            "GPT-6",
        ]);
        let short = named(&["Kimi K3", "Grok 5", "GPT-6"]);
        let mut app = app();
        app.update(gpui_kit::base::init);
        let both = std::rc::Rc::new(std::cell::Cell::new(true));
        let draw = {
            let both = both.clone();
            move |_: &mut gpui_kit::Window, _: &mut gpui_kit::App| {
                let models = if both.get() {
                    long.clone()
                } else {
                    short.clone()
                };
                ModelSwitches::new("switches", "OpenCode", models, vec![]).into_any_element()
            }
        };
        let cx = open(&mut app, draw);
        let field = nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == Role::TextInput)
            .expect("the field");
        click(field.bounds.center(), cx);
        cx.simulate_input("glm");
        frame(cx);
        assert_eq!(count(cx, Role::CheckBox), 2);
        both.set(false);
        cx.update(|window, _| window.refresh());
        frame(cx);
        assert_eq!(count(cx, Role::TextInput), 0);
        assert_eq!(count(cx, Role::CheckBox), 3);
    }
}
