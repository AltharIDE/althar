//! How evenly the window moved, for main's log, so a scroll that felt rough to a person has its figures in the logs they
//! send: for each minute in which something scrolled or moved, on which screen it was, how often the display shows a frame,
//! how many frames there were and how many came too late for theirs, and how long the window's thread worked on each.
//! Which screen is the kind of place alone, `thread` or `board`: never whose, nor anything it shows.
//!
//! What moves on for ever, a spinner, is told by how long it does, and isn't said: it would be in every minute an agent
//! works.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

use crate::navigation::place::{At, Place};

/// How long what was seen is put together before it is said.
pub const SAID_EVERY: Duration = Duration::from_secs(60);
/// Two frames further apart belong to two movements.
const REST: Duration = Duration::from_millis(100);
/// For how long after the last a scroll's frames are its own: as long as it may take to come to rest.
const SCROLLS: Duration = Duration::from_millis(150);
/// What moves longer with nothing scrolled moves for ever.
const LONGEST: Duration = Duration::from_secs(2);
/// Fewer frames are no movement: a letter typed, a button that lights up.
const FEWEST: usize = 6;

thread_local! {
    /// The screen each window is on, by its id.
    static ON: RefCell<HashMap<u64, &'static str>> = RefCell::default();
}

/// The window is on this place now.
pub fn looks_at(window: u64, place: Option<&Place>) {
    ON.with_borrow_mut(|on| on.insert(window, place.map_or("none", screen_of)));
}

/// The kind of screen a window is on.
pub fn screen_of_window(window: u64) -> &'static str {
    ON.with_borrow(|on| on.get(&window).copied().unwrap_or("none"))
}

fn screen_of(place: &Place) -> &'static str {
    match &place.at {
        At::Home { .. } => "home",
        At::New => "new",
        At::Project { search, .. } => match search.room.as_deref() {
            Some("talk") => "talk",
            Some("board") => "board",
            Some("automations") => "automations",
            Some("artifacts") => "artifacts",
            Some("settings") => "project-settings",
            _ => "project",
        },
        At::Thread { .. } => "thread",
        At::Settings { .. } => "settings",
        At::Page { .. } => "page",
        At::Althar => "althar",
    }
}

/// A frame the window handed to the system.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub began: Instant,
    pub handed: Instant,
    /// How much of that was a wait for the display.
    pub waited: Duration,
    /// When the display was to show it, and how long it shows each, where the system says.
    pub display: Option<(Instant, Duration)>,
    /// Whether what is scrolled went on in it.
    pub scrolled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Scroll,
    Motion,
}

/// How one kind of movement on one screen went.
#[derive(Clone, Debug, PartialEq)]
pub struct Even {
    pub screen: &'static str,
    pub kind: Kind,
    /// How many frames the display shows a second, where the system says.
    pub hz: Option<u64>,
    /// How many movements they were, and their frames.
    pub times: u64,
    pub frames: u64,
    /// How many of the display's frames went by with none new, for the window's thread was late.
    pub missed: u64,
    /// How long that worked on a frame, in milliseconds to a tenth: half of them, 19 of 20, and the longest.
    pub ms: [f64; 3],
}

#[derive(Default)]
struct Sum {
    times: u64,
    missed: u64,
    worked: Vec<f32>,
}

struct Run {
    kind: Kind,
    began: Instant,
    last: Instant,
    screen: &'static str,
    hz: Option<u64>,
    missed: u64,
    worked: Vec<f32>,
}

/// What one window's frames add up to.
#[derive(Default)]
pub struct Evenness {
    run: Option<Run>,
    scrolled: Option<Instant>,
    sums: BTreeMap<(&'static str, Kind, Option<u64>), Sum>,
    waits: bool,
}

impl Evenness {
    /// Takes in a frame on `screen`: whether what is put together is to be said ([`Self::say`]) [`SAID_EVERY`] from now, the
    /// first time something is.
    pub fn showed(&mut self, screen: &'static str, frame: Frame) -> bool {
        if frame.scrolled {
            self.scrolled = Some(frame.handed);
        }
        let scrolls = (self.scrolled)
            .is_some_and(|last| frame.handed.saturating_duration_since(last) <= SCROLLS);
        let kind = if scrolls { Kind::Scroll } else { Kind::Motion };
        let hz = frame.display.and_then(|(_, every)| {
            let every = every.as_secs_f64();
            (every > 0.).then(|| (1. / every).round() as u64)
        });
        let goes_on = self.run.as_ref().is_some_and(|run| {
            frame.began.saturating_duration_since(run.last) <= REST
                && (run.kind, run.screen, run.hz) == (kind, screen, hz)
        });
        if !goes_on {
            self.ends();
        }
        let run = self.run.get_or_insert_with(|| Run {
            kind,
            began: frame.began,
            last: frame.handed,
            screen,
            hz,
            missed: 0,
            worked: Vec::new(),
        });
        run.last = frame.handed;
        if kind == Kind::Motion && run.last.saturating_duration_since(run.began) > LONGEST {
            // It moves for ever: nothing of it is kept, nor is what follows it.
            run.worked = Vec::new();
            return false;
        }
        let took = frame.handed.saturating_duration_since(frame.began);
        let worked = took.saturating_sub(frame.waited);
        run.worked.push(worked.as_secs_f32() * 1000.);
        if let Some((at, every)) = frame.display.filter(|(_, every)| !every.is_zero()) {
            // The wait for the display is after its frame's time by itself: what the thread did is what may be late.
            let ready = frame.began + worked;
            let late = ready.saturating_duration_since(at).as_secs_f64();
            run.missed += (late / every.as_secs_f64()).ceil() as u64;
        }
        !std::mem::replace(&mut self.waits, true)
    }

    fn ends(&mut self) {
        let Some(run) = self.run.take().filter(|run| run.worked.len() >= FEWEST) else {
            return;
        };
        let sum = (self.sums)
            .entry((run.screen, run.kind, run.hz))
            .or_default();
        sum.times += 1;
        sum.missed += run.missed;
        sum.worked.extend(run.worked);
    }

    /// What there is to say, which starts afresh.
    pub fn say(&mut self) -> Vec<Even> {
        self.ends();
        self.waits = false;
        let sums = std::mem::take(&mut self.sums);
        let said = sums.into_iter().map(|((screen, kind, hz), mut sum)| {
            sum.worked.sort_by(f32::total_cmp);
            let at = |share: f64| {
                let last = sum.worked.len() - 1;
                let ms = sum.worked[((last as f64) * share).ceil() as usize];
                (f64::from(ms) * 10.).round() / 10.
            };
            Even {
                screen,
                kind,
                hz,
                times: sum.times,
                frames: sum.worked.len() as u64,
                missed: sum.missed,
                ms: [at(0.5), at(0.95), at(1.)],
            }
        });
        said.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVERY: Duration = Duration::from_micros(8_333);

    /// Frames from `from` on, each worked on for so many ms, on a display of 120 Hz.
    fn frames(
        evenness: &mut Evenness,
        from: Instant,
        scrolled: bool,
        worked: impl IntoIterator<Item = u64>,
    ) {
        for (at, ms) in worked.into_iter().enumerate() {
            let began = from + EVERY * at as u32;
            let frame = Frame {
                began,
                handed: began + Duration::from_millis(ms + 1),
                waited: Duration::from_millis(1),
                display: Some((began + EVERY, EVERY)),
                scrolled,
            };
            evenness.showed("thread", frame);
        }
    }

    #[test]
    fn says_how_a_scroll_and_a_motion_went_and_nothing_of_what_moves_for_ever_or_hardly() {
        let mut evenness = Evenness::default();
        let start = Instant::now();
        // Two of its frames are ready one and two of the display's too late.
        let worked = (0..40).map(|at| match at {
            10 => 12,
            20 => 20,
            _ => 3,
        });
        frames(&mut evenness, start, true, worked);
        frames(
            &mut evenness,
            start + Duration::from_secs(2),
            false,
            [2; 24],
        );
        // A letter typed, and a spinner of ten seconds.
        frames(&mut evenness, start + Duration::from_secs(4), false, [2; 3]);
        frames(
            &mut evenness,
            start + Duration::from_secs(6),
            false,
            [9; 1200],
        );
        let even = |kind, frames, missed, ms| Even {
            screen: "thread",
            kind,
            hz: Some(120),
            times: 1,
            frames,
            missed,
            ms,
        };
        assert_eq!(
            evenness.say(),
            [
                even(Kind::Scroll, 40, 3, [3., 12., 20.]),
                even(Kind::Motion, 24, 0, [2., 2., 2.]),
            ]
        );
        assert_eq!(evenness.say(), []);
    }

    #[test]
    fn asks_once_to_be_told_when_to_say_it() {
        let mut evenness = Evenness::default();
        let now = Instant::now();
        let frame = Frame {
            began: now,
            handed: now,
            waited: Duration::ZERO,
            display: None,
            scrolled: true,
        };
        assert!(evenness.showed("home", frame));
        assert!(!evenness.showed("home", frame));
        evenness.say();
        assert!(evenness.showed("home", frame));
    }

    #[test]
    fn names_the_kind_of_screen_alone() {
        looks_at(1, Some(&Place::thread("a-thread-of-theirs")));
        assert_eq!(screen_of_window(1), "thread");
        looks_at(1, None);
        assert_eq!(screen_of_window(1), "none");
        assert_eq!(screen_of_window(2), "none");
    }
}
