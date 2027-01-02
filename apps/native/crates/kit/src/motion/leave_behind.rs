//! What goes as its consumer takes it away, as a dialog does when it is unmounted (`lib/motion/leaveBehind.ts`): a
//! still copy of it, left where it was for as long as it takes to go, then nothing; a modal going quicker than it came
//! (`useModalExit`); and what closes leaving its afterimage while what's around it folds away (`Afterimage.tsx`).
//!
//! What was live goes at once; the copy answers nothing, so nothing waits on it and nothing it shows can be mistaken
//! for what answers. It goes from what the part showed as it went, so one taken away while it was still arriving turns
//! back from there rather than jumping to whole first.
//!
//! The web clones the element's DOM as it unmounts. A GPUI part has no tree to clone once it isn't drawn, so the copy
//! is drawn from what the part was last drawn with: the place that stays calls [`leave_behind`] (or
//! [`afterimage`]) with the part's props while it is live, and draws what it gives back each frame, as the part itself
//! while [`Leaving::live`], and after, as a still copy: the same part given no handlers and no focus, drawn under
//! anything live at its level (painted first), and left out of what assistive technology reads (GPUI has no `inert`
//! and no `aria-hidden`; a part the kit draws as a copy gives no accessible node). It is keyed by an id of the place
//! that stays: a part that goes with its place can't be left behind so. A modal can: its parts ([`modal_part`]) are marked
//! as they are painted, and GPUI keeps what they last painted.

use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use althar_tokens as tokens;
use gpui_kit::{App, ElementId, IntoElement, LoopMotion, Window};

use super::{EXIT, LINEAR, Timing, Transform};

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
/// ([`EXIT`] for the web's default), then nothing.
pub fn leave_behind<T: Clone + 'static>(
    id: impl Into<ElementId>,
    live: Option<T>,
    showing: Transform,
    going: Transform,
    timing: Timing,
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
        if gone.timing.done(elapsed) {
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
        window,
        cx,
    )
}

/// A part of a modal, its scrim or its box, that fades as the modal goes (`useModalExit`): once nothing draws it, whoever
/// stopped, a still copy of it goes from what it showed, quicker than it came, and the page under it has the pointer, the
/// focus and the keys at once ([`gpui_kit::leaving`]). What a modal opened in its place took goes at once.
///
/// `of`: the modal's id, which its parts share.
pub fn modal_part(
    of: impl Into<ElementId>,
    goes: Goes,
    element: impl IntoElement,
) -> gpui_kit::Leaving {
    let shrinks_to = match goes.shrinks {
        true => tokens::SCALE_POP,
        false => goes.scale,
    };
    let how = gpui_kit::Leaves {
        lasts: EXIT.duration,
        eases: |passed| EXIT.easing.sample(passed),
        part: goes.part,
        shows: (goes.opacity, goes.scale),
        moved_by: goes.moved_by.clone(),
        by_scene: crate::foundations::looped::moves_what_ends(),
        shrinks_to,
        priority: tokens::Z_DIALOG as usize,
        about: Rc::new(goes),
    };
    gpui_kit::leaving(of, how, element)
}

/// What a modal's part shows as it is drawn, and whether it goes back to the size it grew from (not with less motion).
#[derive(Clone, Debug)]
pub struct Goes {
    /// Its name for the motion capture: its class on the web.
    pub part: &'static str,
    pub opacity: f32,
    pub scale: f32,
    pub shrinks: bool,
    /// What the scene moves it with as it comes, to what it shows ([`super::Pop::moved`]).
    pub moved_by: Option<LoopMotion>,
    /// How far its style puts it across, as a share of its width, for the capture.
    pub across: f32,
}

impl Goes {
    /// A part that is all there, and only fades.
    pub fn fading(part: &'static str) -> Goes {
        Goes {
            part,
            opacity: 1.,
            scale: 1.,
            shrinks: false,
            moved_by: None,
            across: 0.,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui_kit::{
        Context, Entity, IntoElement, ParentElement, Render, TestAppContext, TestDispatcher,
        VisualTestContext, div,
    };

    use super::*;

    type Seen = Rc<RefCell<Vec<Option<Leaving<&'static str>>>>>;

    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Leave,
        Afterimage,
    }

    struct Place {
        kind: Kind,
        cards: Vec<Option<&'static str>>,
        showing: Transform,
        seen: Seen,
    }

    impl Render for Place {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let going = Transform {
                scale: 0.96,
                opacity: 0.,
                ..Transform::NONE
            };
            let seen = self
                .cards
                .iter()
                .enumerate()
                .map(|(at, card)| match self.kind {
                    Kind::Leave => {
                        leave_behind(("card", at), *card, self.showing, going, EXIT, window, cx)
                    }
                    Kind::Afterimage => {
                        afterimage(("card", at), *card, Duration::from_millis(320), window, cx)
                    }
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

    fn left(seen: &Seen, at: usize) -> Option<(&'static str, bool, Transform)> {
        seen.borrow()[at]
            .as_ref()
            .map(|it| (it.value, it.live, it.transform))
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
        let (value, live, start) = left(&seen, 0).expect("left behind");
        assert_eq!((value, live), ("card", false));
        assert_eq!(start.opacity, 0.5);
        after(70, cx);
        let (_, _, partway) = left(&seen, 0).expect("going");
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
        assert_eq!(left(&seen, 0), Some(("card", false, Transform::NONE)));
        after(300, cx);
        assert!(left(&seen, 0).is_some());
        after(20, cx);
        assert_eq!(left(&seen, 0), None);
        set(&view, cx, |it| it.cards[0] = Some("again"));
        assert_eq!(left(&seen, 0), Some(("again", true, Transform::NONE)));
    }
}
