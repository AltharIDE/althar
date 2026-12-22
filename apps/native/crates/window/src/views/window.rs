//! The window (the renderer's `shared/window` and its router): the projects open as tabs, the screen on show, the
//! screens kept hidden behind it as they were, the place opening while its screen is read (the screen before stays,
//! then an outline of the new one from 150 ms, for at least 300 ms), and a task read ahead as the person reaches for it
//! (`data/intent.ts`).
//!
//! Each place is on a workspace, and the window has the workspaces the app keeps (`Workspaces`): the place asked for
//! shows as its workspace stands. Opening, it says it is; connected, its screens; reconnecting, its screens as they
//! were, saying so; and where it couldn't open or stopped, why, with what the person can do (`Ask`), which the app
//! does.

use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::time::{Duration, Instant};

use althar_client::{HERE, NotMoved, Standing, Stop, Workspaces};
use althar_contract::ProjectSummary;
use althar_kit::text::Typed as _;
use althar_kit::theme::ActiveTheme as _;
use althar_store::wire::CollectionKey;
use althar_words::words;
use futures_lite::future::{BoxedLocal, FutureExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    AnyView, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    KeyDownEvent, Keystroke, KeystrokeEvent, ParentElement, Render, Role, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Task, TestSupportExt, Window, WindowId, div,
    px,
};

use super::style::{self, EDGE, GAP, colour, theme};
use super::{
    Goes, Going, HomeScreen, Live, NewProjectScreen, ProjectScreen, SettingsScreen, SettingsState,
    TaskScreen,
};
use crate::features::finder::screen::FinderOverlay;
use crate::features::project::screen::MakesSettings;
use crate::features::project_settings::page::ProjectSettingsScreen;
use crate::features::start::screen::StartScreen;
use crate::host::Hosted;
use crate::model::Scope;
use crate::models::home::name_of;
use crate::navigation::tabs::{self, TabPlace, Tabs};
use crate::navigation::{At, Navigator, Place, REST, Resting, Shows, key_of};
use crate::shared::composer::open_coordinator::Coordinators;
use crate::shared::window::preferences::PreferenceStore;
use crate::state::Saved;

/// What the person asks of a workspace that couldn't open or stopped, which the app does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Open it again: connect again, or, where another Althar had the profile, have the runtime try it again.
    TryAgain(String),
    /// Show the copy of its data from before an update that couldn't move it.
    ShowBackup(String),
    /// Go back from a workspace elsewhere that didn't open, to the window it took the place of.
    GoBack(String),
}

/// A saved workspace elsewhere, by the id the app keeps it by: what its window shows while it opens.
pub type Elsewhere = Rc<dyn Fn(&str) -> Option<althar_client::elsewhere::model::RemoteWorkspace>>;

/// The workspaces' menu at the end of the bar, for the workspace the window is on, where the app gives one.
pub type MenuOf =
    Rc<dyn Fn(&str, &App) -> Option<crate::features::workspaces::menu_view::WorkspacesMenu>>;

/// A screen the window keeps.
#[derive(Clone)]
pub enum Screen {
    Home(Entity<HomeScreen>),
    /// A project's screen: its conversation beside its board.
    Board(Entity<ProjectScreen>),
    Thread(Entity<TaskScreen>),
    Settings(Entity<SettingsScreen>),
    New(Entity<NewProjectScreen>),
}

impl Screen {
    fn ready(&self, cx: &App) -> bool {
        match self {
            Screen::Home(home) => home.read(cx).ready(),
            Screen::Board(board) => board.read(cx).ready(),
            Screen::Thread(thread) => thread.read(cx).ready(),
            Screen::Settings(settings) => settings.read(cx).ready(),
            Screen::New(new) => new.read(cx).ready(),
        }
    }

    fn set_shown(&self, shown: bool, cx: &mut App) {
        match self {
            Screen::Home(home) => home.update(cx, |home, cx| home.set_shown(shown, cx)),
            Screen::Board(board) => board.update(cx, |board, cx| board.set_shown(shown, cx)),
            Screen::Thread(thread) => thread.update(cx, |thread, cx| thread.set_shown(shown, cx)),
            Screen::Settings(settings) => {
                settings.update(cx, |settings, cx| settings.set_shown(shown, cx))
            }
            // What it holds is the person's, read on whether it shows or not.
            Screen::New(_) => {}
        }
    }

    fn view(&self) -> AnyView {
        match self {
            Screen::Home(home) => home.clone().into(),
            Screen::Board(board) => board.clone().into(),
            Screen::Thread(thread) => thread.clone().into(),
            Screen::Settings(settings) => settings.clone().into(),
            Screen::New(new) => new.clone().into(),
        }
    }
}

/// Which of the person's ways of reaching for a place: each rests apart, so one moving on leaves the other's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reach {
    Pointer,
    Focus,
}

/// What the window does once, when it comes to it.
type Then = Box<dyn FnOnce(&mut App)>;

/// Who does what the person asks of a workspace.
type Asks = Rc<dyn Fn(Ask, &mut App)>;

pub struct WindowView {
    workspaces: Rc<Workspaces>,
    /// The window's own buttons in its bar, as the desktop has them.
    pub(super) chrome: super::WindowChrome,
    /// Each workspace whose store is open, said changed as it moves.
    lives: HashMap<String, (Entity<Live>, Subscription)>,
    navigator: Navigator,
    /// The projects' tabs, kept between launches as the renderer kept them (`althar.tabs`).
    tabs: Tabs,
    /// What the window keeps on disk, for the screens that keep the person's habits (the board's lanes and order).
    saved: Saved,
    /// What the screens ask of the app itself.
    host: Hosted,
    /// The first screen, while this computer has no project yet, and over the one made on its way until it opens it.
    start: Option<(Entity<StartScreen>, Subscription)>,
    /// Which project's coordinator is asked for, in each workspace: Home says words to one, its project's screen takes
    /// them.
    coordinators: HashMap<String, Coordinators>,
    /// The app's own preferences, one store for every screen.
    preferences: Rc<PreferenceStore>,
    /// What the settings hold from one section to another, in each workspace, while their tab is open.
    settings: HashMap<String, Entity<SettingsState>>,
    /// The project being made, one a window, while its tab is open: the same whichever tab the person went to meanwhile.
    new_project: Option<Entity<NewProjectScreen>>,
    /// It was made, or its tab closed: its page stays until the next one shows, then goes.
    leaving_new: bool,
    /// Each workspace's finder, once it was opened: drawn over the window, closed or not, so what it says shows.
    finders: HashMap<String, Entity<FinderOverlay>>,
    /// The screens made, by their key: those kept, the one opening, and the one read ahead.
    screens: HashMap<String, Screen>,
    /// Which made screens are told they show, so each is told once as that changes.
    shown: HashMap<String, bool>,
    /// Each made screen, heard as it changes: the one opening may show now, and the first may be drawn.
    observing: HashMap<String, Subscription>,
    pointer: Resting,
    focus: Resting,
    shows: Shows,
    goes: Goes,
    asks: Option<Asks>,
    /// The saved workspaces elsewhere, which a place on one shows as it opens.
    elsewhere: Option<Elsewhere>,
    workspaces_menu: Option<MenuOf>,
    started: Instant,
    /// Once the first screen shows as itself: what the window says then, once.
    first_screen: Option<Then>,
    looking: Option<Task<()>>,
    /// The window's listener on the workspaces, and what hears it on this thread.
    hearing: u64,
    /// Parked in its OS window behind another (`views::Frame`): kept alive, every screen hidden, until it shows again.
    parked: bool,
    /// The OS window it was last drawn in: the keys heard there are its own.
    drawn_in: Option<WindowId>,
    _hearing: Task<()>,
    _keys: Subscription,
}

impl WindowView {
    /// The window on `workspaces`, its own state (its tabs among it) kept in `saved`.
    pub fn new(
        workspaces: Rc<Workspaces>,
        saved: Saved,
        host: Hosted,
        cx: &mut Context<WindowView>,
    ) -> WindowView {
        let me = cx.entity().downgrade();
        let goes = Goes::new(move |going, cx| {
            let _ = me.update(cx, |this, cx| this.going(going, cx));
        });
        // A workspace moves from inside whatever the app was doing: heard once that is over, on this thread.
        let (moved, heard) = async_channel::unbounded::<String>();
        let hearing = workspaces.subscribe(move |id| {
            let _ = moved.try_send(id.to_owned());
        });
        let _hearing = cx.spawn(async move |this, cx| {
            while let Ok(id) = heard.recv().await {
                if this
                    .update(cx, |this, cx| this.workspace_moved(&id, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        let mut window = WindowView {
            workspaces: workspaces.clone(),
            chrome: super::WindowChrome::default(),
            lives: HashMap::new(),
            navigator: Navigator::new(),
            tabs: Tabs::new(saved.clone()),
            saved,
            preferences: PreferenceStore::new(host.clone()),
            settings: HashMap::new(),
            new_project: None,
            leaving_new: false,
            host,
            start: None,
            coordinators: HashMap::new(),
            finders: HashMap::new(),
            screens: HashMap::new(),
            shown: HashMap::new(),
            observing: HashMap::new(),
            pointer: Resting::default(),
            focus: Resting::default(),
            shows: Shows::Screen,
            goes,
            asks: None,
            elsewhere: None,
            workspaces_menu: None,
            started: cx.background_executor().now(),
            first_screen: None,
            looking: None,
            hearing,
            parked: false,
            drawn_in: None,
            _keys: cx.observe_keystrokes(Self::heard_key),
            _hearing,
        };
        window.tabs_kept();
        for id in workspaces.ids() {
            window.workspace_moved(&id, cx);
        }
        window
    }

    /// What to do once the first screen shows as itself.
    pub fn on_first_screen(&mut self, then: impl FnOnce(&mut App) + 'static) {
        self.first_screen = Some(Box::new(then));
    }

    /// Who does what the person asks of a workspace that couldn't open.
    pub fn on_ask(&mut self, asks: impl Fn(Ask, &mut App) + 'static) {
        self.asks = Some(Rc::new(asks));
    }

    /// What tells a saved workspace elsewhere by its id, so a place on one shows it as it opens.
    pub fn on_elsewhere(
        &mut self,
        elsewhere: impl Fn(&str) -> Option<althar_client::elsewhere::model::RemoteWorkspace> + 'static,
    ) {
        self.elsewhere = Some(Rc::new(elsewhere));
    }

    /// What makes the workspaces' menu at the end of the bar, for the workspace the window is on.
    pub fn on_workspaces_menu(
        &mut self,
        menu: impl Fn(&str, &App) -> Option<crate::features::workspaces::menu_view::WorkspacesMenu>
        + 'static,
    ) {
        self.workspaces_menu = Some(Rc::new(menu));
    }

    /// The store of the workspace the place asked for is on, once it is open.
    pub fn live(&self) -> Option<&Entity<Live>> {
        self.live_of(&self.navigator.asked().workspace)
    }

    fn live_of(&self, workspace: &str) -> Option<&Entity<Live>> {
        self.lives.get(workspace).map(|(live, _)| live)
    }

    pub fn navigator(&self) -> &Navigator {
        &self.navigator
    }

    pub fn workspaces(&self) -> &Rc<Workspaces> {
        &self.workspaces
    }

    fn now(&self, cx: &App) -> u64 {
        cx.background_executor()
            .now()
            .saturating_duration_since(self.started)
            .as_millis() as u64
    }

    /// A workspace moved: its store, newly open, is heard, and what waits on it is made.
    fn workspace_moved(&mut self, id: &str, cx: &mut Context<WindowView>) {
        if !self.lives.contains_key(id)
            && let Some(workspace) = self.workspaces.workspace(id)
        {
            let live = Live::new(workspace, cx);
            let observing = cx.observe(&live, |this: &mut WindowView, _, cx| this.moved(cx));
            self.lives.insert(id.to_owned(), (live, observing));
            self.sync(cx);
            self.moved(cx);
        }
        cx.notify();
    }

    /// Goes to a place: shown at once where its screen is ready, else once it is, the screen before staying meanwhile
    /// and its outline showing from its time. A place on a workspace not open yet opens once it is.
    pub fn go(&mut self, place: Place, cx: &mut Context<WindowView>) {
        let place = self.not_home(place);
        let Some(key) = key_of(&place) else {
            // A page and Althar's own tab are later screens.
            return;
        };
        let ready = match self.screen(&key, &place, cx) {
            Some(screen) => {
                screen.set_shown(true, cx);
                self.shown.insert(key, true);
                screen.ready(cx)
            }
            None => false,
        };
        // Gone elsewhere from the first screen, its project made: it is over.
        if !matches!(place.at, At::Home { .. })
            && let Some((start, _)) = &self.start
        {
            start.clone().update(cx, |start, cx| start.left(cx));
        }
        let now = self.now(cx);
        self.keep_tab(&place, cx);
        self.navigator.go(place, now, ready);
        if self.navigator.opening() {
            self.shows = Shows::Before;
            self.look(cx);
        } else {
            self.shows = Shows::Screen;
        }
        self.sync(cx);
        cx.notify();
    }

    /// The screen of the place asked for, where it is made.
    pub fn asked_screen(&self) -> Option<&Screen> {
        key_of(self.navigator.asked()).and_then(|key| self.screens.get(&key))
    }

    fn shown_screen(&self) -> Option<Screen> {
        self.screens.get(self.navigator.shown()?).cloned()
    }

    /// The task's conversation on show, where one is.
    pub fn shown_thread(&self) -> Option<Entity<TaskScreen>> {
        let shown = self.navigator.shown()?;
        match self.screens.get(shown)? {
            Screen::Thread(thread) => Some(thread.clone()),
            _ => None,
        }
    }

    /// Nothing moves: no place opening, the store reading nothing, and the conversation on show reading no earlier
    /// page. What a test waits for before it measures.
    pub fn still(&self, cx: &App) -> bool {
        let Some(live) = self.live() else {
            return false;
        };
        let busy = live.read(cx).workspace().synced().busy();
        !self.navigator.opening()
            && !busy.gathering
            && !busy.reading
            && self
                .shown_thread()
                .is_none_or(|thread| !thread.read(cx).reading_earlier())
    }

    fn going(&mut self, going: Going, cx: &mut Context<WindowView>) {
        match going {
            Going::To(place) => self.go(place, cx),
            Going::Rests(place) => self.rests(Reach::Pointer, place, cx),
            Going::Pressed(place) => self.pressed(place, cx),
            Going::Focused(place) => self.rests(Reach::Focus, Some(place), cx),
            Going::FocusLeft(place) => {
                if let Some(key) = key_of(&place) {
                    self.focus.leave(&key);
                }
            }
            Going::LeaveHomeChat(workspace) => self.navigator.leave_home_chat(&workspace),
            Going::CloseTab(tab) => self.close_tab(tab, cx),
            Going::OpenHome(place) => {
                self.tabs.change(tabs::home_opened);
                self.go(place, cx);
            }
            Going::CloseHome => self.close_home(cx),
            Going::OpenSettings(section) => {
                let section = section
                    .or_else(|| self.tabs.kept()?.settings)
                    .unwrap_or_else(|| tabs::FIRST_SECTION.to_owned());
                self.go(Place::on(HERE, At::Settings { section }), cx);
            }
            Going::CloseSettings => {
                self.tabs.change(tabs::settings_closed);
                self.settings.remove(HERE);
                if matches!(self.navigator.asked().at, At::Settings { .. }) {
                    let next = self.first_tab().unwrap_or_else(Self::bare_home);
                    self.go(next, cx);
                }
                cx.notify();
            }
            Going::NewProject => {
                self.let_new_go();
                self.go(Place::on(HERE, At::New), cx);
            }
            Going::CloseNew => self.close_new(cx),
            Going::Made(project_id) => {
                self.leaving_new = true;
                self.go(Place::project(project_id).in_workspace(HERE), cx);
            }
        }
    }

    /// The new project's tab closes: nothing is made, and where it had the window, the last project's tab has it, else
    /// the home.
    fn close_new(&mut self, cx: &mut Context<WindowView>) {
        let Some(new) = &self.new_project else { return };
        new.read(cx).close();
        self.leaving_new = true;
        if self.navigator.asked().at == At::New {
            let last = self
                .navigator
                .tabs()
                .iter()
                .rfind(|tab| tab.workspace == HERE);
            let next = last.cloned().unwrap_or_else(Self::bare_home);
            self.go(next, cx);
        }
        self.sync(cx);
        cx.notify();
    }

    /// The page of a project made or let go goes, once it isn't on show.
    fn let_new_go(&mut self) {
        if std::mem::take(&mut self.leaving_new) {
            self.new_project = None;
            self.navigator.close_new();
            if let Some(key) = key_of(&Place::on(HERE, At::New)) {
                self.screens.remove(&key);
                self.shown.remove(&key);
                self.observing.remove(&key);
            }
        }
    }

    /// This computer's Home, with nothing asked of it.
    fn bare_home() -> Place {
        Place::on(HERE, At::Home { chat: None })
    }

    /// The first project's tab here, as it opens; none where no project has one.
    fn first_tab(&self) -> Option<Place> {
        self.navigator
            .tabs()
            .iter()
            .find(|tab| tab.workspace == HERE)
            .cloned()
    }

    /// Home's tab closes, where another is left to have the window: the first project's, else the settings'.
    fn close_home(&mut self, cx: &mut Context<WindowView>) {
        let next = self.first_tab().or_else(|| {
            let section = self.tabs.kept()?.settings?;
            Some(Place::on(HERE, At::Settings { section }))
        });
        let Some(next) = next else { return };
        self.tabs.change(tabs::home_dismissed);
        let asked = self.navigator.asked();
        if asked.workspace == HERE && matches!(asked.at, At::Home { .. }) {
            self.go(next, cx);
        }
        cx.notify();
    }

    /// Where this computer's Home is dismissed, the window never rests on it while a project has a tab: a launch starts
    /// there, and so does what goes home on its own.
    fn not_home(&self, place: Place) -> Place {
        let dismissed = place.workspace == HERE
            && matches!(place.at, At::Home { .. })
            && self
                .tabs
                .kept()
                .is_some_and(|kept| kept.home == Some(false));
        match self.first_tab().filter(|_| dismissed) {
            Some(first) => first,
            None => place,
        }
    }

    /// A project's tab closes: kept closed, its screens let go, and where it was on show, the tab after it takes the
    /// window, else the one before, else the home (`after_closing`).
    fn close_tab(&mut self, tab: Place, cx: &mut Context<WindowView>) {
        let Some(project_id) = tab.project_id().map(str::to_owned) else {
            return;
        };
        let next = self.navigator.after_closing(&tab);
        // The last project's tab gone, the window falls back to Home, shown again rather than still dismissed.
        if self.first_tab().as_ref() == Some(&tab)
            && self
                .navigator
                .tabs()
                .iter()
                .filter(|one| one.workspace == HERE)
                .count()
                == 1
        {
            self.tabs.change(tabs::home_opened);
        }
        if let Some(next) = next {
            self.go(next, cx);
        }
        self.tabs.change(|kept| tabs::closed(kept, &project_id));
        // Its tasks' screens go with it, as the tabs learnt each task's project.
        let threads = self.tabs.get();
        self.navigator.close_tab(&tab, |place| match &place.at {
            At::Thread { thread_id } => {
                place.workspace == tab.workspace
                    && threads.project_of(thread_id) == Some(project_id.as_str())
            }
            _ => false,
        });
        cx.notify();
    }

    fn resting(&mut self, reach: Reach) -> &mut Resting {
        match reach {
            Reach::Pointer => &mut self.pointer,
            Reach::Focus => &mut self.focus,
        }
    }

    /// The pointer or the focus rests on a place: once it stays there for `REST`, its task is read; once read, if it
    /// still rests there, its screen is made ahead, hidden, so the click shows it as a kept one shows again. A screen
    /// kept already is read all the same: it may be out of date.
    fn rests(&mut self, reach: Reach, place: Option<Place>, cx: &mut Context<WindowView>) {
        let key = place.as_ref().and_then(key_of);
        let Some(rest) = self.resting(reach).settle(key.as_deref()) else {
            return;
        };
        let (Some(place), Some(key)) = (place, key) else {
            return;
        };
        let timer = cx.background_executor().timer(Duration::from_millis(REST));
        cx.spawn(async move |this, cx| {
            timer.await;
            let read = this.update(cx, |this, cx| {
                this.resting(reach)
                    .still(&key, rest)
                    .then(|| this.read_ahead(&place, cx))
                    .flatten()
            });
            let Ok(Some(read)) = read else {
                return;
            };
            read.await;
            let _ = this.update(cx, |this, cx| {
                if this.resting(reach).still(&key, rest)
                    && this.lives.contains_key(&place.workspace)
                {
                    this.navigator.prepare(&place);
                    this.sync(cx);
                }
            });
        })
        .detach();
    }

    /// The pointer presses on a place: its task is read at once, its click on its way, and not again as the pointer
    /// goes on resting there. Its screen isn't made ahead: the click follows too soon for that.
    fn pressed(&mut self, place: Place, cx: &mut Context<WindowView>) {
        let Some(key) = key_of(&place) else {
            return;
        };
        self.pointer.press(&key);
        if let Some(read) = self.read_ahead(&place, cx) {
            cx.spawn(async move |_, _| read.await).detach();
        }
    }

    /// Reads a task's thread ahead: held until read, then let go, the store keeping it. Only a task's: nothing else
    /// is read ahead.
    fn read_ahead(&self, place: &Place, cx: &App) -> Option<BoxedLocal<()>> {
        let At::Thread { thread_id } = &place.at else {
            return None;
        };
        let workspace = self.live_of(&place.workspace)?.read(cx).workspace().clone();
        let key = CollectionKey::items(thread_id.clone());
        let hold = workspace.synced().hold(key.clone());
        Some(
            async move {
                hold.await;
                workspace.synced().release(&key);
            }
            .boxed_local(),
        )
    }

    /// Parks the window behind another in its OS window, or shows it again: parked, its screens are told they are
    /// hidden, and read nothing as their stores move; shown, the one on show is told again.
    pub fn set_parked(&mut self, parked: bool, cx: &mut Context<WindowView>) {
        if self.parked != parked {
            self.parked = parked;
            self.sync(cx);
            cx.notify();
        }
    }

    pub fn parked(&self) -> bool {
        self.parked
    }

    /// The window's tabs.
    pub fn kept_tabs(&self) -> &Tabs {
        &self.tabs
    }

    /// The projects' tabs, as kept: on this computer's workspace, as the renderer's window was on one.
    fn tabs_kept(&mut self) {
        let open = self.tabs.kept().map(|kept| kept.open).unwrap_or_default();
        self.navigator.set_tabs(
            open.into_iter()
                .map(|id| Place::project(id).in_workspace(HERE))
                .collect(),
        );
    }

    /// A workspace's projects, once its store has read them whole.
    pub fn projects_of(&self, workspace: &str, cx: &App) -> Option<Vec<ProjectSummary>> {
        let (live, _) = self.lives.get(workspace)?;
        let snapshot = live.read(cx).workspace().synced().snapshot();
        let listed = snapshot.collections.get(&CollectionKey::Projects.name())?;
        if !(listed.read && listed.whole) {
            return None;
        }
        Some(
            listed
                .members
                .iter()
                .filter_map(|member| snapshot.projects.get(member.id()))
                .filter_map(|project| {
                    serde_json::from_value(project.field("project")?.clone()).ok()
                })
                .collect(),
        )
    }

    /// Once this computer's projects are read: the tabs a window opens with where it kept none (the busy projects, else
    /// the one worked in last), and those of projects removed since forgotten.
    fn seed_tabs(&mut self, cx: &mut Context<WindowView>) {
        let Some(projects) = self.projects_of(HERE, cx) else {
            return;
        };
        let known: BTreeSet<String> = projects.iter().map(|project| project.id.clone()).collect();
        let before = self.tabs.kept();
        self.tabs.seed(tabs::first_open(&projects), &known);
        if self.tabs.kept() != before {
            self.tabs_kept();
        }
        // A launch starts at Home: dismissed, it gives way to the first project kept, once those are known.
        let asked = self.navigator.asked().clone();
        let next = self.not_home(asked.clone());
        if next != asked {
            self.go(next, cx);
        }
    }

    /// Keeps where the window went among its tabs: a project's tab and where in it, a task's project's, the settings'
    /// section.
    fn keep_tab(&mut self, place: &Place, cx: &App) {
        if place.workspace != HERE {
            return;
        }
        match &place.at {
            At::Project { project_id, .. } => self
                .tabs
                .change(|kept| tabs::arrived(kept, project_id, TabPlace::Project)),
            At::Thread { thread_id } => {
                let project = self.lives.get(HERE).and_then(|(live, _)| {
                    let snapshot = live.read(cx).workspace().synced().snapshot();
                    crate::models::thread::project_of_thread(thread_id, &snapshot)
                });
                if let Some(project_id) = project {
                    self.tabs.visit(thread_id, &project_id);
                    self.tabs.change(|kept| {
                        tabs::arrived(
                            kept,
                            &project_id,
                            TabPlace::Thread {
                                thread_id: thread_id.clone(),
                            },
                        )
                    });
                }
            }
            At::Settings { section } => self.tabs.change(|kept| tabs::settings_on(kept, section)),
            _ => {}
        }
    }

    /// The store moved, or a screen with it: a place opening may show now, and the first screen may be drawn.
    fn moved(&mut self, cx: &mut Context<WindowView>) {
        self.seed_tabs(cx);
        self.begin(cx);
        if self.navigator.opening() {
            self.look(cx);
        }
        self.first_screen(cx);
    }

    /// The first screen, made once this computer's projects are read and there is none, and let go once it is over.
    fn begin(&mut self, cx: &mut Context<WindowView>) {
        if let Some((start, _)) = &self.start {
            if start.read(cx).ended() {
                self.start = None;
                cx.notify();
            }
            return;
        }
        // Not ported: a person with no project but chats with none has the home (`useChatsKept`).
        if self.navigator.asked().workspace != HERE
            || self
                .projects_of(HERE, cx)
                .is_none_or(|projects| !projects.is_empty())
        {
            return;
        }
        let Some(live) = self.live_of(HERE).cloned() else {
            return;
        };
        let (host, goes, saved) = (self.host.clone(), self.goes.clone(), self.saved.clone());
        let preferences = self.preferences.clone();
        let start = cx.new(|cx| StartScreen::new(live, host, goes, saved, &preferences, cx));
        let observing = cx.observe(&start, |this: &mut WindowView, _, cx| this.moved(cx));
        self.start = Some((start, observing));
        cx.notify();
    }

    /// The first screen, where the window is on it: this computer's home, before there is a project.
    pub fn starting(&self) -> Option<&Entity<StartScreen>> {
        let asked = self.navigator.asked();
        (asked.workspace == HERE && matches!(asked.at, At::Home { .. }))
            .then_some(self.start.as_ref())
            .flatten()
            .map(|(start, _)| start)
    }

    /// The window came back to the front.
    pub fn came_forward(&self, cx: &App) {
        if let Some(start) = self.starting() {
            return start.read(cx).came_forward();
        }
        if let Some(Screen::Settings(settings)) = self.asked_screen() {
            settings.read(cx).came_forward(cx);
        }
        if let Some(Screen::Board(board)) = self.asked_screen() {
            board.read(cx).came_forward(cx);
        }
        if let Some(new) = &self.new_project {
            new.read(cx).came_forward();
        }
    }

    fn look(&mut self, cx: &mut Context<WindowView>) {
        let ready = self.asked_screen().is_some_and(|screen| screen.ready(cx));
        let now = self.now(cx);
        let shows = self.navigator.look(now, ready);
        if shows != self.shows {
            self.shows = shows;
            cx.notify();
        }
        if shows == Shows::Screen {
            self.sync(cx);
        }
        self.looking = self.navigator.next_look(now, ready).map(|at| {
            let timer = cx
                .background_executor()
                .timer(Duration::from_millis(at.saturating_sub(now)));
            cx.spawn(async move |this, cx| {
                timer.await;
                let _ = this.update(cx, |this, cx| this.look(cx));
            })
        });
    }

    fn first_screen(&mut self, cx: &mut Context<WindowView>) {
        if self.first_screen.is_none() || self.navigator.opening() {
            return;
        }
        let shown = self
            .navigator
            .shown()
            .and_then(|key| self.screens.get(key))
            .is_some_and(|screen| screen.ready(cx))
            || self.starting().is_some();
        if shown && let Some(then) = self.first_screen.take() {
            cx.defer(then);
        }
    }

    /// The asks for a coordinator in a place's workspace, made the first time a screen of it is.
    fn coordinators_of(&mut self, place: &Place, live: &Entity<Live>, cx: &App) -> Coordinators {
        self.coordinators
            .entry(place.workspace.clone())
            .or_insert_with(|| {
                let runtime = live.read(cx).workspace().runtime().clone();
                Coordinators::new(&Scope::new(runtime, || {}))
            })
            .clone()
    }

    /// Another computer's workspace, by name.
    fn name_of(&self, workspace: &str) -> Option<String> {
        self.elsewhere
            .as_ref()
            .and_then(|elsewhere| elsewhere(workspace))
            .map(|one| one.name)
    }

    /// What a workspace's settings hold, made the first time they are opened, and let go as their tab closes.
    fn settings_state(
        &mut self,
        workspace: &str,
        live: &Entity<Live>,
        cx: &mut Context<WindowView>,
    ) -> Entity<SettingsState> {
        if let Some(state) = self.settings.get(workspace) {
            return state.clone();
        }
        let elsewhere = self.name_of(workspace);
        let (host, preferences) = (self.host.clone(), self.preferences.clone());
        let state = cx.new(|cx| SettingsState::new(live, host, &preferences, elsewhere, cx));
        self.settings.insert(workspace.to_owned(), state.clone());
        state
    }

    /// The screen of a place, made the first time it is asked for; none while its workspace's store isn't open.
    fn screen(&mut self, key: &str, place: &Place, cx: &mut Context<WindowView>) -> Option<Screen> {
        if let Some(screen) = self.screens.get(key) {
            return Some(screen.clone());
        }
        let live = self.live_of(&place.workspace)?.clone();
        let goes = self.goes.clone();
        let screen = match &place.at {
            At::Project { project_id, .. } => {
                let project_id = project_id.clone();
                let (saved, coordinators) =
                    (self.saved.clone(), self.coordinators_of(place, &live, cx));
                let elsewhere = self.name_of(&place.workspace);
                let (host, of, went) = (self.host.clone(), live.clone(), goes.clone());
                let settings: MakesSettings = Rc::new(move |project_id, board, cx| {
                    let (host, went) = (host.clone(), went.clone());
                    cx.new(|cx| {
                        let elsewhere = elsewhere.as_deref();
                        ProjectSettingsScreen::new(
                            project_id, &of, board, host, elsewhere, went, cx,
                        )
                    })
                });
                Screen::Board(cx.new(|cx| {
                    ProjectScreen::new(project_id, live, goes, saved, coordinators, settings, cx)
                }))
            }
            At::Thread { thread_id } => {
                let (thread_id, saved) = (thread_id.clone(), self.saved.clone());
                Screen::Thread(cx.new(|cx| TaskScreen::new(thread_id, live, goes, saved, cx)))
            }
            At::Settings { section } => {
                let state = self.settings_state(&place.workspace, &live, cx);
                Screen::Settings(cx.new(|cx| SettingsScreen::new(section, state, goes, cx)))
            }
            At::New => {
                let (host, saved) = (self.host.clone(), self.saved.clone());
                let new = cx.new(|cx| NewProjectScreen::new(live, host, goes, saved, cx));
                self.new_project = Some(new.clone());
                Screen::New(new)
            }
            _ => {
                let (saved, coordinators) =
                    (self.saved.clone(), self.coordinators_of(place, &live, cx));
                Screen::Home(cx.new(|cx| HomeScreen::new(live, goes, saved, coordinators, cx)))
            }
        };
        let observing = match &screen {
            Screen::Home(home) => cx.observe(home, |this: &mut WindowView, _, cx| this.moved(cx)),
            Screen::Board(board) => {
                cx.observe(board, |this: &mut WindowView, _, cx| this.moved(cx))
            }
            Screen::Thread(thread) => {
                cx.observe(thread, |this: &mut WindowView, _, cx| this.moved(cx))
            }
            Screen::Settings(settings) => {
                cx.observe(settings, |this: &mut WindowView, _, cx| this.moved(cx))
            }
            // Its tab is named and coloured as it is.
            Screen::New(new) => cx.observe(new, |_: &mut WindowView, _, cx| cx.notify()),
        };
        self.screens.insert(key.to_owned(), screen.clone());
        self.shown.insert(key.to_owned(), false);
        self.observing.insert(key.to_owned(), observing);
        Some(screen)
    }

    /// Makes the screens kept, opening and read ahead whose workspace is open, lets go of the others, and tells each
    /// whether it shows: the one on show, and the one opening, which reads what it shows meanwhile.
    fn sync(&mut self, cx: &mut Context<WindowView>) {
        let new = key_of(&Place::on(HERE, At::New));
        if self.navigator.asked().at != At::New && self.navigator.shown() != new.as_deref() {
            self.let_new_go();
        }
        let mut wanted: Vec<(String, Place)> = self
            .navigator
            .kept()
            .screens()
            .iter()
            .map(|kept| (kept.key.clone(), kept.place.clone()))
            .collect();
        if let Some(ahead) = self.navigator.kept().ahead() {
            wanted.push((ahead.key.clone(), ahead.place.clone()));
        }
        let asked = self.navigator.asked().clone();
        let asked_key = key_of(&asked);
        if let Some(key) = &asked_key {
            wanted.push((key.clone(), asked));
        }
        for (key, place) in &wanted {
            self.screen(key, place, cx);
        }
        self.screens
            .retain(|key, _| wanted.iter().any(|(one, _)| one == key));
        self.shown
            .retain(|key, _| wanted.iter().any(|(one, _)| one == key));
        self.observing
            .retain(|key, _| wanted.iter().any(|(one, _)| one == key));
        let shown = self.navigator.shown().map(str::to_owned);
        let opening = self.navigator.opening();
        let screens: Vec<(String, Screen)> = self
            .screens
            .iter()
            .map(|(key, screen)| (key.clone(), screen.clone()))
            .collect();
        for (key, screen) in screens {
            let shows = !self.parked
                && (shown.as_deref() == Some(key.as_str())
                    || (opening && asked_key.as_deref() == Some(key.as_str())));
            if self.shown.get(&key) != Some(&shows) {
                self.shown.insert(key, shows);
                screen.set_shown(shows, cx);
            }
        }
        self.first_screen(cx);
    }

    fn tabs(&self, window: &Window, cx: &App) -> impl IntoElement + use<> {
        use althar_kit_chrome::project_tabs::{
            ProjectTab, ProjectTabs, ProjectTabsProps, SettingsTab,
        };
        let asked = self.navigator.asked();
        let workspace = asked.workspace.clone();
        let home_on = matches!(asked.at, At::Home { .. });
        // Home opens on the chat it had open, until it lets that go.
        let home = Place::on(
            workspace.clone(),
            At::Home {
                chat: self.navigator.home_chat(&workspace).map(str::to_owned),
            },
        );
        let projects = self.live_of(&workspace).map(|live| {
            live.read(cx)
                .workspace()
                .synced()
                .snapshot()
                .projects
                .clone()
        });
        let mut places: Vec<(String, Place)> = Vec::new();
        let mut tabs = Vec::new();
        for tab in self.navigator.tabs() {
            let Some(project_id) = tab.project_id() else {
                continue;
            };
            if tab.workspace != workspace {
                continue;
            }
            let project = projects
                .as_ref()
                .and_then(|projects| projects.get(project_id));
            // What is listed of it, as the store keeps it.
            let listed = project.and_then(|project| project.field("project"));
            let ink = listed
                .and_then(|listed| listed.get("ink").cloned())
                .and_then(|ink| serde_json::from_value(ink).ok())
                .unwrap_or(althar_kit::foundations::ProjectInk::Clay);
            tabs.push(ProjectTab {
                id: project_id.to_owned().into(),
                name: project
                    .map(|project| name_of(project))
                    .unwrap_or_default()
                    .into(),
                seed: project_id.to_owned().into(),
                ink,
                running: listed
                    .and_then(|listed| listed.get("working"))
                    .and_then(serde_json::Value::as_f64)
                    .is_some_and(|working| working > 0.0),
                yours: 0,
                fixed: false,
            });
            places.push((project_id.to_owned(), tab.clone()));
        }
        // The project being made, at the end; once made, its own tab has its id, and stands in its place.
        let making = self
            .new_project
            .as_ref()
            .filter(|_| workspace == HERE && !self.leaving_new)
            .and_then(|new| new.read(cx).tab());
        let making_id = making.as_ref().map(|making| making.id.clone());
        let has_projects = !tabs.is_empty();
        if let Some(making) = making {
            tabs.push(ProjectTab {
                seed: making.id.clone().into(),
                id: making.id.clone().into(),
                name: making.name.into(),
                ink: making.ink,
                running: false,
                yours: 0,
                fixed: true,
            });
            places.push((making.id, Place::on(HERE, At::New)));
        }
        let on_new = asked.at == At::New;
        let kept = (workspace == HERE).then(|| self.tabs.kept()).flatten();
        let on_settings = matches!(asked.at, At::Settings { .. });
        let settings_open =
            on_settings || kept.as_ref().is_some_and(|kept| kept.settings.is_some());
        let dismissed = kept.is_some_and(|kept| kept.home == Some(false));
        let closes_home = workspace == HERE && (has_projects || on_new || settings_open);
        let props = ProjectTabsProps {
            home: !dismissed || (home_on && !has_projects),
            settings: settings_open.then_some(SettingsTab {
                current: on_settings,
            }),
            // The home's tab has the window where no project's does.
            current: (!home_on)
                .then(|| {
                    let id = asked.project_id().map(str::to_owned);
                    id.or_else(|| making_id.clone().filter(|_| on_new))
                        .map(Into::into)
                })
                .flatten(),
            tabs,
            lights: self.chrome.lights_in(window),
            controls: self.chrome.controls.clone(),
            maximized: window.is_maximized(),
            ..ProjectTabsProps::default()
        };
        let places = Rc::new(places);
        let (selecting, closing) = (self.goes.clone(), self.goes.clone());
        let closes = places.clone();
        let starting = self.goes.clone();
        let (opening, open_home) = (self.goes.clone(), home.clone());
        let (homing, settling, unsettling) =
            (self.goes.clone(), self.goes.clone(), self.goes.clone());
        self.chrome
            .wired(ProjectTabs::new("tabs", props))
            .on_open_home(move |_, cx| opening.tell(Going::OpenHome(open_home.clone()), cx))
            .when(closes_home, |bar| {
                bar.on_close_home(move |_, cx| homing.tell(Going::CloseHome, cx))
            })
            .on_select_settings(move |_, cx| settling.tell(Going::OpenSettings(None), cx))
            .on_close_settings(move |_, cx| unsettling.tell(Going::CloseSettings, cx))
            // Projects are made on this computer's workspace; one elsewhere's come with its new project page.
            .when(workspace == HERE, |bar| {
                bar.on_new_project(move |_, cx| starting.tell(Going::NewProject, cx))
            })
            .on_select(move |id, _, cx| {
                let place = match id {
                    None => return selecting.tell(Going::OpenHome(home.clone()), cx),
                    Some(id) => places
                        .iter()
                        .find(|(one, _)| *one == id.as_ref())
                        .map(|(_, place)| place.clone()),
                };
                if let Some(place) = place {
                    selecting.go(place, cx);
                }
            })
            .on_close(move |id, _, cx| {
                if let Some((_, place)) = closes.iter().find(|(one, _)| *one == id.as_ref()) {
                    let going = match place.at {
                        At::New => Going::CloseNew,
                        _ => Going::CloseTab(place.clone()),
                    };
                    closing.tell(going, cx);
                }
            })
            .when_some(
                self.workspaces_menu
                    .as_ref()
                    .and_then(|menu| menu(&workspace, cx)),
                |bar, menu| {
                    bar.end(crate::features::workspaces::menu_view::workspaces_menu(
                        menu,
                    ))
                },
            )
    }

    /// The outline of the place opening, from 150 ms: what a screen reader hears it is reading.
    fn outline(&self) -> impl IntoElement + use<> {
        let pending = words().app.shared.pending;
        let reading = match self.navigator.asked().at {
            At::Thread { .. } => pending.thread,
            At::Home { .. } => pending.home,
            _ => pending.page,
        };
        centred(reading.to_owned(), Vec::new(), Vec::new())
    }

    /// A button that asks the app something of a workspace.
    fn ask(&self, id: &'static str, label: &'static str, ask: Ask) -> impl IntoElement + use<> {
        let theme = theme();
        let asks = self.asks.clone();
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .on_click(move |_, _, cx| {
                if let Some(asks) = &asks {
                    asks(ask.clone(), cx);
                }
            })
            .px(px(EDGE))
            .py(px(GAP / 2.))
            .rounded(px(althar_tokens::R))
            .bg(colour(theme.ink_fill))
            .text_color(colour(theme.on_ink))
            .text_size(style::text())
            .font_weight(FontWeight::MEDIUM)
            .child(label)
            .test_support()
    }

    /// What shows in the window's place while its workspace isn't open, and why where it can't (the kit's openings:
    /// `OpenFailed`, `ProfileInUse`, `DataNotMoved`); none once it is.
    fn opening(&self, workspace: &str) -> Option<gpui_kit::AnyElement> {
        let screens = words().kit.screens;
        let id = workspace.to_owned();
        let standing = self.workspaces.standing(workspace);
        // A workspace elsewhere shows itself as it opens, or why it didn't (`WorkspaceOpening`).
        if let Some(saved) = self
            .elsewhere
            .as_ref()
            .and_then(|elsewhere| elsewhere(workspace))
            && !(self.lives.contains_key(workspace)
                && matches!(
                    standing,
                    Some(
                        Standing::Connected
                            | Standing::Reconnecting
                            | Standing::Disconnected { .. }
                    )
                ))
        {
            let problem = match &standing {
                Some(Standing::Failed { reason } | Standing::Disconnected { reason }) => {
                    Some(reason.clone())
                }
                _ => None,
            };
            let ask =
                |what: fn(String) -> Ask| -> crate::features::workspaces::opening_view::Asked {
                    let asks = self.asks.clone();
                    let id = id.clone();
                    Box::new(move |_, cx| {
                        if let Some(asks) = &asks {
                            asks(what(id.clone()), cx);
                        }
                    })
                };
            return Some(
                crate::features::workspaces::opening_view::workspace_opening(
                    &saved,
                    problem,
                    ask(Ask::GoBack),
                    ask(Ask::TryAgain),
                ),
            );
        }
        Some(match standing {
            Some(Standing::Connected | Standing::Reconnecting | Standing::Disconnected { .. })
                if self.lives.contains_key(workspace) =>
            {
                return None;
            }
            Some(Standing::Reconnecting) => centred(
                words()
                    .app
                    .connections
                    .workspace_menu
                    .reconnecting
                    .to_owned(),
                Vec::new(),
                Vec::new(),
            )
            .into_any_element(),
            Some(Standing::Failed { reason } | Standing::Disconnected { reason }) => centred(
                screens.open_failed.title.to_owned(),
                vec![reason],
                vec![
                    self.ask("try-again", screens.open_failed.retry, Ask::TryAgain(id))
                        .into_any_element(),
                ],
            )
            .into_any_element(),
            Some(Standing::Stopped(Stop::ProfileInUse { reason })) => centred(
                screens.profile_in_use.title.to_owned(),
                vec![reason, screens.profile_in_use.later.to_owned()],
                vec![
                    self.ask("try-again", screens.profile_in_use.retry, Ask::TryAgain(id))
                        .into_any_element(),
                ],
            )
            .into_any_element(),
            Some(Standing::Stopped(Stop::NotMoved {
                stopped,
                backup,
                reason,
            })) => {
                let moved = screens.data_not_moved;
                let safe = match (stopped, &backup) {
                    (NotMoved::Copying, _) => moved.not_copied,
                    (NotMoved::Moving, Some(_)) => moved.copied,
                    (NotMoved::Moving, None) => moved.untouched,
                };
                let mut lines = vec![safe.to_owned()];
                let mut asks = Vec::new();
                if let Some(backup) = backup {
                    lines.push(format!("{}: {backup}", moved.copy));
                    asks.push(
                        self.ask("show-backup", moved.show, Ask::ShowBackup(id))
                            .into_any_element(),
                    );
                }
                lines.push(format!("{}: {reason}", moved.stopped_by));
                centred(moved.title.to_owned(), lines, asks).into_any_element()
            }
            Some(Standing::Stopped(Stop::GaveUp { code })) => {
                let runtime = words().main.app.runtime;
                centred(
                    runtime.stopped_title.to_owned(),
                    vec![runtime.stopped(code.unwrap_or(-1) as f64)],
                    Vec::new(),
                )
                .into_any_element()
            }
            // Opening, or not known yet: the place it opens on, as it waits.
            _ => centred(
                words().app.shared.pending.page.to_owned(),
                Vec::new(),
                Vec::new(),
            )
            .into_any_element(),
        })
    }

    /// The finder of the workspace on show, made the first time it is asked for: opened, or closed where it is open.
    pub fn toggle_finder(&mut self, cx: &mut Context<WindowView>) {
        let place = self.navigator.asked().clone();
        if let Some(finder) = self.finders.get(&place.workspace) {
            finder.update(cx, |finder, cx| finder.toggle(cx));
        } else if let Some(live) = self.live_of(&place.workspace).cloned() {
            let (goes, saved) = (self.goes.clone(), self.saved.clone());
            let finder = cx.new(|cx| FinderOverlay::new(live, goes, saved, &place, cx));
            self.finders.insert(place.workspace.clone(), finder);
        }
        cx.notify();
    }

    /// A key nothing took, with nothing focused or where it is focused has no use for it: ⌘K opens the finder from
    /// anywhere, and the screen on show does its own.
    fn heard_key(
        &mut self,
        event: &KeystrokeEvent,
        window: &mut Window,
        cx: &mut Context<WindowView>,
    ) {
        if event.action.is_some() || self.drawn_in != Some(window.window_handle().window_id()) {
            return;
        }
        let keystroke = &event.keystroke;
        if self.own_key(keystroke, window, cx) {
            return;
        }
        let over = self
            .finders
            .get(&self.navigator.asked().workspace)
            .is_some_and(|finder| !finder.read(cx).closed());
        if over {
            return;
        }
        match self.shown_screen() {
            Some(Screen::Thread(thread)) => {
                thread.update(cx, |thread, cx| thread.pressed(keystroke, window, cx));
            }
            Some(Screen::Board(project)) => {
                project.update(cx, |project, cx| project.pressed(keystroke, window, cx));
            }
            _ => {}
        }
    }

    /// A key pressed where something in the window has the keys: the window's own are taken there.
    fn key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<WindowView>,
    ) {
        if self.own_key(&event.keystroke, window, cx) {
            cx.stop_propagation();
        }
    }

    /// The window's own keys, on whatever is open: whether this is one.
    fn own_key(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<WindowView>,
    ) -> bool {
        let modifiers = keystroke.modifiers;
        // ⌘K, or Ctrl+K off a Mac: the finder, over the window where the person is.
        if opens_finder(keystroke) {
            self.toggle_finder(cx);
            return true;
        }
        // ⇧⌘, or Ctrl+Shift+, off a Mac: Althar's settings, once the first screen is past. Not ported: ⌘, alone, the
        // quick settings (`QuickSettings.tsx`).
        if matches!(keystroke.key.as_str(), "," | "<")
            && (modifiers.platform || modifiers.control)
            && modifiers.shift
            && !modifiers.alt
            && self.starting().is_none()
        {
            self.going(Going::OpenSettings(None), cx);
            return true;
        }
        if keystroke.key != "tab" || modifiers.control || modifiers.alt || modifiers.platform {
            return false;
        }
        // Tab and Shift-Tab move the keys between what the window's screens can focus.
        if modifiers.shift {
            window.focus_prev(cx);
        } else {
            window.focus_next(cx);
        }
        true
    }
}

/// ⌘K, or Ctrl+K off a Mac.
fn opens_finder(keystroke: &Keystroke) -> bool {
    let modifiers = keystroke.modifiers;
    keystroke.key == "k" && (modifiers.platform || modifiers.control) && !modifiers.alt
}

impl Drop for WindowView {
    fn drop(&mut self) {
        self.workspaces.unsubscribe(self.hearing);
    }
}

/// A title in the middle of the window, a line or two under it, and what the person can do: what it waits for, or why
/// it stopped.
fn centred(title: String, lines: Vec<String>, asks: Vec<gpui_kit::AnyElement>) -> impl IntoElement {
    let theme = theme();
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(GAP))
        .bg(colour(theme.n_2))
        .child(
            div()
                .text_size(style::lede())
                .text_color(colour(theme.t_2))
                .child(SharedString::from(title)),
        )
        .children(lines.into_iter().map(|line| {
            div()
                .max_w(style::measure())
                .text_size(style::text())
                .text_color(colour(theme.t_3))
                .child(SharedString::from(line))
        }))
        .when(!asks.is_empty(), |centred| {
            centred.child(div().flex().gap(px(GAP)).children(asks))
        })
}

impl Render for WindowView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<WindowView>) -> impl IntoElement {
        self.drawn_in = Some(window.window_handle().window_id());
        let theme = theme();
        let root = div()
            .id("window")
            .size_full()
            .flex()
            .flex_col()
            .bg(colour(theme.n_2))
            // The kit's root type, its face among it, which each part of the kit inherits.
            .root_type(cx.theme())
            .on_key_down(cx.listener(Self::key_down));
        let workspace = self.navigator.asked().workspace.clone();
        if let Some(opening) = self.opening(&workspace) {
            return root.child(opening).children(
                self.chrome
                    .bare_bar(window)
                    .map(|bar| div().absolute().top_0().left_0().w_full().child(bar)),
            );
        }
        // Before there is a project the window is all page.
        if let Some(start) = self.starting() {
            return root.child(start.clone());
        }
        // Where the bar has the workspaces' chip, it says these itself, with Reconnect beside it.
        let standing = self
            .workspaces
            .standing(&workspace)
            .filter(|_| self.workspaces_menu.is_none());
        let reconnecting = standing == Some(Standing::Reconnecting);
        // A workspace elsewhere that dropped: its screens stay as they were, saying why, with Reconnect.
        let disconnected = match standing {
            Some(Standing::Disconnected { reason }) => Some(reason),
            _ => None,
        };
        let reconnect = disconnected.as_ref().map(|_| {
            self.ask(
                "reconnect",
                words().app.connections.workspace_menu.reconnect,
                Ask::TryAgain(workspace.clone()),
            )
        });
        let body = match self.shows {
            Shows::Outline => self.outline().into_any_element(),
            _ => self
                .navigator
                .shown()
                .and_then(|key| self.screens.get(key))
                .map(|screen| screen.view().into_any_element())
                .unwrap_or_else(|| div().into_any_element()),
        };
        root.child(self.tabs(window, cx))
            .when(reconnecting, |root| {
                // Its screens stay as they were, saying so, until it is back.
                root.child(
                    div()
                        .id("reconnecting")
                        .role(Role::Status)
                        .px(px(EDGE))
                        .py(px(GAP / 2.))
                        .bg(colour(theme.chrome))
                        .text_size(style::text())
                        .text_color(colour(theme.t_2))
                        .child(words().app.connections.workspace_menu.reconnecting)
                        .test_support(),
                )
            })
            .when_some(disconnected.zip(reconnect), |root, (reason, reconnect)| {
                root.child(
                    div()
                        .id("disconnected")
                        .role(Role::Status)
                        .flex()
                        .items_center()
                        .gap(px(GAP))
                        .px(px(EDGE))
                        .py(px(GAP / 2.))
                        .bg(colour(theme.chrome))
                        .text_size(style::text())
                        .text_color(colour(theme.t_2))
                        .child(format!(
                            "{}: {reason}",
                            words().app.connections.workspace_menu.disconnected
                        ))
                        .child(reconnect)
                        .test_support(),
                )
            })
            .child(div().flex_1().min_h_0().child(body))
            // Over the window, out of its flow: the box and its scrim take no room among the screens.
            .children(
                self.finder_over(&workspace)
                    .map(|finder| div().absolute().top_0().left_0().size_full().child(finder)),
            )
    }
}

impl WindowView {
    /// The finder of the workspace on show, over the window, once it was opened.
    fn finder_over(&self, workspace: &str) -> Option<Entity<FinderOverlay>> {
        self.finders.get(workspace).cloned()
    }
}
