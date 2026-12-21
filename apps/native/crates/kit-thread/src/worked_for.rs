//! `thread/WorkedFor`: a turn's work. While the turn runs: one quiet header, how long it has worked, a hairline under
//! it; under that, what the agent has said on the way, in its own words, and one quiet line for what it is doing
//! now, replaced in place as it moves on, never a list. Once it answers, or ends, all of it folds away under the
//! header, which says how long it worked and opens to every step, thought and word of it.
//!
//! The header's chevron turns a quarter as it opens, over `--fold`, on the web; the engine draws no turn, so here it
//! is the icon's own picture, pointing along or down.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _},
    css::{El, Module, el},
    dom::Rhythm,
    forced::{self, Kind},
    foundations::{Icon, IconName},
    observe::{Observe as _, ObservePart as _},
    primitives::{Disclosure, DisclosureTrigger, Fold, OpenWith, Pressable, Unfold},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce,
    SharedString, Window, div, prelude::FluentBuilder as _,
};

use crate::part::{Held, IntoEl, holding, lazy};

static STYLES: Module = Module::new("thread/WorkedFor/WorkedFor.module.css");

type OnOpenChange = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// A turn's work, under one header.
#[derive(IntoElement)]
pub struct WorkedFor {
    id: ElementId,
    took: SharedString,
    most: Option<SharedString>,
    spent: Vec<SharedString>,
    live: bool,
    said: Vec<Held>,
    now: Vec<Held>,
    children: Option<Vec<Held>>,
    open: Option<bool>,
    default_open: bool,
    on_open_change: Option<OnOpenChange>,
}

impl WorkedFor {
    /// A turn's work, and how long it took, or has taken so far.
    pub fn new(id: impl Into<ElementId>, took: impl Into<SharedString>) -> WorkedFor {
        WorkedFor {
            id: id.into(),
            took: took.into(),
            most: None,
            spent: Vec::new(),
            live: false,
            said: Vec::new(),
            now: Vec::new(),
            children: None,
            open: None,
            default_open: false,
            on_open_change: None,
        }
    }

    /// Once it is over, the part of its time that took most, where one did.
    pub fn most(mut self, most: impl Into<SharedString>) -> WorkedFor {
        self.most = Some(most.into());
        self
    }

    /// Once it is over, where all its time went, a few words each, what opening it shows first.
    pub fn spent(mut self, spent: Vec<SharedString>) -> WorkedFor {
        self.spent = spent;
        self
    }

    /// The turn is at work: its header counts, and under it stand what it has said on the way and what it is doing.
    pub fn live(mut self, live: bool) -> WorkedFor {
        self.live = live;
        self
    }

    /// While it works: what it has said on the way, in order.
    pub fn said(mut self, said: impl IntoIterator<Item = Held>) -> WorkedFor {
        self.said.extend(said);
        self
    }

    /// While it works: what it is doing now, one line that changes in place ([`WorkNow`]).
    pub fn now(mut self, now: impl IntoIterator<Item = Held>) -> WorkedFor {
        self.now.extend(now);
        self
    }

    /// Everything it did, in order: what the header opens to. Without it, the header doesn't open.
    pub fn held(mut self, held: impl IntoIterator<Item = Held>) -> WorkedFor {
        self.children.get_or_insert_default().extend(held);
        self
    }

    pub fn open(mut self, open: bool) -> WorkedFor {
        self.open = Some(open);
        self
    }

    pub fn default_open(mut self, open: bool) -> WorkedFor {
        self.default_open = open;
        self
    }

    pub fn on_open_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> WorkedFor {
        self.on_open_change = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for WorkedFor {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

/// What a turn's work keeps: open, where nothing outside says, and whether it was at work as last drawn.
struct Kept {
    opened: bool,
    was_live: bool,
}

impl IntoEl for WorkedFor {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let t = words().kit.thread.worked_for;
        let id = self.id.clone();
        let (live, default_open) = (self.live, self.default_open);
        let kept = window.use_keyed_state((id.clone(), "worked-for"), cx, move |_, _| Kept {
            opened: default_open,
            was_live: live,
        });
        // Its work folds as it ends, opened to watch it or not; once over, it opens again on a click.
        let ended = kept.read(cx).was_live && !live;
        let mut opened = self.open.unwrap_or(kept.read(cx).opened);
        if ended && opened {
            opened = false;
            if let Some(on) = &self.on_open_change {
                on(false, window, cx);
            }
        }
        if ended || kept.read(cx).was_live != live {
            kept.update(cx, |kept, _| {
                kept.was_live = live;
                if ended {
                    kept.opened = false;
                }
            });
        }

        let spent = (!live && !self.spent.is_empty()).then_some(self.spent);
        let opens = self.children.is_some() || spent.is_some();
        let took: SharedString = if live {
            t.working(&self.took).into()
        } else {
            t.took(&self.took).into()
        };
        let most = self.most.filter(|_| !live);
        let name: SharedString = match &most {
            Some(most) => format!("{took} · {most}").into(),
            None => took.clone(),
        };
        let head = move |head: El| {
            let mut head = head.child(el(&STYLES, "took").tag("span").text(took));
            if let Some(most) = most {
                head = head.child(el(&STYLES, "most").tag("span").text(format!("· {most}")));
            }
            if opens {
                head = head.child(
                    el(&STYLES, "chevron").tag("svg").styling(
                        Icon::new(if opened {
                            IconName::ChevronD
                        } else {
                            IconName::Chevron
                        })
                        .size(10.),
                    ),
                );
            }
            head
        };
        let showing = !self.said.is_empty() || !self.now.is_empty();
        // Opened, every step shows, these among them; so they fold away while it is.
        let going = Unfold::new((id.clone(), "going"), live && showing && !opened)
            .child(holding(holding(el(&STYLES, "live"), self.said), self.now));
        let worked = el(&STYLES, "worked")
            .attr("data-rhythm", Rhythm::Fold.name())
            .attr("data-state", if opened { "open" } else { "closed" })
            .when(live, |worked| worked.attr("data-live", "true"));
        if !opens {
            return worked
                .child(
                    head(el(&STYLES, "head"))
                        .on(div().id((id.clone(), "head")))
                        .finish(move |head| {
                            head.aria(Aria {
                                busy: live,
                                ..Aria::default()
                            })
                            .into_any_element()
                        }),
                )
                .element(going);
        }
        let head_id: ElementId = (id.clone(), "head").into();
        let mut trail = el(&STYLES, "trail");
        if let Some(spent) = spent {
            trail = trail.child(el(&STYLES, "spent").tag("p").text(spent.join(" · ")));
        }
        trail = holding(trail, self.children.unwrap_or_default());
        let (controlled, on) = (self.open, self.on_open_change);
        worked
            .element(DisclosureTrigger::new(OpenWith(Box::new(move |opening| {
                (
                    lazy(move |window, cx| {
                        let forced = forced::take(Kind::new("button"));
                        let mut pressable = Pressable::new(head_id.clone(), name, forced);
                        pressable.focus = Some(opening.focus);
                        pressable.expanded = opening.expanded;
                        let (root, pointer) = pressable.build(window, cx);
                        head(el(&STYLES, "head").tag("button"))
                            .id(head_id)
                            .pointer(pointer)
                            .on(root)
                            // `aria-busy` on a button isn't a state a screen reader gets from the web's; the row
                            // of a turn at work says it where it is no button.
                            .finish(|head| head.observe().into_any_element())
                    })
                    .into_any_element(),
                    true,
                )
            }))))
            .element(Fold::new().bleed(false).child(trail))
            .element(going)
            .on(div().id((id.clone(), "worked")))
            .finish(move |host| {
                Disclosure::new(id)
                    .open(opened)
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

/// What goes on now, its words shimmering: a light passes over them while it does. It comes in by a fade.
pub fn shimmer(words: impl Into<SharedString>) -> El {
    let words: SharedString = words.into();
    el(&STYLES, "doing")
        .tag("span")
        // Named, as the web's capture names what fades in.
        .id("doing")
        .on(div().id("doing"))
        .finish(|doing| doing.part("doing").into_any_element())
        .text(words.clone())
        // The light passing over them: their copy, drawn by its style, never read, found or copied twice.
        .child(
            el(&STYLES, "sheen")
                .tag("span")
                .attr("data-words", words)
                .attr("aria-hidden", "true"),
        )
}

/// What a turn is doing now, under what it has said: one quiet line, its words shimmering, replaced in place by the
/// next step, never kept. `icon` is what kind of step it is, as its row in the work shows it; none for thinking.
pub fn work_now(icon: Option<IconName>, words: impl Into<SharedString>) -> El {
    let words: SharedString = words.into();
    let mut now = el(&STYLES, "now").tag("p").attr("title", words.clone());
    if let Some(icon) = icon {
        now = now.child(
            el(&STYLES, "icon")
                .tag("svg")
                .styling(Icon::new(icon).size(12.)),
        );
    }
    now.child(shimmer(words))
}

#[cfg(test)]
mod part_tests {
    use std::time::Duration;

    use gpui_kit::IntoElement as _;

    use super::shimmer;
    use crate::flow_test::{after, app, open};

    /// What it is doing now comes in by a fade, and is named for the motion capture as the web names it.
    #[test]
    fn what_it_is_doing_now_fades_in_by_name() {
        let mut app = app();
        let cx = open(&mut app, |_, _| shimmer("Thinking").into_any_element());
        let doing = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, _| althar_kit::observe::parts(window))
                .into_iter()
                .find(|part| part.name == "doing")
        };
        let first = doing(cx).expect("the part, named");
        assert!(first.opacity < 1., "it starts faint: {}", first.opacity);
        after(Duration::from_millis(600), cx);
        assert_eq!(doing(cx).expect("the part").opacity, 1.);
    }
}
