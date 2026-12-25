//! `thread/Turn`: the agent's turn, one name for the whole of it, then whatever it holds; and `Prose`, a paragraph of
//! what the agent said.

use std::rc::Rc;

use althar_kit::{
    control,
    css::{self, El, Module, State, el, kept::Latest},
    forced::{self, Kind},
    motion::Transform,
    observe::ObservePart as _,
    primitives::{ActionButton, CopyButton, CopyText, Model, ModelInfo},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, InteractiveElement as _, IntoElement, ParentElement,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled,
    Window, div, prelude::FluentBuilder as _,
};

use althar_kit::foundations::IconName;

use crate::part::{Held, IntoEl, Landing, holding, lazy, rising};

static STYLES: Module = Module::new("thread/Turn/Turn.module.css");

/// Who speaks: a model, or a voice that is not one, like the coordinator, with its mark where it has one.
pub enum Speaker {
    Model(ModelInfo),
    Voice {
        voice: SharedString,
        mark: Option<AnyElement>,
    },
}

type OnQuote = Rc<dyn Fn(&mut Window, &mut App)>;

/// The agent's turn: one name for the whole turn, then whatever it holds. Its actions row, when it has Copy, Quote
/// or a note, waits for the turn to be hovered or reached by keyboard.
#[derive(IntoElement)]
pub struct Turn {
    id: ElementId,
    speaker: Speaker,
    at: Option<SharedString>,
    children: Vec<Held>,
    landing: Landing,
    meta: Option<AnyElement>,
    copy: Option<SharedString>,
    on_quote: Option<OnQuote>,
    bare: bool,
    focus: Option<FocusHandle>,
    style: StyleRefinement,
}

impl Turn {
    /// Can be given focus, as the block a search found is; no Tab stops at it.
    pub fn focus(mut self, focus: FocusHandle) -> Turn {
        self.focus = Some(focus);
        self
    }

    pub fn new(id: impl Into<ElementId>, speaker: Speaker) -> Turn {
        Turn {
            id: id.into(),
            speaker,
            at: None,
            children: Vec::new(),
            landing: Landing::default(),
            meta: None,
            copy: None,
            on_quote: None,
            bare: false,
            focus: None,
            style: StyleRefinement::default(),
        }
    }

    /// A model's turn.
    pub fn model(id: impl Into<ElementId>, model: ModelInfo) -> Turn {
        Turn::new(id, Speaker::Model(model))
    }

    /// The turn of a voice that is not a model.
    pub fn voice(id: impl Into<ElementId>, voice: impl Into<SharedString>) -> Turn {
        Turn::new(
            id,
            Speaker::Voice {
                voice: voice.into(),
                mark: None,
            },
        )
    }

    /// The voice's mark, before its name.
    pub fn mark(mut self, mark: impl IntoElement) -> Turn {
        if let Speaker::Voice { mark: slot, .. } = &mut self.speaker {
            *slot = Some(mark.into_any_element());
        }
        self
    }

    pub fn at(mut self, at: impl Into<SharedString>) -> Turn {
        self.at = Some(at.into());
        self
    }

    /// The quiet note at the end of the actions row: tokens, time.
    pub fn meta(mut self, meta: impl IntoElement) -> Turn {
        self.meta = Some(meta.into_any_element());
        self
    }

    /// The text Copy puts on the clipboard. Without it, there is no Copy.
    pub fn copy(mut self, copy: impl Into<SharedString>) -> Turn {
        self.copy = Some(copy.into());
        self
    }

    /// Quote the turn into the composer. Without it, there is no Quote.
    pub fn on_quote(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Turn {
        self.on_quote = Some(Rc::new(on));
        self
    }

    /// No name line: a continuation of the turn above.
    pub fn bare(mut self, bare: bool) -> Turn {
        self.bare = bare;
        self
    }

    /// Its accessible name: who speaks.
    fn name(&self) -> SharedString {
        match &self.speaker {
            Speaker::Model(model) => model.name.clone(),
            Speaker::Voice { voice, .. } => voice.clone(),
        }
    }
}

impl Turn {
    /// A part of the flow it holds, which its spacing reads.
    pub fn part(mut self, part: El) -> Turn {
        self.children.push(Held::El(part));
        self
    }

    /// What it holds, each part of which rises into its place where it comes in later.
    pub fn landing(mut self, landing: Landing) -> Turn {
        self.landing = landing;
        self
    }

    pub fn held(mut self, held: impl IntoIterator<Item = Held>) -> Turn {
        self.children.extend(held);
        self
    }
}

impl ParentElement for Turn {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements.into_iter().map(Held::Any));
    }
}

impl Styled for Turn {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Turn {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

/// The row of what can be done with a turn: Copy, Quote where it can be, and the note at its end.
fn actions_of(
    id: &ElementId,
    copy: Option<SharedString>,
    quotes: bool,
    on_quote: &Latest<Option<OnQuote>>,
    meta: Option<AnyElement>,
) -> El {
    let t = words().kit.thread.turn;
    let mut actions = el(&STYLES, "actions")
        .attr("data-turn-actions", "")
        .on(div().id((id.clone(), "actions")))
        .finish(|actions| actions.part("actions").into_any_element());
    if let Some(copy) = copy {
        let text = t.copy.map_or_else(CopyText::default, |copy| CopyText {
            copy: copy.copy.map(Into::into),
            copied: copy.copied.map(Into::into),
            failed: copy.failed.map(Into::into),
        });
        // Copy, and beside it the live region the web says its result through: empty, and an item of the row.
        actions = actions
            .element(CopyButton::new((id.clone(), "copy"), copy).text(text))
            .child(El::new().tag("span"));
    }
    if quotes {
        let on_quote = on_quote.clone();
        let quote: ElementId = (id.clone(), "quote").into();
        actions = actions.element(lazy(move |_, _| {
            ActionButton::new(quote, t.quote)
                .icon(IconName::Quote)
                .on_click(move |_, window, cx| {
                    if let Some(on_quote) = on_quote.get() {
                        on_quote(window, cx);
                    }
                })
        }));
    }
    if let Some(meta) = meta {
        actions = actions.child(el(&STYLES, "meta").tag("span").element(meta));
    }
    actions
}

impl IntoEl for Turn {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let name = self.name();
        let id = self.id.clone();
        // A story's forced hover, which shows its actions as the pointer over it does.
        let forced = forced::take(Kind::new("article").attr("aria-label", &name));
        if let Some(focus) = &self.focus {
            althar_kit::text::selection::words_in(focus, cx);
        }
        // Found by a search, it has the focus, and shows it where a key took the person there.
        let ringed = (self.focus.as_ref())
            .is_some_and(|focus| focus.is_focused(window) && control::focus_shows(window));
        let mut turn = el(&STYLES, "turn")
            .tag("article")
            .when(ringed, |turn| turn.state(State::FocusVisible, true))
            .when(forced.hover, |turn| turn.state(State::Hover, true))
            .attr("data-arrivals", "")
            .attr("data-turn", "")
            .on(div()
                .id(self.id)
                .role(Role::Article)
                .aria_label(name)
                .when_some(self.focus, |turn, focus| {
                    turn.track_focus(&focus.tab_stop(false))
                }))
            .observed()
            .refine(&self.style);
        if !self.bare {
            let who = match self.speaker {
                // `.model` is a flex row of its own, which the element it is drawn as would otherwise lay out as a block.
                Speaker::Model(model) => el(&STYLES, "agent")
                    .style("display", "inline-flex")
                    .styling(Model::new((id.clone(), "model"), model).strong(true)),
                Speaker::Voice { voice, mark } => {
                    let who = match mark {
                        Some(mark) => el(&STYLES, "who marked").tag("span").element(mark),
                        None => el(&STYLES, "who").tag("span"),
                    };
                    who.text(voice)
                }
            };
            let mut head = el(&STYLES, "head").tag("header").child(who);
            if let Some(at) = self.at {
                head = head.child(el(&STYLES, "at").tag("span").text(at));
            }
            turn = turn.child(head);
        }
        turn = holding(turn, self.children);
        let acts = self.copy.is_some() || self.on_quote.is_some() || self.meta.is_some();
        let mut rise = Transform::NONE;
        if !self.landing.is_empty() {
            let landed;
            (landed, rise) = self.landing.landed(&id, acts, window, cx);
            turn = holding(turn, landed);
        }
        if acts {
            let quotes = self.on_quote.is_some();
            let quote = Latest::of((id.clone(), "on-quote"), self.on_quote, window, cx);
            let actions = {
                let (id, copy) = (id.clone(), self.copy.clone());
                move |meta| actions_of(&id, copy.clone(), quotes, &quote, meta)
            };
            turn = match self.meta {
                Some(meta) => turn.child(rising(actions(Some(meta)), rise)),
                None if !rise.is_none() => turn.child(rising(actions(None), rise)),
                // Drawn alone as they come and go with the pointer over the turn, and not all it says with them.
                None => turn.element_like(
                    el(&STYLES, "actions").attr("data-turn-actions", ""),
                    css::kept((id, "actions-kept"), (self.copy, quotes), move |_, _| {
                        actions(None)
                    }),
                ),
            };
        }
        turn
    }
}

/// A paragraph of what the agent said: `prose(false)` then its words and what sits among them.
pub fn prose(dim: bool) -> El {
    el(&STYLES, if dim { "prose dim" } else { "prose" })
        .tag("p")
        .attr("data-thread-preview", "")
}

#[cfg(test)]
mod window_tests {
    use gpui_kit::{IntoElement as _, ParentElement as _, Role, Styled as _, div, px};

    use super::{Turn, prose};
    use crate::flow_test::{Count, app, named, names, open, opus, press, says};

    #[test]
    fn a_turn_is_an_article_named_by_who_speaks() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(600.))
                .child(
                    Turn::model("turn", opus())
                        .at("2h ago")
                        .part(prose(false).text("Tests and lint pass.")),
                )
                .into_any_element()
        });
        assert!(named(Role::Article, "Claude Opus 5", cx).is_some());
        assert!(says("2h ago", cx));
        assert!(says("Tests and lint pass.", cx));
        // With nothing to copy or quote, it has no actions.
        assert!(names(Role::Button, cx).is_empty());
    }

    #[test]
    fn a_bare_turn_has_no_name_line() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(600.))
                .child(
                    Turn::voice("turn", "Coordinator")
                        .bare(true)
                        .at("2h ago")
                        .part(prose(false).text("It starts when the count runs out.")),
                )
                .into_any_element()
        });
        assert!(named(Role::Article, "Coordinator", cx).is_some());
        assert!(!says("2h ago", cx));
    }

    #[test]
    fn quote_tells_the_host() {
        let mut app = app();
        let quoted = Count::default();
        let cx = open(&mut app, {
            let quoted = quoted.clone();
            move |_, _| {
                let quoted = quoted.clone();
                div()
                    .w(px(600.))
                    .child(
                        Turn::model("turn", opus())
                            .copy("Done.")
                            .on_quote(move |_, _| quoted.bump())
                            .part(prose(false).text("Done.")),
                    )
                    .into_any_element()
            }
        });
        assert_eq!(names(Role::Button, cx), ["Copy", "Quote"]);
        press(Role::Button, "Quote", cx);
        assert_eq!(quoted.get(), 1);
    }
}
