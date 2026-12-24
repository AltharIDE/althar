//! Text an agent is still writing, shown at an even pace (`lib/motion/pace.ts`).
//!
//! It arrives in bursts: whole copies at most every 50 ms from the runtime, with the stalls a model's stream has, after
//! which what came meanwhile lands at once. Shown as it lands, it reads as a stutter. So what has arrived is held, and
//! shown a frame at a time, at about the pace it has been arriving (what came in the last second and a half), whole
//! words at a time, so a word never starts on one line and jumps to the next as it grows. Fallen behind, by more than
//! half a second's worth, it speeds up to match; far behind (two seconds' worth, as when a thread opens mid-stream or
//! after the window was hidden), it catches up in a few frames. Once the text is complete it shows whole at once.
//! With reduced motion, it shows as it arrives.
//!
//! The pacer counts as JavaScript does, in UTF-16 units and in f64, so it stops where the web's stops, frame for frame
//! (`tests/motion.rs` replays the web's own [`Pacer`] on the same arrivals).

use std::{cell::Cell, rc::Rc, time::Instant};

use gpui_kit::{App, ElementId, SharedString, Window};

/// How far back what arrived counts toward the pace, in ms.
const WINDOW: f64 = 1500.;
/// The pace before anything has arrived to judge by, and its bounds, in characters a second.
const START: f64 = 240.;
const SLOWEST: f64 = 60.;
const FASTEST: f64 = 6000.;
/// Behind by more than this many seconds' worth, it speeds up; by more than the second, it catches up.
const BEHIND: f64 = 0.5;
const FAR_BEHIND: f64 = 2.;
/// How long catching up takes, in seconds.
const CATCH_UP: f64 = 0.12;
/// How far ahead it looks for the end of a word before showing part of one, in characters.
const WORD: usize = 24;
/// A frame's length, for the first frame of a run, which has no frame before it to count from.
const FRAME: f64 = 1000. / 60.;

/// JavaScript's `/\s/` for one UTF-16 unit.
fn space(unit: u16) -> bool {
    char::from_u32(u32::from(unit)).is_some_and(crate::code::js::is_space)
}

/// Where a cut can fall without splitting a word, or a character made of two units: in UTF-16 units, as `text`
/// is.
pub fn word_end(text: &[u16], at: usize) -> usize {
    if at >= text.len() {
        return text.len();
    }
    if at == 0 {
        return 0;
    }
    // Inside a word: on to its end, when that is near.
    if !space(text[at - 1]) && !space(text[at]) {
        let ahead = &text[at..(at + WORD).min(text.len())];
        if let Some(rest) = ahead.iter().position(|unit| space(*unit)) {
            return at + rest;
        }
    }
    if (0xdc00..=0xdfff).contains(&text[at]) {
        at + 1
    } else {
        at
    }
}

/// How text is paced: what has been shown, and what arrived when. One per text being shown.
#[derive(Clone, Debug)]
pub struct Pacer {
    /// How far it has shown, in characters, as a fraction: whole words are shown once it passes them.
    at: f64,
    /// What is shown, in characters.
    pub shown: usize,
    arrived: Vec<(f64, usize)>,
    length: usize,
}

impl Pacer {
    pub fn new(shown: usize) -> Pacer {
        Pacer {
            at: shown as f64,
            shown,
            arrived: Vec::new(),
            length: shown,
        }
    }

    /// More of the text has arrived, `length` in all, at `now` ms. A text that got shorter starts again from where it
    /// now ends.
    pub fn arrive(&mut self, length: usize, now: f64) {
        if length > self.length {
            self.arrived.push((now, length - self.length));
        } else if length < self.length {
            self.at = self.at.min(length as f64);
            self.shown = self.shown.min(length);
        }
        self.length = length;
    }

    /// The pace it has been arriving at, in characters a second.
    pub fn pace(&mut self, now: f64) -> f64 {
        self.arrived.retain(|(at, _)| now - at <= WINDOW);
        let Some((first, _)) = self.arrived.first() else {
            return START;
        };
        let chars: usize = self.arrived.iter().map(|(_, chars)| chars).sum();
        // Over at least a third of the window, so one burst alone doesn't read as a torrent.
        let span = (now - first).max(WINDOW / 3.) / 1000.;
        (chars as f64 / span).clamp(SLOWEST, FASTEST)
    }

    /// Moves on by `elapsed` ms at `now`, through `text` (its UTF-16 units): what it shows now, in characters.
    pub fn advance(&mut self, text: &[u16], now: f64, elapsed: f64) -> usize {
        let length = text.len() as f64;
        let behind = length - self.at;
        if behind <= 0. {
            self.at = length;
            self.shown = text.len();
            return self.shown;
        }
        let pace = self.pace(now);
        let seconds = behind / pace;
        let speed = if seconds > FAR_BEHIND {
            behind / CATCH_UP
        } else if seconds > BEHIND {
            pace * (seconds / BEHIND)
        } else {
            pace
        };
        self.at = length.min(self.at + (speed * elapsed.min(250.)) / 1000.);
        self.shown = self.shown.max(word_end(text, self.at.floor() as usize));
        self.shown
    }
}

/// What a paced text keeps between frames: its pacer, the text it last saw in its units, what shows, and when it last
/// drew a frame of its run.
struct Paced {
    pacer: Pacer,
    text: SharedString,
    units: Vec<u16>,
    paced: bool,
    shown: usize,
    running: bool,
    last: Option<Instant>,
    epoch: Instant,
    /// The frame of its run it waits for, and whether that has come: it moves on once in each, however many times the
    /// frame is laid out before it shows, as the web's moves on in an animation frame and never as it renders.
    frame: Rc<Cell<Frame>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Frame {
    None,
    Asked,
    Come,
}

/// `text` as far as it should show now (`usePacedText`): paced while `streaming`, on the frames the window draws;
/// whole once it is not, or with reduced motion. What was there when it first drew shows at once. Call it as the part
/// that shows it renders; it asks for the frames it needs while there is more to show, so a text that waits costs
/// nothing.
pub fn paced_text(
    id: impl Into<ElementId>,
    text: &SharedString,
    streaming: bool,
    window: &mut Window,
    cx: &mut App,
) -> SharedString {
    let paced = streaming && !cx.reduce_motion();
    let now = cx.background_executor().now();
    let state = window.use_keyed_state(id.into(), cx, |_, _| Paced {
        pacer: Pacer::new(units(text).len()),
        text: SharedString::default(),
        units: Vec::new(),
        paced,
        shown: units(text).len(),
        running: false,
        last: None,
        epoch: now,
        frame: Rc::new(Cell::new(Frame::None)),
    });
    let shown = state.update(cx, |it, _| {
        let ms = |at: Instant| at.saturating_duration_since(it.epoch).as_secs_f64() * 1000.;
        // A frame of the run under way: the pacer moves on by the time since the last.
        if it.running && it.frame.get() == Frame::Come {
            it.frame.set(Frame::None);
            let elapsed = match it.last {
                Some(last) => ms(now) - ms(last),
                None => FRAME,
            };
            let next = it.pacer.advance(&it.units, ms(now), elapsed);
            it.last = Some(now);
            it.shown = next;
            if next >= it.units.len() {
                it.running = false;
                it.last = None;
            }
        }
        // What changed since it last drew: the text arrives, and a run starts where there is more to show.
        if it.text != *text || it.paced != paced {
            if it.text != *text {
                it.units = units(text);
                it.text = text.clone();
            }
            it.paced = paced;
            it.pacer.arrive(it.units.len(), ms(now));
            if !paced || it.pacer.shown >= it.units.len() {
                it.running = false;
                it.last = None;
            } else {
                it.running = true;
            }
        }
        it.shown
    });
    let it = state.read(cx);
    if it.running && it.frame.get() == Frame::None {
        it.frame.set(Frame::Asked);
        let (frame, view) = (it.frame.clone(), window.current_view());
        window.on_next_frame(move |_, cx| {
            frame.set(Frame::Come);
            cx.notify(view);
        });
    }
    if !paced {
        return text.clone();
    }
    // Shorter than shown (the text started again), or nothing held back: as it is.
    let units_len = state.read(cx).units.len();
    if shown >= units_len {
        return text.clone();
    }
    SharedString::from(text[..byte_at(text, shown)].to_owned())
}

/// A text's UTF-16 units, as JavaScript holds it.
fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// The byte where `units` UTF-16 units into `text` falls, on to the end of a character it would split.
fn byte_at(text: &str, units: usize) -> usize {
    let mut count = 0;
    for (at, c) in text.char_indices() {
        if count >= units {
            return at;
        }
        count += c.len_utf16();
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, time::Duration};

    use gpui_kit::{
        Context, IntoElement, Render, TestAppContext, TestDispatcher, VisualTestContext, div,
    };

    use super::*;

    fn words() -> String {
        (0..200)
            .map(|at| format!("word{at}"))
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn u(text: &str) -> Vec<u16> {
        units(text)
    }

    #[test]
    fn a_cut_moves_to_a_words_end_and_never_splits_a_character() {
        assert_eq!(word_end(&u("Charges wrap"), 3), 7);
        assert_eq!(word_end(&u("Charges wrap"), 7), 7);
        assert_eq!(word_end(&u("Charges wrap"), 8), 8);
        assert_eq!(word_end(&u("Charges"), 3), 3);
        // A word longer than it looks ahead for, as a path is, shows in part.
        assert_eq!(word_end(&u(&format!("a {} b", "x".repeat(60))), 10), 10);
        assert_eq!(word_end(&u("a 😀 b"), 3), 4);
        assert_eq!(word_end(&u("abc"), 9), 3);
        assert_eq!(word_end(&u("abc"), 0), 0);
    }

    #[test]
    fn shows_what_was_there_at_once_and_nothing_more_until_more_arrives() {
        let mut pacer = Pacer::new(5);
        assert_eq!(pacer.advance(&u("Hello"), 0., 16.), 5);
    }

    #[test]
    fn shows_a_burst_a_word_at_a_time_at_about_its_pace() {
        let words = words();
        let mut pacer = Pacer::new(0);
        let mut text = String::new();
        for at in (0..=1000).step_by(50) {
            text = words[..(240 * at / 1000)].to_owned();
            pacer.arrive(text.len(), at as f64);
        }
        let units = u(&text);
        let mut shown = Vec::new();
        let mut at = 1016;
        while at < 1200 {
            shown.push(pacer.advance(&units, at as f64, 16.));
            at += 16;
        }
        assert!(shown.windows(2).all(|pair| pair[1] >= pair[0]));
        assert!(*shown.last().unwrap() < text.len());
        assert!(shown[0] < 20);
        let bytes = text.as_bytes();
        for one in shown {
            let before = one.checked_sub(1).map(|at| bytes[at]).unwrap_or(b' ');
            let after = bytes.get(one).copied().unwrap_or(b' ');
            assert!(before == b' ' || after == b' ', "{one}");
        }
    }

    #[test]
    fn speeds_up_when_behind_and_catches_up_when_far_behind() {
        let after = |seconds: f64| {
            let mut pacer = Pacer::new(0);
            let end = (seconds * 1000.) as usize;
            for at in (0..=end).step_by(50) {
                pacer.arrive(240 * at / 1000, at as f64);
            }
            let text = words().repeat(4);
            let text = &text[..(240. * seconds) as usize];
            let units = u(text);
            let mut shown = 0;
            let mut at = end + 16;
            while at <= end + 112 {
                shown = pacer.advance(&units, at as f64, 16.);
                at += 16;
            }
            shown as f64 / text.len() as f64
        };
        assert!(after(0.4) < 0.5);
        assert!(after(5.) > 0.6);
    }

    #[test]
    fn starts_again_from_where_a_shorter_text_ends() {
        let words = words();
        let mut pacer = Pacer::new(0);
        pacer.arrive(40, 0.);
        pacer.advance(&u(&words[..40]), 500., 500.);
        pacer.arrive(10, 600.);
        assert_eq!(pacer.advance(&u(&words[..10]), 616., 16.), 10);
    }

    #[test]
    fn goes_by_what_came_in_the_last_second_and_a_half() {
        let mut pacer = Pacer::new(0);
        pacer.arrive(3000, 0.);
        assert_eq!(pacer.pace(0.), 6000.);
        assert_eq!(pacer.pace(5000.), 240.);
    }

    struct Shows {
        text: SharedString,
        streaming: bool,
        shown: Rc<RefCell<String>>,
    }

    impl Render for Shows {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            *self.shown.borrow_mut() =
                paced_text("paced", &self.text, self.streaming, window, cx).to_string();
            div()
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
        cx.update(|window, cx| window.simulate_next_frame(cx));
        frame(cx);
    }

    #[test]
    fn shows_what_grows_a_frame_at_a_time_and_all_of_it_when_it_stops() {
        let mut app = TestAppContext::build(TestDispatcher::new(0), None);
        let shown = Rc::new(RefCell::new(String::new()));
        let (view, cx) = app.add_window_view(|_, _| Shows {
            text: "word0".into(),
            streaming: true,
            shown: shown.clone(),
        });
        frame(cx);
        assert_eq!(*shown.borrow(), "word0");
        // More arrived: nothing more shows until the next frame.
        let words: SharedString = words().into();
        cx.update(|_, cx| view.update(cx, |it, _| it.text = words.clone()));
        frame(cx);
        assert_eq!(*shown.borrow(), "word0");
        for _ in 0..3 {
            after(16, cx);
        }
        let early = shown.borrow().len();
        assert!(early > 5 && early < words.len(), "{early}");
        for _ in 0..3 {
            after(16, cx);
        }
        assert!(shown.borrow().len() >= early);
        cx.update(|_, cx| view.update(cx, |it, _| it.streaming = false));
        frame(cx);
        assert_eq!(*shown.borrow(), words.as_ref());
    }

    /// Laid out again before a frame shows, however long that took, it says what it did: what is measured by it settles.
    #[test]
    fn says_the_same_however_often_a_frame_is_laid_out() {
        let mut app = TestAppContext::build(TestDispatcher::new(0), None);
        let shown = Rc::new(RefCell::new(String::new()));
        let (view, cx) = app.add_window_view(|_, _| Shows {
            text: "word0".into(),
            streaming: true,
            shown: shown.clone(),
        });
        let words: SharedString = words().into();
        cx.update(|_, cx| view.update(cx, |it, _| it.text = words.clone()));
        frame(cx);
        for _ in 0..4 {
            after(50, cx);
            let first = shown.borrow().clone();
            for _ in 0..3 {
                cx.executor().advance_clock(Duration::from_millis(50));
                frame(cx);
                assert_eq!(*shown.borrow(), first);
            }
        }
        assert!(shown.borrow().len() > 5);
    }

    #[test]
    fn shows_it_as_it_arrives_with_less_motion() {
        let mut app = TestAppContext::build(TestDispatcher::new(0), None);
        let shown = Rc::new(RefCell::new(String::new()));
        let (view, cx) = app.add_window_view(|_, _| Shows {
            text: "word0".into(),
            streaming: true,
            shown: shown.clone(),
        });
        cx.update(|_, cx| cx.set_reduce_motion(true));
        frame(cx);
        let words: SharedString = words().into();
        cx.update(|_, cx| view.update(cx, |it, _| it.text = words.clone()));
        frame(cx);
        assert_eq!(*shown.borrow(), words.as_ref());
    }
}
