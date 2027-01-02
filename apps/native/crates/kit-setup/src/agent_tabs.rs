//! `setup/AgentTabs`: the agents on this machine, one at a time: a small tab for each (a violet dot on one that needs
//! the person), and the chosen agent on a lighter sheet: its name and who makes it on one line, then its own
//! settings, and beside them, narrower, what its new work starts on.
//!
//! The web holds which one is chosen in Radix's `Tabs` round both parts; here the consumer owns the value and gives
//! it to the tab list (`AgentTabList::value`), and draws the one panel of the chosen agent (a value that names no
//! agent draws no panel, as on the web). Arrows move between the tabs and choose, round; Home and End go to either
//! end (Radix's automatic activation chooses the tab it moves focus to); one tab is a stop in the tab order, the
//! chosen one. A tab is chosen when pressed.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _},
    control::focus_handle,
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::Brand,
    foundations::BrandChip,
    observe::Observe as _,
    primitives::{
        Heading, HeadingLevel, Pressable, Switch, VisuallyHidden,
        provide::{Provide, provided},
        roving,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("setup/AgentTabs/AgentTabs.module.css");

/// One agent.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentTab {
    pub id: SharedString,
    pub name: SharedString,
    pub brand: Option<Brand>,
    /// Beside its name when chosen: Anthropic · 2.4.1.
    pub line: Option<SharedString>,
    /// Only the person can fix something on it: a dot on its tab.
    pub yours: bool,
    /// It isn't on this machine: its tab quieter, after those that are.
    pub away: bool,
    /// The person turned it off: no work goes to it. Its tab quieter, saying so, in its place.
    pub off: bool,
}

/// What the tabs round it give the list and the panel, as Radix's `Tabs.Root` does: which is chosen, and the way to
/// choose another.
struct TabsGiven {
    value: SharedString,
    on_value_change: Chosen,
}

/// One agent at a time: which is chosen, around its tabs and its settings.
#[derive(IntoElement)]
pub struct AgentTabs {
    value: SharedString,
    on_value_change: Option<Chosen>,
    children: Vec<AnyElement>,
}

impl AgentTabs {
    pub fn new(
        value: impl Into<SharedString>,
        children: impl IntoIterator<Item = AnyElement>,
    ) -> AgentTabs {
        AgentTabs {
            value: value.into(),
            on_value_change: None,
            children: children.into_iter().collect(),
        }
    }

    pub fn on_value_change(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> AgentTabs {
        self.on_value_change = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for AgentTabs {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        Provide::new(
            Rc::new(TabsGiven {
                value: self.value,
                on_value_change: self
                    .on_value_change
                    .unwrap_or_else(|| Rc::new(|_, _, _| {})),
            }),
            div().children(self.children),
        )
    }
}

type Chosen = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;

/// The agents as small tabs, a mark and a name each.
#[derive(IntoElement)]
pub struct AgentTabList {
    id: ElementId,
    label: SharedString,
    agents: Vec<AgentTab>,
    value: Option<SharedString>,
    on_value_change: Option<Chosen>,
}

impl AgentTabList {
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        agents: Vec<AgentTab>,
    ) -> AgentTabList {
        AgentTabList {
            id: id.into(),
            label: label.into(),
            agents,
            value: None,
            on_value_change: None,
        }
    }

    /// The chosen agent's id.
    pub fn value(mut self, value: impl Into<SharedString>) -> AgentTabList {
        self.value = Some(value.into());
        self
    }

    pub fn on_value_change(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> AgentTabList {
        self.on_value_change = Some(Rc::new(on));
        self
    }
}

/// A tab's name as Chromium names the button from what it holds: the hidden words a space and a comma after.
fn tab_name(agent: &AgentTab) -> SharedString {
    let text = &words().kit.setup.agent_tab_list;
    let mut name = agent.name.to_string();
    if agent.away {
        name = format!("{name} , {}", text.away);
    }
    if agent.off {
        name = format!("{name} , {}", text.off);
    }
    if agent.yours && !agent.off {
        name = format!("{name} , {}", text.yours);
    }
    name.into()
}

impl RenderOnce for AgentTabList {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.setup.agent_tab_list;
        let id = self.id;
        let count = self.agents.len();
        let ids: Vec<SharedString> = self.agents.iter().map(|agent| agent.id.clone()).collect();
        let tab_id =
            |index: usize| -> ElementId { (id.clone(), format!("tab-{}", ids[index])).into() };
        let focuses: Vec<FocusHandle> = (0..count)
            .map(|index| focus_handle(&tab_id(index), window, cx))
            .collect();
        let given = provided::<TabsGiven>();
        let value = self
            .value
            .or_else(|| given.as_ref().map(|given| given.value.clone()));
        let chosen = value
            .as_ref()
            .and_then(|value| ids.iter().position(|id| id == value));
        // One stop in the tab order: the chosen one, or the first.
        let stop = chosen.unwrap_or(0);
        let choose: Chosen = self
            .on_value_change
            .or_else(|| given.as_ref().map(|given| given.on_value_change.clone()))
            .unwrap_or_else(|| Rc::new(|_, _, _| {}));

        let mut list = el(&STYLES, "list")
            .id(id.clone())
            .on(div()
                .id(id.clone())
                .role(Role::TabList)
                .aria_label(self.label))
            .observed();
        for (index, agent) in self.agents.iter().enumerate() {
            if agent.away && index > 0 && !self.agents[index - 1].away {
                list = list.child(el(&STYLES, "split").tag("span").attr("aria-hidden", "true"));
            }
            let active = chosen == Some(index);
            let this = tab_id(index);
            let pick = {
                let (choose, value) = (choose.clone(), agent.id.clone());
                move |window: &mut Window, cx: &mut App| choose(value.clone(), window, cx)
            };
            let (root, pointer) = Pressable {
                focus: Some(focuses[index].clone()),
                on_click: Some(Rc::new({
                    let pick = pick.clone();
                    move |event: &ClickEvent, window: &mut Window, cx: &mut App| {
                        if !matches!(event, ClickEvent::Keyboard(_)) {
                            pick(window, cx)
                        }
                    }
                })),
                ..Pressable::new(
                    this.clone(),
                    tab_name(agent),
                    forced::take(
                        Kind::new("button")
                            .role("tab")
                            .attr("data-state", if active { "active" } else { "inactive" }),
                    ),
                )
            }
            .build(window, cx);
            let root = root
                .role(Role::Tab)
                .aria_selected(active)
                .track_focus(&focuses[index].clone().tab_stop(index == stop))
                .on_key_down({
                    let focuses = focuses.clone();
                    let ids = ids.clone();
                    let choose = choose.clone();
                    move |event: &KeyDownEvent, window, cx| {
                        let key = &event.keystroke;
                        if key.modifiers.modified() {
                            return;
                        }
                        let Some((next, _)) =
                            roving::step(&key.key, roving::Orientation::Horizontal, index, count)
                        else {
                            return;
                        };
                        focuses[next].focus(window, cx);
                        choose(ids[next].clone(), window, cx);
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                });
            let quiet = agent.away || agent.off;
            let button = el(&STYLES, "tab")
                .tag("button")
                .when(quiet, |tab| tab.class(&STYLES, "away"))
                .attr("data-state", if active { "active" } else { "inactive" })
                .id(this)
                .pointer(pointer)
                .on(root)
                .finish(|tab| tab.aria(Aria::default()).observe().into_any_element())
                // The chip takes `.chip` as its own class. Its mark stays in its middle, as the chip's own module
                // has it on the web: said with the class, whose box would otherwise lay the chip out as a block.
                .child(
                    el(&STYLES, "chip")
                        .style("display", "flex")
                        .style("align-items", "center")
                        .style("justify-content", "center")
                        .styling(BrandChip::new(agent.brand).size(18.)),
                )
                .child(El::new().tag("span").text(agent.name.clone()))
                .when(agent.away, |tab| {
                    tab.element(VisuallyHidden::new(format!(", {}", text.away)))
                })
                .when(agent.off, |tab| {
                    tab.child(
                        el(&STYLES, "offWord")
                            .tag("span")
                            .attr("aria-hidden", "true")
                            .text(text.off),
                    )
                    .element(VisuallyHidden::new(format!(", {}", text.off)))
                })
                .when(agent.yours && !agent.off, |tab| {
                    tab.child(el(&STYLES, "dot").tag("span").attr("aria-hidden", "true"))
                        .element(VisuallyHidden::new(format!(", {}", text.yours)))
                });
            list = list.child(button);
        }
        list
    }
}

type Use = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// The chosen agent's settings, on a lighter sheet: its name and who makes it on one line, and whether Althar uses it
/// at the line's end; then what the consumer gives. Off, a line under its head says what that means, and what is
/// beside is quieter.
#[derive(IntoElement)]
pub struct AgentTabPanel {
    id: ElementId,
    agent: AgentTab,
    on_use: Option<Use>,
    children: Vec<AnyElement>,
    aside: Option<AnyElement>,
    heading_level: HeadingLevel,
}

impl AgentTabPanel {
    pub fn new(
        id: impl Into<ElementId>,
        agent: AgentTab,
        children: impl IntoIterator<Item = AnyElement>,
    ) -> AgentTabPanel {
        AgentTabPanel {
            id: id.into(),
            agent,
            on_use: None,
            children: children.into_iter().collect(),
            aside: None,
            heading_level: HeadingLevel::H3,
        }
    }

    /// Whether Althar uses it, as a switch in its head.
    pub fn on_use(mut self, on: impl Fn(bool, &mut Window, &mut App) + 'static) -> AgentTabPanel {
        self.on_use = Some(Rc::new(on));
        self
    }

    /// Beside its settings, narrower: what its new work starts on.
    pub fn aside(mut self, aside: impl IntoElement) -> AgentTabPanel {
        self.aside = Some(aside.into_any_element());
        self
    }

    pub fn heading_level(mut self, level: HeadingLevel) -> AgentTabPanel {
        self.heading_level = level;
        self
    }
}

impl RenderOnce for AgentTabPanel {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let text = &words().kit.setup.agent_tab_panel;
        // Radix's `Tabs.Content` draws nothing for an agent that isn't the chosen one.
        if provided::<TabsGiven>().is_some_and(|given| given.value != self.agent.id) {
            return div().into_any_element();
        }
        let id = self.id;
        let agent = self.agent;
        let off = agent.off;
        let tag = match self.heading_level {
            HeadingLevel::H1 => "h1",
            HeadingLevel::H2 => "h2",
            HeadingLevel::H3 => "h3",
            HeadingLevel::H4 => "h4",
            HeadingLevel::H5 => "h5",
            HeadingLevel::H6 => "h6",
        };
        let head = el(&STYLES, "head")
            .tag("header")
            // A `<header>` outside any section or article is a banner, as Chromium's tree has it; on a settings page
            // it may be inside the page's section, and isn't one there.
            .when(!crate::setting_parts::in_section(), |head| {
                head.on(
                    gpui_kit::InteractiveElement::id(gpui_kit::div(), (id.clone(), "head"))
                        .role(gpui_kit::Role::Banner),
                )
                .observed()
            })
            .child(el(&STYLES, "name").tag(tag).styling(Heading::new(
                (id.clone(), "name"),
                self.heading_level,
                agent.name.clone(),
            )))
            .when_some(agent.line.clone(), |head, line| {
                head.child(el(&STYLES, "line").tag("span").text(line))
            })
            .when_some(self.on_use, |head, on_use| {
                head.child(
                    // No `button` tag here: the reset a bare button takes would draw over the switch its own track.
                    el(&STYLES, "use").styling(
                        Switch::new((id.clone(), "use"), !off)
                            .label(text.r#use(&agent.name))
                            .on_change(move |on, window, cx| on_use(on, window, cx)),
                    ),
                )
            });
        let panel = el(&STYLES, if off { "panel off" } else { "panel" })
            .id(id.clone())
            .on(div()
                .id(id.clone())
                .role(Role::TabPanel)
                .aria_label(tab_name(&agent)))
            .observed()
            .child(head)
            .when(off, |panel| {
                panel.child(el(&STYLES, "offLine").tag("p").text(text.off(&agent.name)))
            });
        let panel = match self.aside {
            None => self
                .children
                .into_iter()
                .fold(panel, |panel, child| panel.element(child)),
            Some(aside) => panel.child(
                // Kept by its own name, as the line over it comes and goes: its models fade as they are turned off.
                el(&STYLES, "body")
                    .id((id.clone(), "body"))
                    .child(
                        self.children
                            .into_iter()
                            .fold(el(&STYLES, "main"), |main, child| main.element(child)),
                    )
                    .child(el(&STYLES, "aside").element(aside)),
            ),
        };
        panel.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, cell::RefCell, rc::Rc};

    use althar_kit::observe::Node;
    use gpui_kit::{IntoElement, Role, accesskit::Toggled};
    use serde_json::json;

    use super::{AgentTab, AgentTabList, AgentTabPanel, AgentTabs};
    use crate::harness::{app, click, keys, nodes, open};

    /// `AGENT_TABS`, as the stories' fixture has them.
    fn agents(off: Option<&str>) -> Vec<AgentTab> {
        let mut agents: Vec<AgentTab> = serde_json::from_value(json!([
            { "id": "claude-code", "name": "Claude Code", "brand": "claude-code", "line": "Anthropic · 2.4.1" },
            { "id": "codex", "name": "Codex", "brand": "openai", "line": "OpenAI · 0.159.3", "yours": true },
            { "id": "opencode", "name": "OpenCode", "brand": "opencode", "line": "Any provider · 1.4.0" },
        ]))
        .expect("the agents read");
        for agent in &mut agents {
            agent.off = off == Some(&*agent.id);
        }
        agents
    }

    fn named(nodes: &[Node], role: Role, name: &str) -> Option<Node> {
        nodes
            .iter()
            .find(|node| node.node.role() == role && node.node.label() == Some(name))
            .cloned()
    }

    // An agent the person turned off: its tab in its place, saying so and no longer that it needs them.
    #[test]
    fn says_so_on_the_tab_of_one_turned_off_in_its_place_and_not_that_it_needs_the_person() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            AgentTabs::new(
                "claude-code",
                [AgentTabList::new("tabs", "Agents", agents(Some("codex"))).into_any_element()],
            )
            .into_any_element()
        });
        let all = nodes(cx);
        assert!(named(&all, Role::Tab, "Codex , off").is_some());
        assert!(all.iter().all(|node| {
            !node
                .node
                .label()
                .is_some_and(|name| name.contains("needs you"))
        }));
        assert!(named(&all, Role::TabList, "Agents").is_some());
    }

    // Its panel's switch, off, turns it on again, with a line on what off means; without a way, no switch.
    #[test]
    fn is_turned_on_and_off_by_the_switch_in_its_panels_head_which_says_what_off_means() {
        let off = Rc::new(Cell::new(true));
        let heard = Rc::new(RefCell::new(Vec::new()));
        let mut app = app();
        let (state, said) = (off.clone(), heard.clone());
        let cx = open(&mut app, move |_, _| {
            let (state, said) = (state.clone(), said.clone());
            let agent = agents(state.get().then_some("codex")).remove(1);
            let panel = AgentTabPanel::new("panel", agent, [gpui_kit::div().into_any_element()])
                .on_use(move |on, _, _| {
                    said.borrow_mut().push(on);
                    state.set(!on);
                });
            AgentTabs::new("codex", [panel.into_any_element()]).into_any_element()
        });
        let switch = |cx: &mut gpui_kit::VisualTestContext| {
            named(&nodes(cx), Role::Switch, "Use Codex").expect("the switch")
        };
        let height = |cx: &mut gpui_kit::VisualTestContext| {
            nodes(cx)
                .into_iter()
                .find(|node| node.node.role() == Role::TabPanel)
                .expect("the panel")
                .bounds
                .size
                .height
        };
        assert_eq!(switch(cx).node.toggled(), Some(Toggled::False));
        let with_the_line = height(cx);
        click(switch(cx).bounds.center(), cx);
        assert_eq!(*heard.borrow(), [true]);
        assert_eq!(switch(cx).node.toggled(), Some(Toggled::True));
        // The line on what off means is gone with it.
        assert!(height(cx) < with_the_line);
        click(switch(cx).bounds.center(), cx);
        assert_eq!(*heard.borrow(), [true, false]);

        let cx = open(&mut app, |_, _| {
            let panel = AgentTabPanel::new(
                "panel",
                agents(Some("codex")).remove(1),
                [gpui_kit::div().into_any_element()],
            );
            AgentTabs::new("codex", [panel.into_any_element()]).into_any_element()
        });
        assert!(
            nodes(cx)
                .iter()
                .all(|node| node.node.role() != Role::Switch)
        );
    }

    #[test]
    fn the_arrows_move_between_the_tabs_and_choose_round() {
        let heard = Rc::new(RefCell::new(Vec::new()));
        let mut app = app();
        let said = heard.clone();
        let cx = open(&mut app, move |_, _| {
            let said = said.clone();
            AgentTabs::new(
                "claude-code",
                [AgentTabList::new("tabs", "Agents", agents(None)).into_any_element()],
            )
            .on_value_change(move |id, _, _| said.borrow_mut().push(id.to_string()))
            .into_any_element()
        });
        let all = nodes(cx);
        assert_eq!(
            named(&all, Role::Tab, "Claude Code")
                .unwrap()
                .node
                .is_selected(),
            Some(true)
        );
        click(
            named(&all, Role::Tab, "OpenCode").unwrap().bounds.center(),
            cx,
        );
        assert_eq!(*heard.borrow(), ["opencode"]);
        keys("right", cx);
        assert_eq!(*heard.borrow(), ["opencode", "claude-code"]);
    }
}
