//! The window drawn whole once the person's hand rests.
//!
//! Frames take what they can from the one before (`views::parts`), and a part whose change nobody said would stay as it was.
//! None should: but a stale screen is worse than a slow one, so a moment after the last press or key, when no one waits on a
//! frame, one is drawn with nothing taken from the last. What was missed is then late rather than wrong. The specs' build says
//! what it was where `ALTHAR_STALE` is set (`stale in the window: …`, in its log), for its cause to be fixed: a change to
//! say, or a key to add.
//!
//! Each thing drawn is compared by where it is cut as far as that reaches it: a box around it that ends elsewhere, away from it,
//! hides and shows the same. Where nobody presses, as another client moves what is on show, the app draws nothing whole, and the
//! specs' build looks before a spec next reads the window ([`before_read`]), which draws it whole and would hide it.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::{App, Context, Task, Window};
#[cfg(feature = "test-hooks")]
use gpui_kit::{point, px};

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

/// Draws the window whole once nothing has been pressed in it, and the hand is still, for [`RESTS`], and nothing moves, unless
/// what it gives is dropped: by the next press or key, which waits anew.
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
            if let Some(left) = hand.rests_in(cx.background_executor().now()) {
                wait = left;
                continue;
            }
            // Nor in the midst of what moves by itself, as what a shortcut opens: it is longer than a frame of that.
            let (still, stills) = async_channel::bounded::<()>(1);
            let asked = cx.update(|window, cx| {
                window.once_still(cx, move |_, _| {
                    let _ = still.try_send(());
                });
            });
            if asked.is_err() || stills.recv().await.is_err() {
                return;
            }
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
        // What came as something moved is told as that ends, and any change a turn later: until then it is late, not stale.
        if super::undisturbed::waits() {
            return;
        }
        if let Some(stale) = stale(window, cx) {
            eprintln!("stale in the window: {stale}");
        }
        return;
    }
    let _ = cx;
    window.refresh_whole();
}

/// What the window kept from its last frames that a whole one draws otherwise, and the line it is in; none where that is only
/// a time that turned meanwhile, "9s" and "10s": the part that says it is drawn as its own second turns, so it is late by
/// less than one. The check names the first thing that differs, so where a time did, what is stale after it is found by the
/// next.
#[cfg(feature = "test-hooks")]
pub fn stale(window: &mut Window, cx: &mut App) -> Option<String> {
    // A countdown's second that turned between the frames compared would be taken for something stale.
    althar_words::clock::still(|| {
        let stale = window.stale_in_frame(cx)?;
        let lines = lines_at(&stale, window, cx);
        // Both frames have a letter there, each in a line that says a time, or beside it where the one before was wider.
        let times = lines
            .iter()
            .filter(|line| match line {
                Ok(line) | Err(line) => is_a_time(line),
            })
            .count();
        if stale.starts_with("glyph ") && lines.len() == 2 && times == 2 {
            eprintln!("a time turned in the window: {:?}", lines[1]);
            return None;
        }
        let said = lines.iter().map(|line| match line {
            Ok(line) => format!("in {line:?}"),
            Err(near) => format!("near {near:?}"),
        });
        let said: Vec<_> = said.collect();
        Some(format!("{stale}; {}", said.join(", whole ")))
    })
}

/// Where each of the two that differ stands, in the display's pixels: the first place in what the check says of it.
#[cfg(feature = "test-hooks")]
fn places(stale: &str) -> Vec<(f32, f32)> {
    static AT: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        let one = r"(-?[\d.]+) ?px \(scaled\)";
        regex::Regex::new(&format!(r"origin: Point \{{ x: {one}, y: {one}")).expect("a pattern")
    });
    (stale.split("and drawn whole"))
        .filter_map(|side| AT.captures(side))
        .filter_map(|at| Some((at[1].parse().ok()?, at[2].parse().ok()?)))
        .collect()
}

/// The words a whole frame has where what is stale was, and where it is: the line it is in, or for what is in none, as a
/// picture or a box, those nearest it.
#[cfg(feature = "test-hooks")]
fn lines_at(stale: &str, window: &mut Window, cx: &mut App) -> Vec<Result<String, String>> {
    // Asked for its words, a window draws whole.
    let kept = window.keeps_painted_text();
    window.keep_painted_text(true);
    window.draw(cx).clear(cx);
    let painted = window.take_painted_text();
    window.keep_painted_text(kept);
    let scale = window.scale_factor();
    (places(stale).into_iter())
        .filter_map(|(x, y)| {
            let at = point(px(x / scale), px(y / scale));
            let away = |line: &gpui_kit::PaintedText| {
                let near = at.clamp(&line.bounds.origin, &line.bounds.bottom_right());
                f32::from(near.x - at.x).hypot(f32::from(near.y - at.y))
            };
            // Of two it is in, as a clock beside other words, the narrower.
            let by = |line: &gpui_kit::PaintedText| {
                (away(line).max(2.), f32::from(line.bounds.size.width))
            };
            let line = (painted.iter()).min_by(|one, two| {
                let ((one, wide), (two, as_wide)) = (by(one), by(two));
                one.total_cmp(&two).then(wide.total_cmp(&as_wide))
            })?;
            // A letter stands a little in from its line's edge, or past it.
            Some(match away(line) <= 2. {
                true => Ok(line.text.to_string()),
                false => Err(line.text.to_string()),
            })
        })
        .collect()
}

/// Whether a line says a time that turns as it is read, and nothing that could be stale but that.
#[cfg(feature = "test-hooks")]
fn is_a_time(line: &str) -> bool {
    static TIME: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^(\D* )?(just now|\d+:\d\d|\d+[smhd]( \d+s)?)( ago)?$")
            .expect("a pattern")
    });
    TIME.is_match(line)
}

/// When the store last moved, where what is stale hasn't been looked for since.
#[cfg(feature = "test-hooks")]
static MOVED: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);

/// How long each view is given to hear that the store moved, and to say so: until it has, it is late by a turn of the thread
/// and not stale, and drawn whole it would read what it is about to be told of. On a busy thread that is more now and then:
/// `ALTHAR_STALE=1000` gives it a second, after which what is as it was isn't only late, though a spec is as much slower. What
/// says how long something has gone on is drawn as its own second passes, and so is found late by less than one.
#[cfg(feature = "test-hooks")]
fn heard() -> Duration {
    let said = std::env::var("ALTHAR_STALE")
        .ok()
        .and_then(|ms| ms.parse().ok());
    Duration::from_millis(said.filter(|ms| *ms > 1).unwrap_or(100))
}

/// The workspace's store moved, and those who watch it are told.
#[cfg(feature = "test-hooks")]
pub(super) fn store_moved() {
    if checked()
        && let Ok(mut moved) = MOVED.lock()
    {
        *moved = Some(Instant::now());
    }
}

/// How long to wait before a spec reads the window, for [`before_read`] to look: none where nothing is looked for.
#[cfg(feature = "test-hooks")]
pub fn read_in() -> Option<Duration> {
    let moved = (*MOVED.lock().ok()?)?;
    Some(heard().saturating_sub(moved.elapsed()))
}

/// Looks for what is stale, where that is asked for and the store has moved since: a spec is about to read the window. A
/// store that moved again as it waited, as an agent's words come, is looked at the next time.
#[cfg(feature = "test-hooks")]
pub fn before_read(window: &mut Window, cx: &mut App) {
    if read_in() == Some(Duration::ZERO) && !super::undisturbed::waits() {
        if let Ok(mut moved) = MOVED.lock() {
            *moved = None;
        }
        whole(window, cx);
    }
}

/// Whether what was stale is said: asked for by `ALTHAR_STALE`, as looking for it takes several frames, which a press timed
/// meanwhile would wait for.
#[cfg(feature = "test-hooks")]
fn checked() -> bool {
    static ASKED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = std::env::var_os("ALTHAR_STALE").is_some();
        if asked {
            // So a run's log tells one that found nothing from one that never looked.
            eprintln!("what is stale in the window is looked for");
        }
        asked
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is stale is found by where it is on the display, whatever it is: a letter's place in its atlas comes first.
    #[cfg(feature = "test-hooks")]
    #[test]
    fn what_is_stale_is_found_by_its_own_place() {
        let of = |x: &str| {
            format!(
                "tile: AtlasTile {{ bounds: Bounds {{ origin: Point {{ x: 705 px (device), y: 224 px (device) }} }} }}, \
                 bounds: Bounds {{ origin: Point {{ x: {x}px (scaled), y: 177px (scaled) }} }}, content_mask: ContentMask \
                 {{ bounds: Bounds {{ origin: Point {{ x: 0px (scaled), y: 0px (scaled) }} }} }}"
            )
        };
        let said = format!(
            "glyph 1 of 2 is {}, and drawn whole, of 2, {}",
            of("657"),
            of("-3.5")
        );
        assert_eq!(places(&said), [(657., 177.), (-3.5, 177.)]);
        assert_eq!(
            places("quad 2 of 2 is None, and drawn whole, of 3, None"),
            []
        );
    }

    #[cfg(feature = "test-hooks")]
    #[test]
    fn a_time_that_turned_is_nothing_stale() {
        for time in [
            "9s",
            "Working for 41s",
            "2m 10s",
            "1m ago",
            "just now",
            "Starts in 20s",
            "4:59",
        ] {
            assert!(is_a_time(time), "{time}");
        }
        for other in [
            "Latest",
            "2 things since you looked, 25m ago",
            "Step 3",
            "s",
            "",
        ] {
            assert!(!is_a_time(other), "{other}");
        }
    }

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

    /// A part of a view that nothing changes, which only a window drawn whole draws again, beside what moves while `moves`.
    struct Still {
        drawn: Rc<Cell<usize>>,
        moves: Rc<Cell<bool>>,
    }

    impl gpui_kit::Render for Still {
        fn render(
            &mut self,
            window: &mut Window,
            _: &mut Context<Still>,
        ) -> impl gpui_kit::IntoElement {
            use gpui_kit::ParentElement as _;
            if self.moves.get() {
                window.request_animation_frame();
            }
            let drawn = self.drawn.clone();
            gpui_kit::div().child(gpui_kit::kept("still", (), move |_, _| {
                drawn.set(drawn.get() + 1);
                gpui_kit::div()
            }))
        }
    }

    #[gpui_kit::test]
    fn the_window_is_drawn_whole_once_the_hand_rests_and_nothing_moves(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        cx.update(althar_kit::init);
        let (drawn, moves) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(false)));
        let (counts, moving) = (drawn.clone(), moves.clone());
        let (view, cx) = cx.add_window_view(move |_, _| Still {
            drawn: counts,
            moves: moving,
        });
        let passes = |ms: u64, cx: &mut gpui_kit::VisualTestContext| {
            for _ in 0..ms / 16 {
                cx.executor().advance_clock(Duration::from_millis(16));
                cx.run_until_parked();
                cx.update(|window, cx| {
                    window.simulate_next_frame(cx);
                    window.draw(cx).clear(cx);
                });
            }
        };
        passes(200, cx);
        let hand = Hand::new(cx.executor().now());
        let _task = view.update_in(cx, |_, window, cx| once_at_rest(&hand, window, cx));
        drawn.set(0);
        passes(2_800, cx);
        // Something opens as the hand has rested for nearly long enough.
        moves.set(true);
        view.update(cx, |_, cx| cx.notify());
        passes(600, cx);
        assert_eq!(drawn.get(), 0, "it moves");
        moves.set(false);
        passes(400, cx);
        assert_eq!(drawn.get(), 1, "once it is still");
        passes(4_000, cx);
        assert_eq!(drawn.get(), 1, "and once");
    }
}
