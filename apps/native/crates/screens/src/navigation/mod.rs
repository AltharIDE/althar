//! Where the window is, and what it keeps drawn: the places it goes to (`place`), the screens it keeps (`kept`), and
//! the timing of what opens (`timing`), put together as the window moves between them (`Navigator`). None of it
//! draws: the window's view asks it what to show.

pub mod kept;
pub mod place;
pub mod timing;

pub use kept::{KEEP, Kept, KeptScreen, key_of};
pub use place::Place;
pub use timing::{Opening, PENDING_AFTER, PENDING_AT_LEAST, REST, Resting, Shows};

/// The window's way between places: the place asked for, the screens kept, the place opening while its screen is read,
/// and the projects open as tabs.
#[derive(Debug)]
pub struct Navigator {
    asked: Place,
    kept: Kept,
    opening: Option<Opening>,
    /// The projects open as tabs, in the order they were opened.
    tabs: Vec<String>,
}

impl Navigator {
    /// The window as it opens: on Home.
    pub fn new() -> Navigator {
        let mut kept = Kept::default();
        kept.show(&Place::home());
        Navigator {
            asked: Place::home(),
            kept,
            opening: None,
            tabs: Vec::new(),
        }
    }

    /// The place last asked for, opening or shown.
    pub fn asked(&self) -> &Place {
        &self.asked
    }

    pub fn kept(&self) -> &Kept {
        &self.kept
    }

    /// The screen on show, by its key: the one before while a place opens.
    pub fn shown(&self) -> Option<&str> {
        self.kept.shown()
    }

    pub fn tabs(&self) -> &[String] {
        &self.tabs
    }

    /// Whether a place is opening, its screen not shown yet.
    pub fn opening(&self) -> bool {
        self.opening.is_some()
    }

    /// Goes to a place: shown at once where its screen is `ready` (kept, and holding what it shows); else it opens,
    /// and the screen before stays until it is (`look`). A project goes among the tabs.
    pub fn go(&mut self, place: Place, now: u64, ready: bool) {
        if let Place::Project { project_id, .. } = &place
            && !self.tabs.contains(project_id)
        {
            self.tabs.push(project_id.clone());
        }
        self.asked = place;
        if ready {
            self.show_asked();
        } else {
            self.opening = Some(Opening::new(now));
        }
    }

    /// What shows now, given whether the screen of the place asked for is ready: once it shows, it is kept.
    pub fn look(&mut self, now: u64, ready: bool) -> Shows {
        let Some(opening) = self.opening.as_mut() else {
            return Shows::Screen;
        };
        let shows = opening.look(now, ready);
        if shows == Shows::Screen {
            self.show_asked();
        }
        shows
    }

    /// When to look again, where what shows changes with time alone.
    pub fn next_look(&self, now: u64, ready: bool) -> Option<u64> {
        self.opening
            .as_ref()
            .and_then(|opening| opening.next_look(now, ready))
    }

    /// The person reaches for a place: its screen is made ahead, hidden.
    pub fn prepare(&mut self, place: &Place) {
        self.kept.prepare(place);
    }

    /// A project's tab closes: its screen goes, and its tasks' with it, but for the one on show.
    pub fn close_tab(&mut self, project_id: &str, is_its: impl Fn(&Place) -> bool) {
        self.tabs.retain(|one| one != project_id);
        self.kept.keep_only(|place| match place {
            Place::Project { project_id: id, .. } => id != project_id,
            other => !is_its(other),
        });
    }

    fn show_asked(&mut self) {
        self.opening = None;
        if let Some(shown) = self.kept.shown().map(str::to_owned) {
            self.kept.hide(&shown);
        }
        self.kept.show(&self.asked.clone());
    }
}

impl Default for Navigator {
    fn default() -> Navigator {
        Navigator::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_a_ready_place_at_once_and_keeps_the_one_before() {
        let mut navigator = Navigator::new();
        assert_eq!(navigator.shown(), Some("home:"));
        navigator.go(Place::project("p1"), 0, true);
        assert_eq!(navigator.shown(), Some("project:p1"));
        assert_eq!(navigator.tabs(), ["p1"]);
        assert!(navigator.kept().has("home:"));
    }

    #[test]
    fn keeps_the_screen_before_while_a_place_opens_then_its_outline() {
        let mut navigator = Navigator::new();
        navigator.go(Place::thread("t1"), 1_000, false);
        assert!(navigator.opening());
        assert_eq!(navigator.look(1_050, false), Shows::Before);
        assert_eq!(navigator.shown(), Some("home:"));
        assert_eq!(navigator.next_look(1_050, false), Some(1_150));
        assert_eq!(navigator.look(1_150, false), Shows::Outline);
        assert_eq!(navigator.look(1_300, true), Shows::Outline);
        assert_eq!(navigator.look(1_450, true), Shows::Screen);
        assert!(!navigator.opening());
        assert_eq!(navigator.shown(), Some("thread:t1"));
    }

    #[test]
    fn a_closed_tab_takes_its_screens_with_it() {
        let mut navigator = Navigator::new();
        navigator.go(Place::project("p1"), 0, true);
        navigator.go(Place::thread("t1"), 0, true);
        navigator.go(Place::project("p2"), 0, true);
        navigator.close_tab("p1", |place| *place == Place::thread("t1"));
        assert_eq!(navigator.tabs(), ["p2"]);
        assert!(!navigator.kept().has("project:p1"));
        assert!(!navigator.kept().has("thread:t1"));
        assert!(navigator.kept().has("project:p2"));
    }
}
