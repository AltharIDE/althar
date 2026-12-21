//! `thread/Reasoning`: a thought, folded to a line that says what it is on while it thinks and how long it took once
//! it is over; and `Thinking`, the line that stands while nothing is said yet.
//!
//! The thought's words are the reading parts' `Markdown`, which takes no class of its consumer's yet: `.body
//! .words`' ink reaches it through the custom properties it reads and its size through its own style, but
//! `.words > *`'s closer paragraphs don't.

pub mod summary;

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _, Live},
    css::{El, Module, el},
    dom::Rhythm,
    forced::{self, Kind},
    foundations::{Icon, IconName},
    observe::{Observe as _, ObservePart as _},
    primitives::{Caret, Disclosure, DisclosureTrigger, Fold, OpenWith, Pressable},
};
use althar_kit_reads::markdown::Markdown;
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};

use crate::part::{IntoEl, lazy};
use summary::{heading_of, thought_summary};

static STYLES: Module = Module::new("thread/Reasoning/Reasoning.module.css");

/// The light passing over words: their copy, drawn by its style, never read, found or copied twice.
fn sheen(words: SharedString) -> El {
    el(&STYLES, "sheen")
        .tag("span")
        .attr("data-words", words)
        .attr("aria-hidden", "true")
}

/// The line that stands while the agent thinks and nothing is said yet: `thinking(id, None, None, false)`.
pub fn thinking(
    id: impl Into<ElementId>,
    doing: Option<SharedString>,
    took: Option<SharedString>,
    slow: bool,
) -> El {
    let t = words().kit.thread.reasoning;
    let doing = doing.unwrap_or(t.thinking.into());
    // Its own key: it comes in after a beat, which is kept from frame to frame by it.
    let id: ElementId = id.into();
    let mut thinking = el(&STYLES, "thinking")
        .id(id.clone())
        .on(div().id(id).role(Role::Status))
        .finish(|status| {
            status
                .aria(Aria {
                    live: Some(Live::Polite),
                    ..Aria::default()
                })
                .observe()
                .into_any_element()
        })
        .child(
            el(&STYLES, "shimmer")
                .tag("span")
                .text(doing.clone())
                .child(sheen(doing)),
        );
    if let Some(took) = took {
        thinking = thinking.child(
            el(&STYLES, "took")
                .tag("span")
                .attr("aria-hidden", "true")
                .text(took),
        );
    }
    if slow {
        thinking = thinking.child(el(&STYLES, "slow").tag("span").text(t.slow));
    }
    thinking
}

type OnOpenChange = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// A thought.
#[derive(IntoElement)]
pub struct Reasoning {
    id: ElementId,
    took: Option<SharedString>,
    source: Option<SharedString>,
    summary: Option<SharedString>,
    live: bool,
    children: Vec<AnyElement>,
    open: Option<bool>,
    default_open: bool,
    on_open_change: Option<OnOpenChange>,
}

impl Reasoning {
    pub fn new(id: impl Into<ElementId>) -> Reasoning {
        Reasoning {
            id: id.into(),
            took: None,
            source: None,
            summary: None,
            live: false,
            children: Vec::new(),
            open: None,
            default_open: false,
            on_open_change: None,
        }
    }

    pub fn took(mut self, took: impl Into<SharedString>) -> Reasoning {
        self.took = Some(took.into());
        self
    }

    /// What it thought, as markdown: what it opens to, and what its line is read from.
    pub fn source(mut self, source: impl Into<SharedString>) -> Reasoning {
        self.source = Some(source.into());
        self
    }

    /// What it was about, in place of what its source says.
    pub fn summary(mut self, summary: impl Into<SharedString>) -> Reasoning {
        self.summary = Some(summary.into());
        self
    }

    /// It is thinking now: its line says what it is on.
    pub fn live(mut self, live: bool) -> Reasoning {
        self.live = live;
        self
    }

    /// What it opens to, where it has no source.
    pub fn child(mut self, child: impl IntoElement) -> Reasoning {
        self.children.push(child.into_any_element());
        self
    }

    pub fn open(mut self, open: bool) -> Reasoning {
        self.open = Some(open);
        self
    }

    pub fn default_open(mut self, open: bool) -> Reasoning {
        self.default_open = open;
        self
    }

    pub fn on_open_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> Reasoning {
        self.on_open_change = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for Reasoning {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

/// What a thought keeps: open, where nothing outside says, and whether it has been seen thinking.
struct Kept {
    opened: bool,
    watched: bool,
}

impl IntoEl for Reasoning {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let t = words().kit.thread.reasoning;
        let id = self.id.clone();
        let (live, default_open) = (self.live, self.default_open);
        let kept = window.use_keyed_state((id.clone(), "reasoning"), cx, move |_, _| Kept {
            opened: default_open,
            watched: live,
        });
        // A thought seen thinking changes its line as it goes, by a fade; one read later is still.
        if live && !kept.read(cx).watched {
            kept.update(cx, |kept, _| kept.watched = true);
        }
        let watched = kept.read(cx).watched;
        let opened = self.open.unwrap_or(kept.read(cx).opened);
        let said = self.source.clone().unwrap_or_default();
        let about: SharedString = match (&self.summary, &self.source) {
            (Some(summary), _) => summary.clone(),
            (None, Some(source)) => thought_summary(source).into(),
            (None, None) => SharedString::default(),
        };
        let label: SharedString = match (live, self.took.as_ref().filter(|took| !took.is_empty())) {
            (true, _) => heading_of(&said).map_or(t.thinking.into(), Into::into),
            (false, Some(took)) => t.thought(took).into(),
            (false, None) => t.thought_briefly.into(),
        };
        let shows_about = !live && !about.is_empty();
        let name: SharedString = match shows_about {
            // As the web's button is named by what it holds: `.about::before`'s dot among it.
            true => format!("{label} ·{about}").into(),
            false => label.clone(),
        };

        let row_id: ElementId = (id.clone(), "row").into();
        let mut body = el(&STYLES, "body");
        body = match self.source {
            // `.body .words`: its ink through what the markdown reads, its size as its own.
            Some(source) => body
                .style("--t-1", "var(--t-3)")
                .style("--t-2", "var(--t-3)")
                .element(
                    Markdown::new((id.clone(), "words"), source)
                        .streaming(live)
                        .text_size(px(12.5)),
                ),
            None => self
                .children
                .into_iter()
                .fold(body, |body, child| body.element(child)),
        };
        let (controlled, on) = (self.open, self.on_open_change);
        el(&STYLES, "reasoning")
            .attr("data-rhythm", Rhythm::Fold.name())
            .attr("data-state", if opened { "open" } else { "closed" })
            .when(live, |reasoning| reasoning.attr("data-live", "true"))
            .element(DisclosureTrigger::new(OpenWith(Box::new(move |opening| {
                (
                    lazy(move |window, cx| {
                        let forced = forced::take(Kind::new("button"));
                        let mut pressable = Pressable::new(row_id.clone(), name, forced);
                        pressable.focus = Some(opening.focus);
                        pressable.expanded = opening.expanded;
                        let (root, pointer) = pressable.build(window, cx);
                        let mut says = el(&STYLES, "label")
                            .tag("span")
                            .when(live, |label| label.class(&STYLES, "shimmer"))
                            // Watched, a new label fades in: keyed by what it says, as the web's is
                            // (`key={live ? `on:${label}` : 'done'}`), and named as the web's capture names it.
                            .when(watched, |says| {
                                let key: SharedString = match live {
                                    true => format!("on:{label}").into(),
                                    false => "done".into(),
                                };
                                says.class(&STYLES, "relabelled")
                                    .id(key)
                                    .on(div().id("label"))
                                    .finish(|label| label.part("label").into_any_element())
                            })
                            .text(label.clone());
                        if live {
                            says = says.child(sheen(label));
                        }
                        let mut row = el(&STYLES, "row")
                            .tag("button")
                            .id(row_id)
                            .pointer(pointer)
                            .on(root)
                            // A button is as wide as what it holds, where a block would fill its line: the row
                            // it is drawn in lets it be.
                            .finish(|row| div().flex().child(row.observe()).into_any_element())
                            .child(
                                El::new()
                                    .tag("svg")
                                    .styling(Icon::new(IconName::Think).size(12.)),
                            )
                            .child(says);
                        if shows_about {
                            row = row.child(
                                el(&STYLES, "about")
                                    .tag("span")
                                    .when(watched, |about| about.class(&STYLES, "relabelled"))
                                    .text(about),
                            );
                        }
                        row.element(Caret::new().open(opened))
                    })
                    .into_any_element(),
                    true,
                )
            }))))
            .element(Fold::new().child(body))
            .on(div().id((id.clone(), "reasoning")))
            .finish(move |host| {
                Disclosure::new(id)
                    .open(opened)
                    .busy(live)
                    .on_open_change(move |next, window, cx| {
                        if controlled.is_none() {
                            kept.update(cx, |kept, _| kept.opened = next);
                        }
                        if let Some(on) = &on {
                            on(next, window, cx);
                        }
                    })
                    .child(host)
                    .into_any_element()
            })
    }
}
