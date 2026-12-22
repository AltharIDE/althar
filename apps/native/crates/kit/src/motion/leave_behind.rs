//! What goes as its consumer takes it away, as a dialog does when it is unmounted (`lib/motion/leaveBehind.ts`): a
//! still copy of it, left where it was for as long as it takes to go, then nothing; a modal going quicker than it came
//! (`useModalExit`); and what closes leaving its afterimage while what's around it folds away (`Afterimage.tsx`).
//!
//! What was live goes at once; the copy answers nothing, so nothing waits on it and nothing it shows can be mistaken
//! for what answers. It goes from what the part showed as it went, so one taken away while it was still arriving turns
//! back from there rather than jumping to whole first.
//!
//! The web clones the element's DOM as it unmounts. A GPUI part has no tree to clone once it isn't drawn, so the copy
//! is drawn from what the part was last drawn with: the place that stays calls [`leave_behind`] (or [`modal_exit`],
//! [`afterimage`]) with the part's props while it is live, and draws what it gives back each frame, as the part itself
//! while [`Leaving::live`], and after, as a still copy: the same part given no handlers and no focus, drawn under
//! anything live at its level (painted first), and left out of what assistive technology reads (GPUI has no `inert`
//! and no `aria-hidden`; a part the kit draws as a copy gives no accessible node). It is keyed by an id of the place
//! that stays: a part that goes with its place can't be left behind.

use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};

use gpui_kit::{App, ElementId, Global, Window};

use super::{EXIT, LINEAR, Timing, Transform, reduced_motion};

/// What a place draws for a part that may be going: its props, whether it is live, and how it is drawn now.
#[derive(Clone, Debug, PartialEq)]
pub struct Leaving<T> {
    pub value: T,
    /// The part itself; false for its still copy, which answers nothing.
    pub live: bool,
    pub transform: Transform,
    /// How far it has gone, eased: 0 while it is live.
    pub progress: f32,
}

/// What a place keeps of a part between frames: what it was last drawn with and how it showed, and once it has gone,
/// since when, from what, and to what.
struct Kept<T> {
    last: Option<(T, Transform)>,
    /// When it was last drawn live, and what it was drawn with at the frame before.
    at: Instant,
    before: Option<(Instant, (T, Transform))>,
    gone: Option<Gone>,
}

#[derive(Clone, Copy)]
struct Gone {
    since: Instant,
    from: Transform,
    to: Transform,
    timing: Timing,
}

/// A part that its consumer may take away (`leaveBehind`): drawn live as `live` while it's given, showing `showing`;
/// once it isn't, a still copy of what it last was, going from what it last showed to `going` over `timing`
/// ([`EXIT`] for the web's default), then nothing. `retired` is asked each frame it is left: true takes the copy away
/// for good, as the web's `unless` (something took its place) and the retire it gives back do.
#[allow(clippy::too_many_arguments)]
pub fn leave_behind<T: Clone + 'static>(
    id: impl Into<ElementId>,
    live: Option<T>,
    showing: Transform,
    going: Transform,
    timing: Timing,
    retired: impl FnOnce(&App) -> bool,
    window: &mut Window,
    cx: &mut App,
) -> Option<Leaving<T>> {
    let now = cx.background_executor().now();
    let state = window.use_keyed_state(id.into(), cx, |_, _| Kept::<T> {
        last: None,
        at: now,
        before: None,
        gone: None,
    });
    if let Some(value) = live {
        state.update(cx, |it, _| {
            let last = it.last.replace((value.clone(), showing));
            if it.at != now {
                it.before = last.map(|last| (it.at, last));
                it.at = now;
            }
            it.gone = None;
        });
        return Some(Leaving {
            value,
            live: true,
            transform: showing,
            progress: 0.,
        });
    }
    // Nothing was drawn live here: nothing is left.
    state.read(cx).last.as_ref()?;
    let retired = retired(cx);
    let left = state.update(cx, |it, _| {
        // It goes from what the last frame showed of it, as a change made between two frames does on the web: where it
        // was drawn live at this one's time already, from the one before.
        if it.gone.is_none()
            && it.at == now
            && let Some((at, before)) = it.before.take()
            && now.saturating_duration_since(at) <= Duration::from_millis(20)
        {
            it.last = Some(before);
        }
        let (value, from) = it.last.clone()?;
        let gone = *it.gone.get_or_insert(Gone {
            since: now,
            from,
            to: going,
            timing,
        });
        let elapsed = now.saturating_duration_since(gone.since);
        if retired || gone.timing.done(elapsed) {
            it.last = None;
            it.gone = None;
            return None;
        }
        let progress = gone.timing.progress(elapsed);
        Some(Leaving {
            value,
            live: false,
            transform: gone.from.mix(&gone.to, progress),
            progress,
        })
    });
    if left.is_some() {
        window.request_animation_frame();
    }
    left
}

/// What is shown while it is open, live; once it closes, a still picture of it as it last was, for `lasts` (the fold
/// around it), then nothing (`Afterimage`). What was live goes the moment it closes, so whatever it was doing stops
/// then; opened again, it starts afresh.
pub fn afterimage<T: Clone + 'static>(
    id: impl Into<ElementId>,
    open: Option<T>,
    lasts: Duration,
    window: &mut Window,
    cx: &mut App,
) -> Option<Leaving<T>> {
    let still = Timing {
        duration: lasts,
        easing: LINEAR,
    };
    leave_behind(
        id,
        open,
        Transform::NONE,
        Transform::NONE,
        still,
        |_| false,
        window,
        cx,
    )
}

/// The modals in the window's app, by when they opened: one that goes as another opens in its place, as a walk hands
/// one dialog to the next, goes at once, and one that opens takes the place of any still fading.
#[derive(Default)]
struct Modals {
    opened: u64,
    open: BTreeSet<u64>,
}

impl Global for Modals {}

/// Which modal a place shows, by when it opened, and how many had opened when it went.
#[derive(Default)]
struct Modal {
    mine: Option<u64>,
    went: Option<(u64, u64)>,
}

/// A modal as a place draws it: its box, live or as its still copy, and its scrim's opacity.
#[derive(Clone, Debug, PartialEq)]
pub struct ModalLeaving<T> {
    pub box_: Leaving<T>,
    pub scrim: f32,
}

/// A modal that opens as it is first given and closes as it isn't, going quicker than it came (`useModalExit`): its
/// scrim fades from what it showed (`scrim`), and its box goes by `going` (given whether motion is reduced), from what
/// it showed (`showing`). One given while it shows nothing (`shown` false) takes no one's place. What a modal opened
/// after it took its place goes at once; one that goes from over another that stays fades.
///
/// The web decides that a modal was replaced once the frame's changes are all made; here a place decides as it is
/// drawn, so where the modal that takes its place is drawn after it in the same frame, the copy shows for that frame
/// under it before it goes.
#[allow(clippy::too_many_arguments)]
pub fn modal_exit<T: Clone + 'static>(
    id: impl Into<ElementId>,
    live: Option<T>,
    shown: bool,
    showing: Transform,
    scrim: f32,
    going: impl FnOnce(bool) -> Transform,
    window: &mut Window,
    cx: &mut App,
) -> Option<ModalLeaving<T>> {
    let id = id.into();
    let modal = window.use_keyed_state((id.clone(), "modal"), cx, |_, _| Modal::default());
    let opens = live.is_some() && shown;
    let mine = modal.read(cx).mine;
    match (opens, mine) {
        (true, None) => {
            let modals = cx.default_global::<Modals>();
            modals.opened += 1;
            let made = modals.opened;
            modals.open.insert(made);
            modal.update(cx, |it, _| {
                *it = Modal {
                    mine: Some(made),
                    went: None,
                }
            });
        }
        (false, Some(made)) => {
            let modals = cx.default_global::<Modals>();
            modals.open.remove(&made);
            let opened = modals.opened;
            modal.update(cx, |it, _| {
                *it = Modal {
                    mine: None,
                    went: Some((made, opened)),
                }
            });
        }
        _ => {}
    }
    let went = modal.read(cx).went;
    let retired = move |cx: &App| match (went, cx.try_global::<Modals>()) {
        (Some((made, opened)), Some(modals)) => {
            modals.opened > opened || modals.open.iter().any(|other| *other > made)
        }
        _ => false,
    };
    let reduced = reduced_motion(cx);
    let left = leave_behind(
        (id, "box"),
        live.map(|value| (value, scrim)),
        showing,
        going(reduced),
        EXIT,
        retired,
        window,
        cx,
    )?;
    let ((value, from), live) = (left.value, left.live);
    Some(ModalLeaving {
        scrim: super::mix(from, 0., left.progress),
        box_: Leaving {
            value,
            live,
            transform: left.transform,
            progress: left.progress,
        },
    })
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui_kit::{
        Context, Entity, IntoElement, ParentElement, Render, TestAppContext, TestDispatcher,
        VisualTestContext, div,
    };

    use super::*;

    type Seen = Rc<RefCell<Vec<Option<ModalLeaving<&'static str>>>>>;

    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Leave,
        Afterimage,
        Modals,
    }

    struct Place {
        kind: Kind,
        cards: Vec<Option<&'static str>>,
        showing: Transform,
        seen: Seen,
    }

    impl Render for Place {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let going = |_| Transform {
                scale: 0.96,
                opacity: 0.,
                ..Transform::NONE
            };
            let seen = self
                .cards
                .iter()
                .enumerate()
                .map(|(at, card)| match self.kind {
                    Kind::Leave => leave_behind(
                        ("card", at),
                        *card,
                        self.showing,
                        going(false),
                        EXIT,
                        |_| false,
                        window,
                        cx,
                    )
                    .map(|box_| ModalLeaving { box_, scrim: 1. }),
                    Kind::Afterimage => {
                        afterimage(("card", at), *card, Duration::from_millis(320), window, cx)
                            .map(|box_| ModalLeaving { box_, scrim: 1. })
                    }
                    Kind::Modals => modal_exit(
                        ("card", at),
                        *card,
                        true,
                        self.showing,
                        1.,
                        going,
                        window,
                        cx,
                    ),
                })
                .collect();
            *self.seen.borrow_mut() = seen;
            div().child("place")
        }
    }

    fn frame(cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }

    fn after(ms: u64, cx: &mut VisualTestContext) {
        cx.executor().advance_clock(Duration::from_millis(ms));
        frame(cx);
    }

    fn place(
        kind: Kind,
        cards: Vec<Option<&'static str>>,
    ) -> (Entity<Place>, &'static mut VisualTestContext, Seen) {
        let app = Box::leak(Box::new(TestAppContext::build(
            TestDispatcher::new(0),
            None,
        )));
        let seen: Seen = Rc::default();
        let (view, cx) = app.add_window_view(|_, _| Place {
            kind,
            cards,
            showing: Transform::NONE,
            seen: seen.clone(),
        });
        frame(cx);
        (view, cx, seen)
    }

    fn set(view: &Entity<Place>, cx: &mut VisualTestContext, change: impl FnOnce(&mut Place)) {
        cx.update(|_, cx| view.update(cx, |it, _| change(it)));
        frame(cx);
    }

    fn left(seen: &Seen, at: usize) -> Option<(&'static str, bool, Transform, f32)> {
        seen.borrow()[at]
            .as_ref()
            .map(|it| (it.box_.value, it.box_.live, it.box_.transform, it.scrim))
    }

    #[test]
    fn leaves_a_still_copy_that_goes_from_what_it_showed() {
        let (view, cx, seen) = place(Kind::Leave, vec![Some("card")]);
        assert!(left(&seen, 0).is_some_and(|(_, live, ..)| live));
        // Taken away while it was still arriving, half faded in.
        set(&view, cx, |it| {
            it.showing = Transform {
                opacity: 0.5,
                ..Transform::NONE
            }
        });
        set(&view, cx, |it| it.cards[0] = None);
        let (value, live, start, _) = left(&seen, 0).expect("left behind");
        assert_eq!((value, live), ("card", false));
        assert_eq!(start.opacity, 0.5);
        after(70, cx);
        let (_, _, partway, _) = left(&seen, 0).expect("going");
        assert!(partway.opacity < 0.5 && partway.scale < 1. && partway.scale > 0.96);
        after(70, cx);
        assert_eq!(left(&seen, 0), None);
        // Given again, it is live, and nothing of before is left.
        set(&view, cx, |it| it.cards[0] = Some("again"));
        assert!(left(&seen, 0).is_some_and(|(value, live, ..)| value == "again" && live));
    }

    #[test]
    fn keeps_an_afterimage_for_as_long_as_it_lasts() {
        let (view, cx, seen) = place(Kind::Afterimage, vec![Some("card")]);
        set(&view, cx, |it| it.cards[0] = None);
        assert_eq!(left(&seen, 0), Some(("card", false, Transform::NONE, 1.)));
        after(300, cx);
        assert!(left(&seen, 0).is_some());
        after(20, cx);
        assert_eq!(left(&seen, 0), None);
        set(&view, cx, |it| it.cards[0] = Some("again"));
        assert_eq!(left(&seen, 0), Some(("again", true, Transform::NONE, 1.)));
    }

    #[test]
    fn a_modal_fades_its_scrim_as_its_box_goes() {
        let (view, cx, seen) = place(Kind::Modals, vec![Some("dialog")]);
        set(&view, cx, |it| it.cards[0] = None);
        assert_eq!(left(&seen, 0).map(|it| (it.1, it.3)), Some((false, 1.)));
        after(70, cx);
        let (_, _, transform, scrim) = left(&seen, 0).expect("going");
        assert!(scrim < 1. && scrim > 0. && (transform.opacity - scrim).abs() < 1e-6);
        after(70, cx);
        assert_eq!(left(&seen, 0), None);
    }

    #[test]
    fn a_modal_handed_to_the_next_goes_at_once() {
        let (view, cx, seen) = place(Kind::Modals, vec![Some("first"), None]);
        set(&view, cx, |it| it.cards = vec![None, Some("next")]);
        // The next is drawn after it in the frame, so the first shows a frame of its copy, then goes.
        frame(cx);
        assert_eq!(left(&seen, 0), None);
        assert!(left(&seen, 1).is_some_and(|(_, live, ..)| live));
    }

    #[test]
    fn one_that_opens_takes_the_place_of_one_fading() {
        let (view, cx, seen) = place(Kind::Modals, vec![Some("first"), None]);
        set(&view, cx, |it| it.cards[0] = None);
        assert!(left(&seen, 0).is_some());
        after(30, cx);
        set(&view, cx, |it| it.cards[1] = Some("next"));
        frame(cx);
        assert_eq!(left(&seen, 0), None);
    }

    #[test]
    fn one_that_goes_from_over_another_that_stays_fades() {
        let (view, cx, seen) = place(Kind::Modals, vec![Some("under"), Some("over")]);
        set(&view, cx, |it| it.cards[1] = None);
        after(30, cx);
        assert!(left(&seen, 1).is_some_and(|(_, live, ..)| !live));
        assert!(left(&seen, 0).is_some_and(|(_, live, ..)| live));
    }
}
