//! `primitives/Problem`: something that failed, said where it failed.

use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, StyleRefinement, Styled, Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{
    aria::{Aria, AriaExt, Live},
    css::{El, Module, el},
    foundations::{Icon, IconName},
    observe::Observe,
};

static STYLES: Module = Module::new("primitives/Problem/Problem.module.css");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProblemSize {
    #[default]
    Default,
    /// In a row, a card or under a field.
    Small,
}

/// What a story's JSON gives a problem beside its words and its fix.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProblemProps {
    pub size: ProblemSize,
    /// Standing on its own, where it is the only thing to say: on a faint wash of the danger colour.
    pub banner: bool,
}

/// Something that failed, said where it failed: a mark and the words in the danger colour, so it reads as an error by
/// its shape as well as its colour, and what fixes it beside them. Announced as it appears (`role="alert"`, which is
/// assertive).
///
/// Drawn from its module: its words are the kit's inline text, broken as `text-wrap: pretty` breaks them, and a long
/// path breaks anywhere rather than running past the edge (`overflow-wrap: anywhere`).
#[derive(IntoElement)]
pub struct Problem {
    id: ElementId,
    words: ProblemWords,
    action: Option<AnyElement>,
    props: ProblemProps,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl Problem {
    /// What went wrong, in plain words: "Claude Code is signed out.", not "Authentication required".
    pub fn new(id: impl Into<ElementId>, words: impl Into<ProblemWords>) -> Problem {
        Problem {
            id: id.into(),
            words: words.into(),
            action: None,
            props: ProblemProps::default(),
            style: StyleRefinement::default(),
        }
    }

    pub fn props(mut self, props: ProblemProps) -> Problem {
        self.props = props;
        self
    }

    pub fn size(mut self, size: ProblemSize) -> Problem {
        self.props.size = size;
        self
    }

    pub fn banner(mut self, banner: bool) -> Problem {
        self.props.banner = banner;
        self
    }

    /// What fixes it, beside the words: Sign in again, Try again, Choose another folder.
    pub fn action(mut self, action: impl IntoElement) -> Problem {
        self.action = Some(action.into_any_element());
        self
    }
}

impl Styled for Problem {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Problem {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let small = self.props.size == ProblemSize::Small;
        let mark = if small { 12. } else { 13. };
        // `<span className={s.words}>{children}</span>`: words in the line the module sets, or what a consumer drew.
        let words = el(&STYLES, "words").tag("span");
        let words = match self.words {
            ProblemWords::Said(said) => words.text(said),
            ProblemWords::Held(held) => words.child(*held),
            ProblemWords::Drawn(drawn) => words.element(drawn),
        };
        el(&STYLES, "problem")
            .tag("p")
            .when(small, |problem| problem.class(&STYLES, "small"))
            .when(self.props.banner, |problem| {
                problem.class(&STYLES, "banner")
            })
            .on(div().id(self.id).role(Role::Alert))
            .finish(|problem| {
                problem
                    .aria(Aria {
                        live: Some(Live::Assertive),
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
            })
            .refine(&self.style)
            .child(
                el(&STYLES, "mark")
                    .tag("svg")
                    .styling(Icon::new(IconName::Problem).size(mark)),
            )
            .child(words)
            .when_some(self.action, |problem, action| {
                problem.child(el(&STYLES, "action").tag("span").element(action))
            })
    }
}

/// What a problem says: words, set in its line and broken as its module breaks them, or what a consumer drew in
/// their place (words with a name set apart among them).
pub enum ProblemWords {
    Said(SharedString),
    /// An element of a consumer's module among the problem's own, as the web's `children` are (`<span class="clamp">`).
    Held(Box<El>),
    Drawn(AnyElement),
}

impl From<El> for ProblemWords {
    fn from(words: El) -> ProblemWords {
        ProblemWords::Held(Box::new(words))
    }
}

impl From<SharedString> for ProblemWords {
    fn from(words: SharedString) -> ProblemWords {
        ProblemWords::Said(words)
    }
}

impl From<String> for ProblemWords {
    fn from(words: String) -> ProblemWords {
        ProblemWords::Said(words.into())
    }
}

impl From<&'static str> for ProblemWords {
    fn from(words: &'static str) -> ProblemWords {
        ProblemWords::Said(words.into())
    }
}

impl From<AnyElement> for ProblemWords {
    fn from(words: AnyElement) -> ProblemWords {
        ProblemWords::Drawn(words)
    }
}

impl From<crate::text::inline::Inline> for ProblemWords {
    fn from(words: crate::text::inline::Inline) -> ProblemWords {
        ProblemWords::Drawn(words.into_any_element())
    }
}

impl From<gpui_kit::Div> for ProblemWords {
    fn from(words: gpui_kit::Div) -> ProblemWords {
        ProblemWords::Drawn(words.into_any_element())
    }
}
