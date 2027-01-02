//! Where the window is, and what it keeps drawn: the places it goes to (`place`), the screens it keeps (`kept`), and
//! the timing of what opens (`timing`), put together as the window moves between them (`Navigator`). None of it
//! draws: the window's view asks it what to show.

pub mod kept;
pub mod origins;
pub mod place;
pub mod tabs;
pub mod timing;

pub use kept::{KEEP, Kept, KeptScreen, key_of};
pub use place::{At, Place, ProjectSearch};
pub use tabs::{Kept as KeptTabs, TabPlace, Tabs, Where};
pub use timing::{Opening, PENDING_AFTER, PENDING_AT_LEAST, REST, Resting, Shows};

/// The window's way between places: the place asked for, the screens kept, the place opening while its screen is read,
/// and the projects open as tabs, each on its workspace.
#[derive(Debug)]
pub struct Navigator {
    asked: Place,
    kept: Kept,
    opening: Option<Opening>,
    /// The projects open as tabs, in the order they were opened: each a project's place, as it opens with nothing asked.
    tabs: Vec<Place>,
    /// Whether a screen has come up in it yet.
    up: bool,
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
            up: false,
        }
    }

    /// Whether nothing has come up in it yet, as the window opens. Home stands as shown from the start, before it is read,
    /// so what is shown doesn't say.
    pub fn is_first(&self) -> bool {
        !self.up
    }

    /// What stands as shown has come up: it is read, and drawn as itself.
    pub fn came_up(&mut self) {
        self.up = true;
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

    pub fn tabs(&self) -> &[Place] {
        &self.tabs
    }

    /// Whether a place is opening, its screen not shown yet.
    pub fn opening(&self) -> bool {
        self.opening.is_some()
    }

    /// Goes to a place: shown at once where its screen is `ready` (kept, and holding what it shows); else it opens,
    /// and the screen before stays until it is (`look`). A project goes among the tabs.
    pub fn go(&mut self, place: Place, now: u64, ready: bool) {
        if let Some(project_id) = place.project_id() {
            let tab = Place::project(project_id).in_workspace(place.workspace.clone());
            if !self.tabs.contains(&tab) {
                self.tabs.push(tab);
            }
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

    /// The projects' tabs as the window keeps them (`tabs::Tabs`), in their order: those not among them go, and those
    /// missing come, without going to any.
    pub fn set_tabs(&mut self, tabs: Vec<Place>) {
        self.tabs = tabs;
    }

    /// The person reaches for a place: its screen is made ahead, hidden.
    pub fn prepare(&mut self, place: &Place) {
        self.kept.prepare(place);
    }

    /// Where the window goes as `tab` closes, where it has the window: the tab after it on its workspace, else the one
    /// before, else that workspace's Home (`after_closing`). None where another place has the window.
    pub fn after_closing(&self, tab: &Place) -> Option<Place> {
        let project_id = tab.project_id()?;
        if self.asked.workspace != tab.workspace || self.asked.project_id() != Some(project_id) {
            return None;
        }
        let open: Vec<String> = self
            .tabs
            .iter()
            .filter(|one| one.workspace == tab.workspace)
            .filter_map(|one| one.project_id().map(str::to_owned))
            .collect();
        Some(match tabs::after_closing(&open, project_id) {
            Some(id) => Place::project(id).in_workspace(&tab.workspace),
            None => Place::on(tab.workspace.clone(), At::Home { chat: None }),
        })
    }

    /// A project's tab closes: its screen goes, and its tasks' with it, but for the one on show.
    pub fn close_tab(&mut self, tab: &Place, is_its: impl Fn(&Place) -> bool) {
        self.tabs.retain(|one| one != tab);
        self.kept.keep_only(|place| match place.project_id() {
            Some(id) => place.workspace != tab.workspace || Some(id) != tab.project_id(),
            None => !is_its(place),
        });
    }

    /// A project of `on`'s with no tab, closed or removed, keeps no screen, nor do its tasks, but for the one on show:
    /// brought back, it opens anew.
    pub fn keep_tabbed(
        &mut self,
        on: &str,
        open: &[String],
        project_of: impl Fn(&str) -> Option<String>,
    ) {
        self.kept.keep_only(|place| {
            let project = match &place.at {
                At::Project { project_id, .. } => Some(project_id.clone()),
                At::Thread { thread_id } => project_of(thread_id),
                _ => None,
            };
            place.workspace != on || project.is_none_or(|id| open.contains(&id))
        });
    }

    /// The project being made is made, or let go: its page goes, but while it is on show.
    pub fn close_new(&mut self, on: &str) {
        (self.kept).keep_only(|place| place.at != At::New || place.workspace != on);
    }

    /// The chat a workspace's Home had open when it was last shown, which the Home tab opens it on again.
    pub fn home_chat(&self, workspace: &str) -> Option<&str> {
        self.kept.home_chat(workspace)
    }

    /// A workspace's Home's open chat is let go while Home isn't shown: its tab opens Home bare.
    pub fn leave_home_chat(&mut self, workspace: &str) {
        self.kept.leave_home_chat(workspace);
    }

    fn show_asked(&mut self) {
        (self.opening, self.up) = (None, true);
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
        assert_eq!(navigator.shown(), Some("here/home"));
        navigator.go(Place::project("p1"), 0, true);
        assert_eq!(navigator.shown(), Some("here/project:p1"));
        assert_eq!(navigator.tabs(), [Place::project("p1")]);
        assert!(navigator.kept().has("here/home"));
    }

    #[test]
    fn keeps_the_screen_before_while_a_place_opens_then_its_outline() {
        let mut navigator = Navigator::new();
        navigator.go(Place::thread("t1"), 1_000, false);
        assert!(navigator.opening());
        assert_eq!(navigator.look(1_050, false), Shows::Before);
        assert_eq!(navigator.shown(), Some("here/home"));
        assert_eq!(navigator.next_look(1_050, false), Some(1_150));
        assert_eq!(navigator.look(1_150, false), Shows::Outline);
        assert_eq!(navigator.look(1_300, true), Shows::Outline);
        assert_eq!(navigator.look(1_450, true), Shows::Screen);
        assert!(!navigator.opening());
        assert_eq!(navigator.shown(), Some("here/thread:t1"));
    }

    #[test]
    fn a_window_that_opens_on_a_project_has_nothing_up_until_the_project_is() {
        let mut navigator = Navigator::new();
        assert!(navigator.is_first(), "Home stands as shown, and isn't read");
        navigator.go(Place::project("p1"), 0, false);
        assert_eq!(navigator.look(200, false), Shows::Outline);
        assert!(navigator.is_first());
        assert_eq!(navigator.look(600, true), Shows::Screen);
        assert!(!navigator.is_first());
        // Opened on Home, what is gone to from there isn't the first.
        let mut navigator = Navigator::new();
        navigator.came_up();
        navigator.go(Place::project("p1"), 0, false);
        assert!(!navigator.is_first());
    }

    #[test]
    fn a_closed_tab_takes_its_screens_with_it() {
        let mut navigator = Navigator::new();
        navigator.go(Place::project("p1"), 0, true);
        navigator.go(Place::thread("t1"), 0, true);
        navigator.go(Place::project("p2"), 0, true);
        navigator.go(Place::project("p1").in_workspace("ws_2"), 0, true);
        navigator.close_tab(&Place::project("p1"), |place| *place == Place::thread("t1"));
        assert_eq!(
            navigator.tabs(),
            [
                Place::project("p2"),
                Place::project("p1").in_workspace("ws_2")
            ]
        );
        assert!(!navigator.kept().has("here/project:p1"));
        assert!(!navigator.kept().has("here/thread:t1"));
        assert!(navigator.kept().has("here/project:p2"));
        assert!(
            navigator.kept().has("ws_2/project:p1"),
            "another workspace's project of that id stays"
        );
    }

    #[test]
    fn a_project_with_no_tab_keeps_no_screen_once_it_isnt_on_show() {
        let mut navigator = Navigator::new();
        let project_of = |thread: &str| (thread == "t1").then(|| "p1".to_owned());
        navigator.go(Place::thread("t1"), 0, true);
        navigator.go(Place::project("p1"), 0, true);
        let kept = |navigator: &Navigator| -> Vec<String> {
            let screens = navigator.kept().screens().iter();
            screens.map(|screen| screen.key.clone()).collect()
        };
        // Removed while it is on show: its screen stays until the window is elsewhere.
        navigator.keep_tabbed("here", &["p2".to_owned()], project_of);
        assert_eq!(kept(&navigator), ["here/home", "here/project:p1"]);
        navigator.go(Place::home(), 0, true);
        navigator.go(Place::project("p2"), 0, true);
        navigator.keep_tabbed("here", &["p2".to_owned()], project_of);
        assert_eq!(kept(&navigator), ["here/home", "here/project:p2"]);
    }

    #[test]
    fn a_closed_tab_on_show_gives_the_window_to_the_tab_after_it_else_before_else_home() {
        let mut navigator = Navigator::new();
        for id in ["p1", "p2", "p3"] {
            navigator.go(Place::project(id), 0, true);
        }
        navigator.go(Place::project("p9").in_workspace("ws_2"), 0, true);
        navigator.go(Place::project("p2"), 0, true);
        assert_eq!(
            navigator.after_closing(&Place::project("p1")),
            None,
            "not on show"
        );
        assert_eq!(
            navigator.after_closing(&Place::project("p2")),
            Some(Place::project("p3"))
        );
        navigator.go(Place::project("p3"), 0, true);
        assert_eq!(
            navigator.after_closing(&Place::project("p3")),
            Some(Place::project("p2"))
        );
        let elsewhere = Place::project("p9").in_workspace("ws_2");
        navigator.go(elsewhere.clone(), 0, true);
        assert_eq!(
            navigator.after_closing(&elsewhere),
            Some(Place::on("ws_2", At::Home { chat: None })),
            "another workspace's tabs aren't its"
        );
    }

    #[test]
    fn a_project_opened_on_a_room_has_one_tab_and_one_screen() {
        let mut navigator = Navigator::new();
        let on_board = Place::parse("#/projects/p1?room=board").unwrap();
        navigator.go(on_board.clone(), 0, true);
        navigator.go(Place::project("p1"), 0, true);
        assert_eq!(navigator.tabs(), [Place::project("p1")]);
        assert_eq!(navigator.kept().screens().len(), 2, "Home and the project");
        assert_eq!(navigator.asked(), &Place::project("p1"));
    }
}
