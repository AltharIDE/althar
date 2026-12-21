//! `thread/SubAgents`: the sub-agents a turn split into; one opens at a time, to its calls. An accordion, as Radix
//! draws one: a list, each item a row that names the sub-agent, how it stands, the model it runs on and how far along
//! it is, and under it, opened, its calls.
//!
//! What a sub-agent's state glyph says, its row says in words too, for a reader. The arrow keys among the rows, which
//! Radix's accordion gives, are not here yet: the rows are reached by Tab, and open on Enter or Space.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{Icon, IconName, vocabulary::ToolState},
    observe::Observe as _,
    primitives::{
        Caret, Disclosure, DisclosureTrigger, Fold, Model, ModelInfo, OpenWith, Pressable,
        Spinner, SpinnerSize, VisuallyHidden,
    },
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _,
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

impl IntoEl for SubAgents {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let t = words().kit.thread.sub_agents;
        let id = self.id.clone();
        let default_open = self.default_open.clone();
        let kept = window.use_keyed_state((id.clone(), "sub-agents"), cx, move |_, _| default_open);
        let current: Option<SharedString> = self
            .open
            .clone()
            .unwrap_or_else(|| kept.read(cx).clone());
        let (controlled, on) = (self.open.is_some(), self.on_open_change);
        let mut subs = el(&STYLES, "subs")
            .tag("ul")
            .on(div().id(id.clone()).role(Role::List).aria_label(t.label))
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
                [Some(format!("{label} , {}", state_word(state))), by, Some(meta.to_string())]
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
            let (kept, on) = (kept.clone(), on.clone());
            subs = subs.child(
                el(&STYLES, class)
                    .tag("li")
                    .attr("data-state", if opened { "open" } else { "closed" })
                    .element(DisclosureTrigger::new(OpenWith(Box::new(move |opening| {
                        (
                            lazy(move |window, cx| {
                                let forced = forced::take(Kind::new("button"));
                                let mut pressable = Pressable::new(row_id.clone(), name, forced);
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
                                    .child(
                                        el(&STYLES, "label")
                                            .tag("span")
                                            .text(label)
                                            .element(VisuallyHidden::new(format!(
                                                ", {}",
                                                state_word(state)
                                            ))),
                                    );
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
