//! `primitives/Ask`: something that waits on a person: a permission or a graph change beyond what the run was given,
//! as a card in the thread, or a call on the home. Violet, like every ask. Once answered it folds to one line saying
//! what was said ([`AskAnswered`]), with Undo when the consumer can take the answer back.
//!
//! The line settles in from 4px above as it fades in, over `--slow` on `--ease`; with reduced motion it is simply
//! there.

use std::{rc::Rc, time::Instant};

use althar_tokens as tokens;
use althar_words::words;
use gpui_kit::{
    AnyElement, App, Div, ElementId, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Refineable, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    StyleRefinement, Styled, Window, div, point, prelude::FluentBuilder as _, px,
};

use crate::primitives::handlers::Then;
use crate::{
    ActiveTheme,
    control::{FOCUS_OFFSET, edge, focus_handle, focus_ring},
    css::{self, El},
    dom::focus_quietly::focus_quietly,
    fonts::Family,
    foundations::{Icon, IconName},
    motion::{Moved, Timing, mix, now, reduced_motion},
    observe::{self, DomSaid, Observe as _, ObservePart as _},
    primitives::{LinkButton, overlay::after_frame, retheme::Retheme},
    text::Typed,
    theme::colour,
};

/// A card that waits on a person: its kind, who asks, what it asks for, and its answers.
#[derive(IntoElement)]
pub struct AskCard {
    id: ElementId,
    icon: IconName,
    kicker: AnyElement,
    who: Option<AnyElement>,
    what: Option<AnyElement>,
    quiet: bool,
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl AskCard {
    /// `kicker` says what kind of ask it is: Needs your permission.
    pub fn new(id: impl Into<ElementId>, icon: IconName, kicker: impl IntoElement) -> AskCard {
        AskCard {
            id: id.into(),
            icon,
            kicker: kicker.into_any_element(),
            who: None,
            what: None,
            quiet: false,
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    /// Who asks, at the right of the head.
    pub fn who(mut self, who: impl IntoElement) -> AskCard {
        self.who = Some(who.into_any_element());
        self
    }

    /// What it asks for, in a sentence. Left out where what follows says it, as several questions do.
    pub fn what(mut self, what: impl IntoElement) -> AskCard {
        self.what = Some(what.into_any_element());
        self
    }

    /// It offers a way on, but nothing waits on the person: work that goes on by itself if they do nothing. Drawn in
    /// ink, not violet.
    pub fn quiet(mut self, quiet: bool) -> AskCard {
        self.quiet = quiet;
        self
    }
}

impl ParentElement for AskCard {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for AskCard {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// What is set on a violet card is raised in its own violet: white on paper, a lifted violet-grey at night.
fn raised(theme: &tokens::Theme) -> tokens::Theme {
    tokens::Theme {
        paper: theme.signal_raised,
        ..*theme
    }
}

/// On an ink card, plain paper.
fn plain(theme: &tokens::Theme) -> tokens::Theme {
    tokens::Theme {
        paper: theme.paper_plain,
        ..*theme
    }
}

impl RenderOnce for AskCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let quiet = self.quiet;
        let head = div()
            .flex()
            .items_center()
            .gap(px(7.))
            .text_color(colour(if quiet { theme.t_2 } else { theme.signal }))
            .child(Icon::new(self.icon).size(12.))
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.kicker),
            )
            .when_some(self.who, |head, who| {
                head.child(
                    div()
                        .ml_auto()
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .text_size(px(11.5))
                        .text_color(colour(theme.t_3))
                        .child(who),
                )
            });
        let mut card = div()
            .id(self.id)
            .pt(px(13.))
            .px(px(14.))
            .pb(px(12.))
            .rounded(px(tokens::R_LG))
            .bg(colour(if quiet { theme.n_1 } else { theme.signal_paper }))
            .shadow(vec![edge(
                1.,
                colour(if quiet {
                    theme.line_2
                } else {
                    theme.signal_line
                }),
            )])
            .child(head)
            .when_some(self.what, |card, what| {
                card.child(
                    div()
                        .mt(px(7.))
                        .mb(px(9.))
                        .text_size(px(13.5))
                        .font_weight(FontWeight(550.))
                        .text_color(colour(theme.t_1))
                        // The web's is a paragraph: from the side its first letter reads from.
                        .child(El::new().attr("dir", "auto").element(what)),
                )
            })
            .children(self.children);
        card.style().refine(&self.style);
        // The card is what a stylesheet's selectors find where it stands, as a thread's spacing does, not the first part
        // of a module inside it.
        Retheme::new(
            if quiet { plain } else { raised },
            El::new().holding().styling(card),
        )
    }
}

/// The row of answers at the foot of an ask.
#[derive(IntoElement)]
pub struct AskFoot {
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl AskFoot {
    pub fn new() -> AskFoot {
        AskFoot {
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }
}

impl Default for AskFoot {
    fn default() -> AskFoot {
        AskFoot::new()
    }
}

impl ParentElement for AskFoot {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for AskFoot {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for AskFoot {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut foot = div().flex().items_center().gap(px(6.)).mt(px(12.));
        foot.style().refine(&self.style);
        foot.children(self.children)
    }
}

/// How the answered line settles in: `--slow`, on `--ease`.
const SETTLE: Timing = Timing {
    duration: tokens::SLOW,
    easing: tokens::EASE,
};

/// What the answered line keeps: when it came, and its focus.
struct Kept {
    came: Instant,
    focus: FocusHandle,
    focused: bool,
}

/// An ask once answered: one line, with Undo.
#[derive(IntoElement)]
pub struct AskAnswered {
    id: ElementId,
    denied: bool,
    said: AnyElement,
    wrap: bool,
    flow: bool,
    children: Vec<AnyElement>,
    detail: Option<AnyElement>,
    on_undo: Option<Then>,
    undo: Option<SharedString>,
    focus_on_mount: bool,
    style: StyleRefinement,
}

impl AskAnswered {
    /// `said` is what was said, first and weighted.
    pub fn new(id: impl Into<ElementId>, said: impl IntoElement) -> AskAnswered {
        AskAnswered {
            id: id.into(),
            denied: false,
            said: said.into_any_element(),
            wrap: false,
            flow: false,
            children: Vec::new(),
            detail: None,
            on_undo: None,
            undo: None,
            focus_on_mount: false,
            style: StyleRefinement::default(),
        }
    }

    /// A no is drawn with a cross, anything else with a check.
    pub fn denied(mut self, denied: bool) -> AskAnswered {
        self.denied = denied;
        self
    }

    /// What was said can run long, as someone's own words do: it wraps, rather than pushing what follows off the line.
    pub fn wrap(mut self, wrap: bool) -> AskAnswered {
        self.wrap = wrap;
        self
    }

    /// What was said and what follows it may run to a second line: what follows drops below rather than squeezing in
    /// beside it, and Undo stays clear of both at any width.
    pub fn flow(mut self, flow: bool) -> AskAnswered {
        self.flow = flow;
        self
    }

    /// More under the line, opened by the consumer: what the line counts. Needs `flow`.
    pub fn detail(mut self, detail: impl IntoElement) -> AskAnswered {
        self.detail = Some(detail.into_any_element());
        self
    }

    /// Take the answer back. Without it, no Undo: an answer someone else gave, or one already acted on, stays.
    pub fn on_undo(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AskAnswered {
        self.on_undo = Some(Rc::new(on));
        self
    }

    /// Undo's words.
    pub fn undo(mut self, undo: impl Into<SharedString>) -> AskAnswered {
        self.undo = Some(undo.into());
        self
    }

    /// You just answered here: focus moves to this line, so it is not lost with the button you pressed, and a screen
    /// reader reads what was said.
    pub fn focus_on_mount(mut self, focus: bool) -> AskAnswered {
        self.focus_on_mount = focus;
        self
    }
}

impl ParentElement for AskAnswered {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for AskAnswered {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for AskAnswered {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let theme = cx.theme().tokens;
        let at = now(cx);
        let kept = window.use_keyed_state((id.clone(), "answered"), cx, |window, cx| Kept {
            came: at,
            focus: focus_handle(&id, window, cx),
            focused: false,
        });
        let (came, focus) = {
            let kept = kept.read(cx);
            (kept.came, kept.focus.clone())
        };
        if self.focus_on_mount && !kept.read(cx).focused {
            kept.update(cx, |kept, _| kept.focused = true);
            let focus = focus.clone();
            after_frame(window, cx, move |window, cx| {
                focus_quietly(&focus, None, window, cx)
            });
        }
        let progress = match reduced_motion(cx) {
            true => 1.,
            false => SETTLE.progress(now(cx).saturating_duration_since(came)),
        };
        if progress < 1. {
            window.request_animation_frame();
        }
        let (wrap, flow) = (self.wrap, self.flow);
        let said = div()
            .text_color(colour(theme.t_1))
            .font_weight(FontWeight(550.))
            .map(|said| match (wrap, flow) {
                (_, true) => said.flex_initial().min_w(px(0.)),
                (true, false) => said.flex_initial().min_w(px(0.)),
                (false, false) => said.flex_none(),
            });
        let said = Said {
            style: said,
            said: self.said,
        };
        let undo = self.on_undo.map(|on| {
            LinkButton::new(
                (id.clone(), "undo"),
                self.undo.unwrap_or(words().kit.primitives.ask.undo.into()),
            )
            .ml_auto()
            .flex_none()
            .whitespace_nowrap()
            .on_click(move |_, window, cx| on(window, cx))
        });
        let focus_visible = focus.is_focused(window) && crate::control::focus_shows(window);
        let mut line = div()
            .id(id.clone())
            // Focused, it is a node a screen reader can land on: unnamed, so it adds nothing where nothing is.
            .when(self.focus_on_mount, |line| {
                line.track_focus(&focus).role(Role::Group)
            })
            .relative()
            .flex()
            .gap(px(8.))
            .min_h(px(34.))
            .px(px(12.))
            .py(px(if wrap || flow { 8. } else { 6. }))
            .rounded(px(tokens::R_LG))
            .shadow(vec![edge(1., colour(theme.line))])
            .text_size(px(12.))
            .text_color(colour(theme.t_3))
            .map(|line| match (wrap, flow) {
                (_, true) => line.flex_wrap().items_baseline().gap_y(px(3.)),
                (true, false) => line.items_baseline(),
                (false, false) => line.items_center(),
            })
            .map(|line| {
                let check = Icon::new(if self.denied {
                    IconName::Close
                } else {
                    IconName::Check
                })
                .size(11.);
                match flow {
                    // Never so wide that the check is left alone on a line above it: the check, its gap and the words
                    // always share one (`max-width: calc(100% - 19px)`), drawn as one part that doesn't wrap.
                    true => line.child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(8.))
                            .min_w(px(0.))
                            .max_w_full()
                            .child(check)
                            .child(said),
                    ),
                    false => line.child(check).child(said),
                }
            })
            .children(self.children)
            .children(undo)
            .when_some(self.detail, |line, detail| {
                line.child(
                    div()
                        .flex_grow(1.)
                        .flex_shrink_0()
                        .w_full()
                        .pl(px(19.))
                        .child(detail),
                )
            })
            .when(focus_visible, |line| {
                line.child(focus_ring(tokens::R_LG, FOCUS_OFFSET, cx))
            });
        line.style().refine(&self.style);
        // `.answered`, as the web's motion capture names what settles
        Moved::new(
            // The line records itself, so it can be focused; its box fades and is what the motion names.
            // It is what a stylesheet's selectors find where it stands, not its Undo.
            El::new()
                .element(
                    div()
                        .flex()
                        .flex_col()
                        .when(progress < 1., |line| line.opacity(progress))
                        .child(line.observe())
                        .part("answered"),
                )
                .into_any_element(),
            point(px(0.), px(mix(-4., 0., progress))),
            1.,
        )
    }
}

/// What was said: a `<span>` in the line, where the page is read.
#[derive(IntoElement)]
struct Said {
    style: Div,
    said: AnyElement,
}

impl RenderOnce for Said {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let said = self.style.child(self.said).into_any_element();
        match observe::READS {
            true => observe::dom_element(
                said,
                DomSaid {
                    tag: "span".into(),
                    within: css::el::within(),
                    ..DomSaid::default()
                },
            ),
            false => said,
        }
    }
}

/// Quieter words after what was said; `code`, a path or a command, set in mono and cut short.
#[derive(IntoElement)]
pub struct AskNote {
    text: SharedString,
    code: bool,
}

impl AskNote {
    pub fn new(text: impl Into<SharedString>) -> AskNote {
        AskNote {
            text: text.into(),
            code: false,
        }
    }

    pub fn code(mut self, code: bool) -> AskNote {
        self.code = code;
        self
    }
}

impl RenderOnce for AskNote {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        div()
            .min_w(px(0.))
            .text_color(colour(theme.t_3))
            .when(self.code, |note| {
                note.overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .family(Family::Mono)
                    .text_size(px(11.))
            })
            .child(self.text)
    }
}
