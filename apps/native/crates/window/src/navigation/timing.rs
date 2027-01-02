//! The window's timing of what opens (the renderer's `router.tsx`, `shared/window/pending` and `data/intent.ts`), with
//! the same numbers, so switching feels as it does today.
//!
//! - A place opens on what the window holds: the screen it was on stays until the new one is read, so a screen opens
//!   whole; only once it has waited `PENDING_AFTER` does its outline show, and then for at least `PENDING_AT_LEAST`, so
//!   it never flickers (`Opening`).
//! - What the pointer rests on `REST` is read ahead, before the click: a pointer passing over on its way elsewhere reads
//!   nothing (`Resting`).
//!
//! Times are milliseconds on whatever clock the window gives.

/// How long a place may take to open before its outline shows in place of the screen the window was on.
pub const PENDING_AFTER: u64 = 150;
/// How long an outline shows at least, once it does.
pub const PENDING_AT_LEAST: u64 = 300;
/// How long the pointer or focus stays on what opens a task before it is read: about what it takes to cross a card.
pub const REST: u64 = 80;

/// What the window shows while a place opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shows {
    /// The screen it was on.
    Before,
    /// The new place's outline.
    Outline,
    /// The new place's screen.
    Screen,
}

impl Shows {
    /// Whether the window is up, for what the launch holds until it is, `ready` being whether the place's screen is. An
    /// outline is: what the place reads may itself be held until then (a coordinator's agent, whose sign-in is asked
    /// about once the window is up), and would never come.
    pub fn is_up(self, ready: bool) -> bool {
        match self {
            Shows::Before => false,
            Shows::Outline => true,
            Shows::Screen => ready,
        }
    }
}

/// A place opening, since a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opening {
    since: u64,
    outline_from: Option<u64>,
}

impl Opening {
    pub fn new(now: u64) -> Opening {
        Opening {
            since: now,
            outline_from: None,
        }
    }

    /// What shows now, given whether the new screen is ready: the one before until the wait is out, its outline once it
    /// is and for its time, and the screen once it is ready and any outline has shown its time.
    pub fn look(&mut self, now: u64, ready: bool) -> Shows {
        match self.outline_from {
            None if ready => Shows::Screen,
            None if now.saturating_sub(self.since) >= PENDING_AFTER => {
                self.outline_from = Some(now);
                Shows::Outline
            }
            None => Shows::Before,
            Some(from) if ready && now.saturating_sub(from) >= PENDING_AT_LEAST => Shows::Screen,
            Some(_) => Shows::Outline,
        }
    }

    /// When to look again, where what shows changes with time alone; none where it waits on the screen being read.
    pub fn next_look(&self, now: u64, ready: bool) -> Option<u64> {
        match self.outline_from {
            None if !ready => Some((self.since + PENDING_AFTER).max(now)),
            Some(from) if ready => Some((from + PENDING_AT_LEAST).max(now)),
            _ => None,
        }
    }
}

/// What the pointer, or the keys' focus, rests on, and which rest it is: a read ahead waits `REST`, and once read, its
/// screen is made ahead only if it still rests there. The pointer and the focus each have their own, so one moving on
/// leaves the other's.
#[derive(Clone, Debug, Default)]
pub struct Resting {
    on: Option<String>,
    rest: u64,
}

impl Resting {
    /// It comes to rest on `target`, or leaves it (`None`): a new rest's number, for the read that waits for it to
    /// stay; none where it rests where it did, or nowhere.
    pub fn settle(&mut self, target: Option<&str>) -> Option<u64> {
        if self.on.as_deref() == target {
            return None;
        }
        self.rest += 1;
        self.on = target.map(str::to_owned);
        self.on.as_ref().map(|_| self.rest)
    }

    /// A press on `target`: read at once, the rest waiting there let go, and not read again as it goes on resting
    /// there. Its screen isn't made ahead: the click follows too soon for that.
    pub fn press(&mut self, target: &str) {
        self.rest += 1;
        self.on = Some(target.to_owned());
    }

    /// It leaves `target`, where it rests there still: the focus leaving one opener as it comes to another may be
    /// heard after it came.
    pub fn leave(&mut self, target: &str) {
        if self.on.as_deref() == Some(target) {
            self.settle(None);
        }
    }

    /// Whether it still rests where it did as the rest numbered `rest` began.
    pub fn still(&self, target: &str, rest: u64) -> bool {
        self.rest == rest && self.on.as_deref() == Some(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_that_opens_on_a_place_still_read_is_up_once_its_outline_shows() {
        let mut opening = Opening::new(0);
        assert!(!opening.look(PENDING_AFTER - 1, false).is_up(false));
        assert!(opening.look(PENDING_AFTER, false).is_up(false));
        assert!(Shows::Screen.is_up(true) && !Shows::Screen.is_up(false));
    }

    #[test]
    fn keeps_the_screen_before_while_the_new_one_is_read_quickly() {
        let mut opening = Opening::new(1_000);
        assert_eq!(opening.look(1_000, false), Shows::Before);
        assert_eq!(opening.next_look(1_000, false), Some(1_150));
        assert_eq!(opening.look(1_100, false), Shows::Before);
        assert_eq!(opening.look(1_120, true), Shows::Screen);
    }

    #[test]
    fn shows_an_outline_after_its_wait_and_keeps_it_its_time() {
        let mut opening = Opening::new(1_000);
        assert_eq!(opening.look(1_150, false), Shows::Outline);
        // Read a moment later: the outline still shows until it has shown 300 ms.
        assert_eq!(opening.look(1_200, true), Shows::Outline);
        assert_eq!(opening.next_look(1_200, true), Some(1_450));
        assert_eq!(opening.look(1_449, true), Shows::Outline);
        assert_eq!(opening.look(1_450, true), Shows::Screen);
        // Not read yet, the outline stays however long it takes.
        let mut slow = Opening::new(0);
        assert_eq!(slow.look(200, false), Shows::Outline);
        assert_eq!(slow.look(5_000, false), Shows::Outline);
        assert_eq!(slow.next_look(5_000, false), None);
        assert_eq!(slow.look(5_001, true), Shows::Screen);
    }

    #[test]
    fn reads_ahead_only_what_the_pointer_rests_on() {
        let mut resting = Resting::default();
        let first = resting.settle(Some("thr_1")).expect("a rest begins");
        assert!(resting.still("thr_1", first));
        assert_eq!(resting.settle(Some("thr_1")), None);
        // Passed over on its way elsewhere: the first rest's read goes nowhere.
        let second = resting.settle(Some("thr_2")).expect("another rest");
        assert!(!resting.still("thr_1", first));
        assert!(resting.still("thr_2", second));
        assert_eq!(resting.settle(None), None);
        assert!(!resting.still("thr_2", second));
    }

    #[test]
    fn a_press_reads_at_once_and_not_again_while_it_rests_there() {
        let mut resting = Resting::default();
        let rest = resting.settle(Some("thr_1")).expect("a rest begins");
        resting.press("thr_1");
        // The rest's read is let go: the press read it.
        assert!(!resting.still("thr_1", rest));
        // Resting on where it pressed starts no read.
        assert_eq!(resting.settle(Some("thr_1")), None);
        assert!(resting.settle(Some("thr_2")).is_some());
    }

    #[test]
    fn focus_leaving_one_opener_as_it_comes_to_another_keeps_the_new_one() {
        // Heard in either order: came to the second, then left the first.
        let mut resting = Resting::default();
        resting.settle(Some("thr_1"));
        let second = resting.settle(Some("thr_2")).expect("a rest begins");
        resting.leave("thr_1");
        assert!(resting.still("thr_2", second));
        // Left the first, then came to the second.
        let mut resting = Resting::default();
        resting.settle(Some("thr_1"));
        resting.leave("thr_1");
        let second = resting.settle(Some("thr_2")).expect("a rest begins");
        assert!(resting.still("thr_2", second));
        // Left for nothing that opens a task.
        resting.leave("thr_2");
        assert!(!resting.still("thr_2", second));
    }
}
