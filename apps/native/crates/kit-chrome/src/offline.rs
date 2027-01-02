//! `chrome/Offline`: the computer is offline. One quiet word in the window's bar, for the whole app, never a card per
//! task. Work that was under way waits for the connection and carries on by itself once it is back, and work waiting
//! to start stays waiting, so there is nothing to do but know (ADR-060).
//!
//! Also here: how a line of the window's bar comes in from the bar's end, where it sits ([`arrival`], [`arrive`]),
//! which Offline, `UpdateReady` and `SignInEnds` share as their modules each write `@keyframes arrive`.

use std::time::Instant;

use althar_tokens as tokens;
use althar_words::{types::OfflineText, words};
use gpui_kit::{
    App, ElementId, InteractiveElement, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, StyleRefinement, Styled, Window, div, point, px,
};
use serde::Deserialize;

use althar_kit::{
    aria::{Aria, AriaExt as _, Live},
    css::{Module, el},
    foundations::{Icon, IconName},
    motion::{self, Moved, Transform},
    observe::Observe as _,
};

static STYLES: Module = Module::new("chrome/Offline/Offline.module.css");

/// `font-size: 11.5px`, the bar's lines' size.
pub const SIZE: f32 = 11.5;

/// The words Offline says, each in place of the kit's where given (`text`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct OfflineWords {
    pub offline: Option<SharedString>,
}

impl OfflineWords {
    fn over(&self, kit: &OfflineText) -> SharedString {
        self.offline.clone().unwrap_or(kit.offline.into())
    }
}

/// What a story's JSON gives Offline.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OfflineProps {
    pub text: OfflineWords,
}

/// One quiet word, as a newer Althar ready is: `Offline::new("offline")`. A live status (`<output>`), read out as it
/// appears; it comes in from the bar's end.
#[derive(IntoElement)]
pub struct Offline {
    id: ElementId,
    props: OfflineProps,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl Offline {
    pub fn new(id: impl Into<ElementId>) -> Offline {
        Offline {
            id: id.into(),
            props: OfflineProps::default(),
            style: StyleRefinement::default(),
        }
    }

    pub fn props(mut self, props: OfflineProps) -> Offline {
        self.props = props;
        self
    }

    pub fn text(mut self, text: OfflineWords) -> Offline {
        self.props.text = text;
        self
    }
}

impl Styled for Offline {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Offline {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let said = self.props.text.over(&words().kit.chrome.offline);
        // `<output className={s.line}>`: a live status, read out as it appears, which arrives from the bar's end
        // (`animation: arrive`).
        el(&STYLES, "line")
            .tag("output")
            .id(self.id.clone())
            .on(div().id(self.id).role(Role::Status))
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
                    .styling(Icon::new(IconName::Offline).size(12.)),
            )
            .text(said)
    }
}

/// Where a line of the window's bar is in its arrival, `@keyframes arrive` run once as it is first drawn over `--enter`
/// on `--ease-out`: from transparent, 6px towards the bar's end and at `--scale-pop`, to its place. With less motion
/// it is there at once (base.css cuts every animation to nothing).
pub fn arrival(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> Transform {
    let came: Instant = *window
        .use_keyed_state((id.into(), "arrive"), cx, |_, cx| motion::now(cx))
        .read(cx);
    if motion::reduced_motion(cx) {
        return Transform::NONE;
    }
    let elapsed = motion::now(cx).saturating_duration_since(came);
    let progress = motion::ENTER.progress(elapsed);
    if !motion::ENTER.done(elapsed) {
        window.request_animation_frame();
    }
    Transform {
        dx: 6. * (1. - progress),
        dy: 0.,
        scale: motion::mix(tokens::SCALE_POP, 1., progress),
        opacity: progress,
    }
}

/// `line`, already drawn at the arrival's opacity, moved and scaled as `at` says about its end (`transform-origin:
/// 100% 50%`), where it sits in the bar.
pub fn arrive(line: impl IntoElement, at: Transform) -> Moved {
    Moved::new(
        line.into_any_element(),
        point(px(at.dx), px(at.dy)),
        at.scale,
    )
    .origin(point(1., 0.5))
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use gpui_kit::{Context, IntoElement, Render, TestAppContext, TestDispatcher, Window, div};

    use super::*;
    use crate::harness;

    /// The story's play: one word for the whole app, a status read out as it appears.
    #[test]
    fn says_offline_as_a_status() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, |_, _| Offline::new("offline").into_any_element());
        harness::after(tokens::ENTER, cx);
        let nodes = harness::nodes(cx);
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].node.role(), Role::Status);
        assert_eq!(nodes[0].node.live(), Some(Live::Polite));
        assert_eq!(harness::texts(cx), ["Offline"]);
    }

    /// Where an arrival is, as last drawn.
    struct Arriving(Rc<Cell<Transform>>);

    impl Render for Arriving {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.0.set(arrival("line", window, cx));
            div()
        }
    }

    #[test]
    fn arrives_from_the_bars_end() {
        let mut app = TestAppContext::build(TestDispatcher::new(0), None);
        let at = Rc::new(Cell::new(Transform::NONE));
        let (_, cx) = app.add_window_view(|_, _| Arriving(at.clone()));
        harness::frame(cx);
        let first = at.get();
        assert_eq!((first.dx, first.opacity), (6., 0.));
        assert!((first.scale - tokens::SCALE_POP).abs() < 1e-6);
        harness::after(tokens::ENTER / 2, cx);
        let partway = at.get();
        assert!(0. < partway.dx && partway.dx < 6. && 0. < partway.opacity && partway.opacity < 1.);
        harness::after(tokens::ENTER, cx);
        assert_eq!(at.get(), Transform::NONE);
    }

    /// The web's motion capture of `Offline/Shown`: its opacity and scale at 16, 33 and 50ms, within what the suite
    /// allows (0.02 of opacity, 0.001 of scale).
    #[test]
    fn arrives_as_the_web_does() {
        let mut app = TestAppContext::build(TestDispatcher::new(0), None);
        let at = Rc::new(Cell::new(Transform::NONE));
        let (_, cx) = app.add_window_view(|_, _| Arriving(at.clone()));
        harness::frame(cx);
        let mut was = 0;
        for (t, opacity, scale) in [(16, 0.326, 0.973), (33, 0.598, 0.9839), (50, 0.775, 0.991)] {
            harness::after(std::time::Duration::from_millis(t - was), cx);
            was = t;
            let now = at.get();
            assert!((now.opacity - opacity).abs() < 0.02, "{t}ms: {now:?}");
            assert!((now.scale - scale).abs() < 0.001, "{t}ms: {now:?}");
        }
    }

    #[test]
    fn with_less_motion_it_is_there_at_once() {
        let mut app = TestAppContext::build(TestDispatcher::new(0), None);
        app.update(|cx| cx.set_reduce_motion(true));
        let at = Rc::new(Cell::new(Transform::by(1., 1.)));
        let (_, cx) = app.add_window_view(|_, _| Arriving(at.clone()));
        harness::frame(cx);
        assert_eq!(at.get(), Transform::NONE);
    }
}
