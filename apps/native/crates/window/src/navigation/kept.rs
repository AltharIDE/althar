//! The screens the window keeps, so going back to a place is instant (the renderer's `features/tabs/kept.ts`): Home's,
//! and the last few projects' and tasks' screens the person was on, each as they left it, scrolled where it was. The
//! place on show says so; the others stay made and hidden, doing nothing, until the person goes back to one or it falls
//! out: past the last `KEEP` of its kind on its workspace, or once its project has no tab. And one task's screen made
//! ahead, hidden, as the person reaches for it (`prepare`), so it opens as one kept does: shown, it is kept as any;
//! another shown, it goes.
//!
//! The renderer keeps a store of these for each workspace's client; here a screen's key names its workspace, and each
//! workspace keeps its own `KEEP` of each kind.

use super::place::{At, Place};

/// How many screens of each kind a workspace keeps, the one on show among them.
pub struct Keep {
    pub home: usize,
    pub project: usize,
    pub thread: usize,
    /// Althar's settings, on the section they were last on.
    pub settings: usize,
    /// The project being made.
    pub new: usize,
}

pub const KEEP: Keep = Keep {
    home: 1,
    project: 4,
    thread: 3,
    settings: 1,
    new: 1,
};

/// The kind of screen a place has, where the window keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Home,
    Project,
    Thread,
    Settings,
    New,
    /// A web page in a tab of its own.
    Page,
    /// Althar's own page.
    Althar,
}

impl Kind {
    fn of(place: &Place) -> Option<Kind> {
        match place.at {
            At::Home { .. } => Some(Kind::Home),
            At::Project { .. } => Some(Kind::Project),
            At::Thread { .. } => Some(Kind::Thread),
            At::Settings { .. } => Some(Kind::Settings),
            At::New => Some(Kind::New),
            At::Page { .. } => Some(Kind::Page),
            At::Althar => Some(Kind::Althar),
        }
    }

    fn kept(self) -> usize {
        match self {
            Kind::Home => KEEP.home,
            Kind::Project => KEEP.project,
            Kind::Thread => KEEP.thread,
            Kind::Settings => KEEP.settings,
            Kind::New => KEEP.new,
            // The page itself is kept by the app, wherever it shows.
            Kind::Page | Kind::Althar => 1,
        }
    }
}

/// The key a place's screen is kept by: its workspace's, then one for Home whatever chat it has open, one for each
/// project whatever it was asked to open on, one for each task.
pub fn key_of(place: &Place) -> Option<String> {
    let workspace = &place.workspace;
    Some(match &place.at {
        At::Home { .. } => format!("{workspace}/home"),
        At::Project { project_id, .. } => format!("{workspace}/project:{project_id}"),
        At::Thread { thread_id } => format!("{workspace}/thread:{thread_id}"),
        At::Settings { section, .. } => format!("{workspace}/settings:{section}"),
        At::New => format!("{workspace}/new"),
        At::Page { owner } => format!("{workspace}/page:{owner}"),
        At::Althar => format!("{workspace}/althar"),
    })
}

/// A place whose screen is kept.
#[derive(Clone, Debug, PartialEq)]
pub struct KeptScreen {
    pub key: String,
    pub place: Place,
    /// The times its place was shown: a project's screen takes what its address asks anew each time.
    pub visit: u32,
}

/// The screens kept, which one is on show, and the one made ahead.
#[derive(Clone, Debug, Default)]
pub struct Kept {
    /// In the order they were first shown, which never changes while kept: a screen moved would lose its scroll.
    screens: Vec<KeptScreen>,
    shown: Option<String>,
    /// A task's screen made ahead and never shown yet: it comes after the others, where it stays once shown.
    ahead: Option<KeptScreen>,
    /// The screens shown, the most recently shown last: each with its workspace and kind.
    recent: Vec<(String, String, Kind)>,
}

impl Kept {
    pub fn screens(&self) -> &[KeptScreen] {
        &self.screens
    }

    pub fn shown(&self) -> Option<&str> {
        self.shown.as_deref()
    }

    pub fn ahead(&self) -> Option<&KeptScreen> {
        self.ahead.as_ref()
    }

    /// Whether a screen is made, kept or ahead, by its key.
    pub fn has(&self, key: &str) -> bool {
        self.screens.iter().any(|screen| screen.key == key)
            || self.ahead.as_ref().is_some_and(|ahead| ahead.key == key)
    }

    /// Its place shows: its screen is kept from now, and the oldest of its kind on its workspace past `KEEP` goes. A
    /// place with no kept screen changes nothing.
    pub fn show(&mut self, place: &Place) {
        let (Some(key), Some(kind)) = (key_of(place), Kind::of(place)) else {
            return;
        };
        let was = self.screens.iter().position(|screen| screen.key == key);
        let visit = was.map_or(0, |at| self.screens[at].visit) + 1;
        let screen = KeptScreen {
            key: key.clone(),
            place: place.clone(),
            visit,
        };
        self.recent.retain(|(one, ..)| *one != key);
        self.recent
            .push((key.clone(), place.workspace.clone(), kind));
        let of_kind: Vec<String> = self
            .recent
            .iter()
            .filter(|(_, workspace, one)| *workspace == place.workspace && *one == kind)
            .map(|(key, ..)| key.clone())
            .collect();
        let gone: Vec<String> = of_kind[..of_kind.len().saturating_sub(kind.kept())].to_vec();
        self.recent.retain(|(one, ..)| !gone.contains(one));
        // One already kept stays where it is; a new one goes after the others, where one made ahead already is.
        match was {
            Some(at) => self.screens[at] = screen,
            None => self.screens.push(screen),
        }
        self.screens.retain(|one| !gone.contains(&one.key));
        self.shown = Some(key);
        self.ahead = None;
    }

    /// Its place no longer shows: it stays, hidden.
    pub fn hide(&mut self, key: &str) {
        if self.shown.as_deref() == Some(key) {
            self.shown = None;
        }
    }

    /// Only what `keeps` says stays; the one on show always does.
    pub fn keep_only(&mut self, keeps: impl Fn(&Place) -> bool) {
        let shown = self.shown.clone();
        self.screens
            .retain(|screen| Some(&screen.key) == shown.as_ref() || keeps(&screen.place));
        if self
            .ahead
            .as_ref()
            .is_some_and(|ahead| !keeps(&ahead.place))
        {
            self.ahead = None;
        }
        let screens = &self.screens;
        self.recent
            .retain(|(key, ..)| screens.iter().any(|screen| screen.key == *key));
    }

    /// The person reaches for a place: its screen is made ahead, hidden, in place of any made ahead before, unless it is
    /// kept.
    pub fn prepare(&mut self, place: &Place) {
        let Some(key) = key_of(place) else { return };
        if self.has(&key) {
            return;
        }
        self.ahead = Some(KeptScreen {
            key,
            place: place.clone(),
            visit: 0,
        });
    }

    /// The chat a workspace's Home had open when it was last shown, which the Home tab opens it on again; none once it
    /// is let go.
    pub fn home_chat(&self, workspace: &str) -> Option<&str> {
        self.screens
            .iter()
            .find_map(|screen| match &screen.place.at {
                At::Home { chat } if screen.place.workspace == workspace => chat.as_deref(),
                _ => None,
            })
    }

    /// A workspace's Home's open chat is let go while Home isn't shown (it was made a task elsewhere): the Home tab opens
    /// Home bare.
    pub fn leave_home_chat(&mut self, workspace: &str) {
        for screen in &mut self.screens {
            if screen.place.workspace == workspace
                && let At::Home { chat } = &mut screen.place.at
            {
                *chat = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(kept: &Kept) -> Vec<&str> {
        kept.screens()
            .iter()
            .map(|screen| screen.key.as_str())
            .collect()
    }

    #[test]
    fn keeps_home_four_projects_and_three_threads() {
        let mut kept = Kept::default();
        kept.show(&Place::home());
        for id in ["p1", "p2", "p3", "p4", "p5"] {
            kept.show(&Place::project(id));
        }
        for id in ["t1", "t2", "t3", "t4"] {
            kept.show(&Place::thread(id));
        }
        assert_eq!(
            keys(&kept),
            [
                "here/home",
                "here/project:p2",
                "here/project:p3",
                "here/project:p4",
                "here/project:p5",
                "here/thread:t2",
                "here/thread:t3",
                "here/thread:t4"
            ]
        );
        assert_eq!(kept.shown(), Some("here/thread:t4"));
    }

    #[test]
    fn keeps_each_workspaces_own_and_tells_their_places_apart() {
        let mut kept = Kept::default();
        for id in ["t1", "t2", "t3"] {
            kept.show(&Place::thread(id));
        }
        kept.show(&Place::thread("t1").in_workspace("ws_2"));
        kept.show(&Place::home().in_workspace("ws_2"));
        assert_eq!(
            keys(&kept),
            [
                "here/thread:t1",
                "here/thread:t2",
                "here/thread:t3",
                "ws_2/thread:t1",
                "ws_2/home"
            ],
            "the same thread's id on another workspace is another screen, and counts there"
        );
    }

    #[test]
    fn keeps_a_screen_where_it_is_when_it_shows_again() {
        let mut kept = Kept::default();
        kept.show(&Place::thread("t1"));
        kept.show(&Place::thread("t2"));
        kept.show(&Place::thread("t1"));
        assert_eq!(keys(&kept), ["here/thread:t1", "here/thread:t2"]);
        assert_eq!(kept.screens()[0].visit, 2);
        // t2 is now the oldest shown: two more threads and it goes, not t1.
        kept.show(&Place::thread("t3"));
        kept.show(&Place::thread("t4"));
        assert_eq!(
            keys(&kept),
            ["here/thread:t1", "here/thread:t3", "here/thread:t4"]
        );
    }

    #[test]
    fn a_tasks_screen_made_ahead_comes_after_those_kept_and_stays_there_once_shown() {
        let mut kept = Kept::default();
        kept.show(&Place::home());
        kept.prepare(&Place::thread("th1"));
        assert_eq!(
            kept.ahead().map(|one| one.key.as_str()),
            Some("here/thread:th1")
        );
        assert_eq!(keys(&kept), ["here/home"]);
        kept.hide("here/home");
        kept.show(&Place::thread("th1"));
        assert_eq!(keys(&kept), ["here/home", "here/thread:th1"]);
        assert_eq!(kept.shown(), Some("here/thread:th1"));
        assert!(kept.ahead().is_none());
    }

    #[test]
    fn a_screen_made_ahead_goes_as_another_place_shows_or_another_is_reached_for() {
        let mut kept = Kept::default();
        kept.show(&Place::home());
        kept.prepare(&Place::thread("th1"));
        kept.prepare(&Place::thread("th2"));
        assert_eq!(
            kept.ahead().map(|one| one.key.as_str()),
            Some("here/thread:th2")
        );
        kept.hide("here/home");
        kept.show(&Place::project("p1"));
        assert!(kept.ahead().is_none());
        assert_eq!(keys(&kept), ["here/home", "here/project:p1"]);
    }

    #[test]
    fn isnt_made_ahead_again_for_a_kept_screen_and_goes_with_its_project() {
        let mut kept = Kept::default();
        kept.show(&Place::thread("th1"));
        kept.prepare(&Place::thread("th1"));
        assert!(kept.ahead().is_none());
        kept.prepare(&Place::thread("th2"));
        kept.keep_only(|place| *place != Place::thread("th2"));
        assert!(kept.ahead().is_none());
        assert_eq!(keys(&kept), ["here/thread:th1"]);
    }

    #[test]
    fn opens_home_on_the_chat_it_last_had_until_it_is_let_go() {
        let mut kept = Kept::default();
        kept.show(&Place::on(
            althar_client::HERE,
            At::Home {
                chat: Some("thr_9".into()),
            },
        ));
        kept.show(&Place::project("p1"));
        assert_eq!(kept.home_chat(althar_client::HERE), Some("thr_9"));
        assert_eq!(kept.home_chat("ws_2"), None);
        kept.leave_home_chat(althar_client::HERE);
        assert_eq!(kept.home_chat(althar_client::HERE), None);
        assert_eq!(kept.screens()[0].key, "here/home", "still kept, bare");
    }
}
