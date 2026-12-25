//! The window drawn whole once the person's hand rests.
//!
//! Frames take what they can from the one before (`views::parts`), and a part whose change nobody said would stay as it was.
//! None should: but a stale screen is worse than a slow one, so a moment after the last press or key, when no one waits on a
//! frame, one is drawn with nothing taken from the last. What was missed is then late rather than wrong. The specs' build says
//! what it was where `ALTHAR_STALE` is set (`stale in the window: …`, in its log), for its cause to be fixed: a change to
//! say, or a key to add.
//!
//! Each thing drawn is compared by where it is cut as far as that reaches it: a box around it that ends elsewhere, away from it,
//! hides and shows the same. It follows a press or a key, so what another client changes with nobody at the window isn't looked
//! at here: `movedByOthers.spec.ts` asks for that itself.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::{App, Context, Task, Window};

/// How long the hand rests before the frame: past the click after a press, the next letter, and a pause between two words,
/// since a letter typed as it is drawn waits for the whole of it.
const RESTS: Duration = Duration::from_secs(3);

/// How long what stays behind a dialog waits for the last change made in it.
const MOMENT: Duration = Duration::from_millis(400);

/// The person's hand on the pointer: when it last moved or scrolled, and whether it holds a button down. Kept apart from the
/// view, which a handler that touched it would have drawn again.
#[derive(Clone)]
pub struct Hand(Rc<(Cell<Instant>, Cell<bool>)>);

impl Hand {
    pub fn new(now: Instant) -> Hand {
        Hand(Rc::new((Cell::new(now), Cell::new(false))))
    }

    pub fn moved(&self, now: Instant) {
        self.0.0.set(now);
    }

    pub fn holds(&self, on: bool) {
        self.0.1.set(on);
    }

    /// How much longer it has to be still to be at rest; none where it is.
    fn rests_in(&self, now: Instant) -> Option<Duration> {
        match self.0.1.get() {
            true => Some(RESTS),
            false => RESTS
                .checked_sub(now.saturating_duration_since(self.0.0.get()))
                .filter(|left| !left.is_zero()),
        }
    }
}

/// Draws the window whole once nothing has been pressed in it, and the hand is still, for [`RESTS`], unless what it gives is
/// dropped: by the next press or key, which waits anew.
pub fn once_at_rest<V: 'static>(hand: &Hand, window: &Window, cx: &mut Context<V>) -> Task<()> {
    let hand = hand.clone();
    cx.spawn_in(window, async move |_, cx| {
        // The specs that look for what is stale press again sooner than a person rests.
        #[cfg(feature = "test-hooks")]
        if checked() {
            cx.background_executor().timer(MOMENT).await;
            let _ = cx.update(whole);
            return;
        }
        let mut wait = RESTS;
        loop {
            cx.background_executor().timer(wait).await;
            match hand.rests_in(cx.background_executor().now()) {
                Some(left) => wait = left,
                None => break,
            }
        }
        let _ = cx.update(whole);
    })
}

/// Draws the window whole in a moment, unless what it gives is dropped: what stays as it is behind a dialog catches up.
pub fn in_a_moment<V: 'static>(window: &Window, cx: &mut Context<V>) -> Task<()> {
    cx.spawn_in(window, async move |_, cx| {
        cx.background_executor().timer(MOMENT).await;
        let _ = cx.update(whole);
    })
}

fn whole(window: &mut Window, cx: &mut App) {
    #[cfg(feature = "test-hooks")]
    if checked() {
        // A countdown's second that turned between the frames compared would be taken for something stale.
        let stale = althar_words::clock::still(|| window.stale_in_frame(cx));
        if let Some(stale) = stale {
            eprintln!("stale in the window: {stale}");
        }
        return;
    }
    let _ = cx;
    window.refresh_whole();
}

/// Whether what was stale is said: asked for by `ALTHAR_STALE`, as looking for it takes several frames, which a press timed
/// meanwhile would wait for.
#[cfg(feature = "test-hooks")]
fn checked() -> bool {
    static ASKED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ASKED.get_or_init(|| std::env::var_os("ALTHAR_STALE").is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hand_that_moves_or_holds_is_not_at_rest() {
        let began = Instant::now();
        let hand = Hand::new(began);
        let at = |seconds| began + Duration::from_secs(seconds);
        assert_eq!(hand.rests_in(at(1)), Some(Duration::from_secs(2)));
        assert_eq!(hand.rests_in(at(3)), None);
        hand.moved(at(2));
        assert_eq!(hand.rests_in(at(3)), Some(Duration::from_secs(2)));
        hand.holds(true);
        assert_eq!(hand.rests_in(at(60)), Some(RESTS));
        hand.holds(false);
        assert_eq!(hand.rests_in(at(60)), None);
    }
}
