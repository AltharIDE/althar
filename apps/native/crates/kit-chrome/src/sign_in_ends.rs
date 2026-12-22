//! `chrome/SignInEnds`: an agent's sign-in ends within its last days, or has just ended. The one warning Althar raises
//! about it, in the window's bar beside an update's line, never a banner. It says whose and when, signs in again where
//! that is fixed, and can be put aside: it isn't raised again for the same sign-in. Only the soonest shows; nothing
//! shows while every sign-in is far from its end.
//!
//! Drawn from `SignInEnds.module.css`: the long line and the short one are both there, as the web's are, the window's
//! width showing one; each says the long line as its `title`, which GPUI has no native tooltip to show.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _, Live},
    css::{Module, el},
    foundations::{Icon, IconName},
    observe::Observe as _,
    primitives::{IconButton, IconButtonSize, LinkButton},
};
use althar_words::{types::SignInEndsText, words};
use gpui_kit::{
    App, ElementId, InteractiveElement, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::offline::SIZE;

static STYLES: Module = Module::new("chrome/SignInEnds/SignInEnds.module.css");

/// `.says { max-width: 52ch }`.
const SAYS_CH: f32 = 52.;

/// The words SignInEnds says, each in place of the kit's where given (`text`). The sentences that take whose and when
/// are the kit's.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SignInEndsWords {
    /// The line once it has ended, whole.
    pub ended: Option<SharedString>,
    pub ended_short: Option<SharedString>,
    pub sign_in: Option<SharedString>,
    pub dismiss: Option<SharedString>,
}

struct Said {
    says: SharedString,
    short: SharedString,
    sign_in: SharedString,
    dismiss: SharedString,
}

impl SignInEndsWords {
    fn over(&self, kit: &SignInEndsText, whose: &str, when: Option<&str>) -> Said {
        let (says, short) = match when {
            None => (
                (self.ended.clone()).unwrap_or_else(|| kit.ended(whose).into()),
                self.ended_short.clone().unwrap_or(kit.ended_short.into()),
            ),
            Some(when) => (kit.ends(whose, when).into(), kit.ends_short(when).into()),
        };
        Said {
            says,
            short,
            sign_in: self.sign_in.clone().unwrap_or(kit.sign_in.into()),
            dismiss: self.dismiss.clone().unwrap_or(kit.dismiss.into()),
        }
    }
}

/// What a story's JSON gives SignInEnds, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SignInEndsProps {
    /// Whose sign-in: the agent, with its account where it has several, Claude Code (work).
    pub whose: SharedString,
    /// When it ends, as the person reads it: Mon 14:00. Left out once it has ended.
    pub when: Option<SharedString>,
    pub text: SignInEndsWords,
}

type Press = Rc<dyn Fn(&mut Window, &mut App)>;

/// Whose sign-in ends and when, then what to do about it: `SignInEnds::new("sign-in", "Claude Code")
/// .when("Mon 14:00").on_sign_in(…).on_dismiss(…)`. A live status (`<output>`), read out as it appears; it comes in
/// from the bar's end.
#[derive(IntoElement)]
pub struct SignInEnds {
    id: ElementId,
    props: SignInEndsProps,
    /// Opens the agent's sign-in, started, where it is fixed.
    on_sign_in: Option<Press>,
    /// Puts the warning aside for this sign-in.
    on_dismiss: Option<Press>,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl SignInEnds {
    pub fn new(id: impl Into<ElementId>, whose: impl Into<SharedString>) -> SignInEnds {
        SignInEnds {
            id: id.into(),
            props: SignInEndsProps {
                whose: whose.into(),
                ..SignInEndsProps::default()
            },
            on_sign_in: None,
            on_dismiss: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn props(mut self, props: SignInEndsProps) -> SignInEnds {
        self.props = props;
        self
    }

    pub fn when(mut self, when: impl Into<SharedString>) -> SignInEnds {
        self.props.when = Some(when.into());
        self
    }

    pub fn text(mut self, text: SignInEndsWords) -> SignInEnds {
        self.props.text = text;
        self
    }

    pub fn on_sign_in(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SignInEnds {
        self.on_sign_in = Some(Rc::new(on));
        self
    }

    pub fn on_dismiss(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SignInEnds {
        self.on_dismiss = Some(Rc::new(on));
        self
    }
}

impl Styled for SignInEnds {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for SignInEnds {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let props = self.props;
        let said = props.text.over(
            &words().kit.chrome.sign_in_ends,
            &props.whose,
            props.when.as_deref(),
        );
        let (on_sign_in, on_dismiss) = (self.on_sign_in, self.on_dismiss);
        // `.says { max-width: 52ch }`: the engine doesn't read `ch` yet, so the width of the line's "0" is measured
        // here and the long line's limit set on it.
        let ch = {
            let font = window.text_style().font();
            let system = window.text_system();
            let font = system.resolve_font(&font);
            system.ch_advance(font, px(SIZE)).unwrap_or(px(SIZE / 2.))
        };
        // `<output className={s.line}>`: a live status, read out as it appears, which arrives from the bar's end.
        el(&STYLES, "line")
            .tag("output")
            .id(self.id.clone())
            .on(div().id(self.id.clone()).role(Role::Status))
            .finish(|line| {
                line.aria(Aria {
                    live: Some(Live::Polite),
                    ..Aria::default()
                })
                .observe()
                .into_any_element()
            })
            .refine(&self.style)
            .child(
                el(&STYLES, "icon")
                    .tag("svg")
                    .styling(Icon::new(IconName::Clock).size(12.)),
            )
            // One of the two shows, by the window's width (`@media (max-width: 1100px)`): the long names whose; the
            // short leaves that to its `title`, which both say.
            .child(
                el(&STYLES, "says")
                    .tag("span")
                    .style("max-width", format!("{}px", f32::from(ch) * SAYS_CH))
                    .attr("title", said.says.clone())
                    .text(said.says.clone()),
            )
            .child(
                el(&STYLES, "short")
                    .tag("span")
                    .attr("title", said.says)
                    .text(said.short),
            )
            .element(
                LinkButton::new((self.id.clone(), "sign-in"), said.sign_in)
                    .when_some(on_sign_in, |link, on| {
                        link.on_click(move |_, window, cx| on(window, cx))
                    }),
            )
            // `className={s.dismiss}`: `margin-inline-start: -4px`, set on the IconButton itself, which takes no class
            // of a consumer's yet (a `button`'s defaults over it would move its glyph).
            .element(
                IconButton::new((self.id, "dismiss"), IconName::Close, said.dismiss)
                    .size(IconButtonSize::Small)
                    .ml(px(-4.))
                    .when_some(on_dismiss, |button, on| {
                        button.on_click(move |_, window, cx| on(window, cx))
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use althar_tokens as tokens;
    use gpui_kit::{AnyElement, IntoElement, Role};

    use super::*;
    use crate::offline::harness::{self, Count};

    fn line(
        signs_in: &Count,
        dismissed: &Count,
    ) -> impl Fn(&mut Window, &mut App) -> AnyElement + use<> {
        let (signs_in, dismissed) = (signs_in.clone(), dismissed.clone());
        move |_, _| {
            let (signs_in, dismissed) = (signs_in.clone(), dismissed.clone());
            SignInEnds::new("sign-in", "Claude Code")
                .when("Mon 14:00")
                .on_sign_in(move |_, _| signs_in.bump())
                .on_dismiss(move |_, _| dismissed.bump())
                .into_any_element()
        }
    }

    /// `SignsInAgain`: whose and when, and Sign in again signs in.
    #[test]
    fn signs_in_again() {
        let mut app = harness::app();
        let (signs_in, dismissed) = (Count::default(), Count::default());
        let cx = harness::open(&mut app, line(&signs_in, &dismissed));
        harness::after(tokens::ENTER, cx);
        // The test window is wider than 1100px: the long line, naming whose.
        let texts = harness::texts(cx);
        assert_eq!(texts[0], "Claude Code’s sign-in ends by Mon 14:00");
        let sign_in = harness::node(cx, Role::Button, "Sign in again");
        harness::click(harness::middle(&sign_in), cx);
        assert_eq!((signs_in.get(), dismissed.get()), (1, 0));
    }

    /// `PutAside`: Dismiss puts it aside.
    #[test]
    fn puts_it_aside() {
        let mut app = harness::app();
        let (signs_in, dismissed) = (Count::default(), Count::default());
        let cx = harness::open(&mut app, line(&signs_in, &dismissed));
        harness::after(tokens::ENTER, cx);
        let dismiss = harness::node(cx, Role::Button, "Dismiss");
        harness::click(harness::middle(&dismiss), cx);
        assert_eq!((signs_in.get(), dismissed.get()), (0, 1));
    }

    /// Once it has ended, it says so, with no time.
    #[test]
    fn says_when_it_has_ended() {
        let said =
            SignInEndsWords::default().over(&words().kit.chrome.sign_in_ends, "Claude Code", None);
        assert_eq!(said.says.as_ref(), "Claude Code’s sign-in has ended");
        assert_eq!(said.short.as_ref(), "Sign-in has ended");
    }
}
