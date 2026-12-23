//! `thread/SubAgents`: the sub-agents a turn split into; one opens at a time, to its calls. An accordion, as Radix
//! draws one: a list, each item a row that names the sub-agent, how it stands, the model it runs on and how far along
//! it is, and under it, opened, its calls.
//!
//! What a sub-agent's state glyph says, its row says in words too, for a reader. The arrows go from row to row and round,
//! Home and End to the first and the last, as in Radix's accordion.

use std::{cell::RefCell, rc::Rc};

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{Icon, IconName, vocabulary::ToolState},
    observe::Observe as _,
    primitives::{
        Caret, Disclosure, DisclosureTrigger, Fold, Model, ModelInfo, OpenWith, Pressable, Spinner,
        SpinnerSize, VisuallyHidden,
    },
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Window,
    div, prelude::FluentBuilder as _,
};

use crate::part::{Held, IntoEl, holding, lazy};

static STYLES: Module = Module::new("thread/SubAgents/SubAgents.module.css");

/// One sub-agent: the agent's own, which split its turn and whose calls nest under it.
pub struct SubAgent {
    pub id: SharedString,
    pub label: SharedString,
    /// The model it runs on, where it is known.
    pub model: Option<ModelInfo>,
    pub state: ToolState,
    /// How far along, or how long it took.
    pub meta: SharedString,
    /// Its tool calls.
    pub calls: Vec<Held>,
}

type OnOpenChange = Rc<dyn Fn(Option<SharedString>, &mut Window, &mut App)>;

/// The sub-agents a turn split into.
#[derive(IntoElement)]
pub struct SubAgents {
    id: ElementId,
    list: Vec<SubAgent>,
    open: Option<Option<SharedString>>,
    default_open: Option<SharedString>,
    on_open_change: Option<OnOpenChange>,
}

impl SubAgents {
    pub fn new(id: impl Into<ElementId>, list: Vec<SubAgent>) -> SubAgents {
        SubAgents {
            id: id.into(),
            list,
            open: None,
            default_open: None,
            on_open_change: None,
        }
    }

    /// The one open, by id; controlled with `on_open_change`.
    pub fn open(mut self, open: Option<SharedString>) -> SubAgents {
        self.open = Some(open);
        self
    }

    pub fn default_open(mut self, open: Option<SharedString>) -> SubAgents {
        self.default_open = open;
        self
    }

    pub fn on_open_change(
        mut self,
        on: impl Fn(Option<SharedString>, &mut Window, &mut App) + 'static,
    ) -> SubAgents {
        self.on_open_change = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for SubAgents {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

/// The word that says how a sub-agent stands, read after its name.
pub fn state_word(state: ToolState) -> &'static str {
    let t = words().kit.thread.sub_agents.state;
    match state {
        ToolState::Running => t.running,
        ToolState::Done => t.done,
        ToolState::Failed => t.failed,
        ToolState::Declined => t.declined,
        ToolState::Cancelled => t.cancelled,
    }
}

/// A state's glyph, in the row's first place.
fn glyph(id: &ElementId, state: ToolState) -> El {
    let icon = |name: IconName| El::new().tag("svg").styling(Icon::new(name).size(11.));
    match state {
        ToolState::Running => El::new()
            .tag("span")
            .style("display", "contents")
            .element(Spinner::new((id.clone(), "spinner")).size(SpinnerSize::Small)),
        ToolState::Done => icon(IconName::Check),
        ToolState::Failed => icon(IconName::Close),
        ToolState::Declined => icon(IconName::Stop),
        ToolState::Cancelled => icon(IconName::Square),
    }
}

/// The arrows go from the row with the keys to the next and the last, round the ends; Home and End to the ends.
fn go_among(rows: &[FocusHandle], event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    if event.keystroke.modifiers.modified() {
        return;
    }
    let Some(at) = rows.iter().position(|row| row.is_focused(window)) else {
        return;
    };
    let to = match event.keystroke.key.as_str() {
        "down" => (at + 1) % rows.len(),
        "up" => (at + rows.len() - 1) % rows.len(),
        "home" => 0,
        "end" => rows.len() - 1,
        _ => return,
    };
    rows[to].focus(window, cx);
    window.prevent_default();
    cx.stop_propagation();
}

impl IntoEl for SubAgents {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let t = words().kit.thread.sub_agents;
        let id = self.id.clone();
        let default_open = self.default_open.clone();
        let kept = window.use_keyed_state((id.clone(), "sub-agents"), cx, move |_, _| default_open);
        let current: Option<SharedString> =
            self.open.clone().unwrap_or_else(|| kept.read(cx).clone());
        let (controlled, on) = (self.open.is_some(), self.on_open_change);
        // The rows' focus, in their order, as each is drawn.
        let rows = Rc::new(RefCell::new(Vec::new()));
        let mut subs = el(&STYLES, "subs")
            .tag("ul")
            .on(div()
                .id(id.clone())
                .role(Role::List)
                .aria_label(t.label)
                .on_key_down({
                    let rows = rows.clone();
                    move |event, window, cx| go_among(&rows.borrow(), event, window, cx)
                }))
            .observed();
        for agent in self.list {
            let SubAgent {
                id: key,
                label,
                model,
                state,
                meta,
                calls,
            } = agent;
            let opened = current.as_ref() == Some(&key);
            let running = state == ToolState::Running;
            let item: ElementId = (id.clone(), key.clone()).into();
            let row_id: ElementId = (item.clone(), "row").into();
            let name: SharedString = {
                let by = model.as_ref().map(|model| model.short.to_string());
                [
                    Some(format!("{label} , {}", state_word(state))),
                    by,
                    Some(meta.to_string()),
                ]
                .into_iter()
                .flatten()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
                .into()
            };
            // Opened, its content is a region named by its row, as Radix's `aria-labelledby` makes it.
            let body = holding(el(&STYLES, "body"), calls).when(opened, |body| {
                body.on(div()
                    .id((item.clone(), "calls"))
                    .role(Role::Region)
                    .aria_label(name.clone()))
                    .observed()
            });
            let glyph_id = item.clone();
            let class = match state {
                ToolState::Running => "sub running",
                ToolState::Failed => "sub failed",
                _ => "sub",
            };
            let (kept, on, rows) = (kept.clone(), on.clone(), rows.clone());
            subs = subs.child(
                el(&STYLES, class)
                    .tag("li")
                    .attr("data-state", if opened { "open" } else { "closed" })
                    .element(DisclosureTrigger::new(OpenWith(Box::new(move |opening| {
                        (
                            lazy(move |window, cx| {
                                let forced = forced::take(Kind::new("button"));
                                let mut pressable = Pressable::new(row_id.clone(), name, forced);
                                rows.borrow_mut().push(opening.focus.clone());
                                pressable.focus = Some(opening.focus);
                                pressable.expanded = opening.expanded;
                                let (root, pointer) = pressable.build(window, cx);
                                let mut row = el(&STYLES, "row")
                                    .tag("button")
                                    .id(row_id)
                                    .pointer(pointer)
                                    .on(root)
                                    .finish(|row| row.observe().into_any_element())
                                    .child(glyph(&glyph_id, state))
                                    .child(el(&STYLES, "label").tag("span").text(label).element(
                                        VisuallyHidden::new(format!(", {}", state_word(state))),
                                    ));
                                if let Some(model) = model {
                                    row = row.child(
                                        El::new().style("display", "inline-flex").styling(
                                            Model::new((glyph_id.clone(), "model"), model)
                                                .short(true),
                                        ),
                                    );
                                }
                                row.child(el(&STYLES, "meta").tag("span").text(meta))
                                    .element(Caret::new().open(opened))
                            })
                            .into_any_element(),
                            true,
                        )
                    }))))
                    .element(Fold::new().bleed(false).child(body))
                    .on(div().id((item.clone(), "item")).role(Role::ListItem))
                    .finish(move |host| {
                        Disclosure::new(item)
                            .open(opened)
                            .busy(running)
                            .on_open_change(move |next, window, cx| {
                                let next = next.then(|| key.clone());
                                if !controlled {
                                    kept.update(cx, |kept, _| *kept = next.clone());
                                }
                                if let Some(on) = &on {
                                    on(next, window, cx);
                                }
                            })
                            .child(host.observe())
                            .into_any_element()
                    }),
            );
        }
        subs
    }
}

#[cfg(test)]
mod window_tests {
    use std::{cell::RefCell, rc::Rc};

    use althar_kit::foundations::vocabulary::ToolState;
    use gpui_kit::{IntoElement as _, Role, SharedString};

    use super::{SubAgent, SubAgents};
    use crate::{
        flow_test::{app, keys, names, open, opus, press, says},
        part::{Held, IntoEl as _},
        turn::prose,
    };

    fn list() -> Vec<SubAgent> {
        [
            ("api", ToolState::Running),
            ("db", ToolState::Done),
            ("ui", ToolState::Failed),
            ("docs", ToolState::Declined),
            ("ops", ToolState::Cancelled),
        ]
        .into_iter()
        .map(|(id, state)| SubAgent {
            id: id.into(),
            label: format!("Read {id}").into(),
            model: Some(opus()),
            state,
            meta: "12s".into(),
            calls: vec![Held::El(prose(false).text(format!("Calls of {id}")))],
        })
        .collect()
    }

    #[test]
    fn it_has_an_item_for_each_one_under_the_lists_name() {
        let mut app = app();
        let cx = open(&mut app, |window, cx| {
            SubAgents::new("subs", list())
                .into_el(window, cx)
                .into_any_element()
        });
        assert_eq!(names(Role::List, cx), ["Sub-agents"]);
        assert_eq!(names(Role::ListItem, cx).len(), 5);
    }

    /// The arrows go from row to row and round, and Home and End to the ends, opening none.
    #[test]
    fn the_arrows_go_among_the_rows() {
        let mut app = app();
        let last: Rc<RefCell<Vec<Option<SharedString>>>> = Rc::default();
        let cx = open(&mut app, {
            let last = last.clone();
            move |window, cx| {
                let last = last.clone();
                SubAgents::new("subs", list())
                    .on_open_change(move |open, _, _| last.borrow_mut().push(open))
                    .into_el(window, cx)
                    .into_any_element()
            }
        });
        let first = names(Role::Button, cx)[0].clone();
        press(Role::Button, &first, cx);
        let opens = |moves: &str, cx: &mut gpui_kit::VisualTestContext| {
            let before = last.borrow().len();
            keys(moves, cx);
            assert_eq!(last.borrow().len(), before, "{moves:?} opens none");
            keys("enter", cx);
            last.borrow().last().cloned().flatten()
        };
        assert_eq!(opens("down down", cx).as_deref(), Some("ui"));
        assert_eq!(opens("end", cx).as_deref(), Some("ops"));
        assert_eq!(opens("down", cx).as_deref(), Some("api"));
        assert_eq!(opens("up up", cx).as_deref(), Some("docs"));
        assert_eq!(opens("home down", cx).as_deref(), Some("db"));
    }

    #[test]
    fn it_opens_one_at_a_time_to_its_calls_and_closes_it_again() {
        let mut app = app();
        let last: Rc<RefCell<Vec<Option<SharedString>>>> = Rc::default();
        let cx = open(&mut app, {
            let last = last.clone();
            move |window, cx| {
                let last = last.clone();
                SubAgents::new("subs", list())
                    .on_open_change(move |open, _, _| last.borrow_mut().push(open))
                    .into_el(window, cx)
                    .into_any_element()
            }
        });
        let row = |id: &str, cx: &mut gpui_kit::VisualTestContext| {
            names(Role::Button, cx)
                .into_iter()
                .find(|name| name.starts_with(&format!("Read {id}")))
                .unwrap_or_else(|| panic!("the row of {id}"))
        };
        let db = row("db", cx);
        press(Role::Button, &db, cx);
        assert_eq!(
            last.borrow().last().cloned().flatten().as_deref(),
            Some("db")
        );
        assert!(says("Calls of db", cx));
        let ui = row("ui", cx);
        press(Role::Button, &ui, cx);
        assert!(says("Calls of ui", cx));
        assert!(!says("Calls of db", cx));
        let ui = row("ui", cx);
        press(Role::Button, &ui, cx);
        assert_eq!(last.borrow().last().cloned().flatten(), None);
        assert!(!says("Calls of ui", cx));
    }
}
