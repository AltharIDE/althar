//! The window (the renderer's `shared/window` and its router): the projects open as tabs, the screen on show, the
//! screens kept hidden behind it as they were, the place opening while its screen is read (the screen before stays,
//! then an outline of the new one from 150 ms, for at least 300 ms), and a task read ahead as the person reaches for it
//! (`data/intent.ts`).
//!
//! Each place is on a workspace, and the window has the workspaces the app keeps (`Workspaces`): the place asked for
//! shows as its workspace stands. Opening, it says it is; connected, its screens; reconnecting, its screens as they
//! were, saying so; and where it couldn't open or stopped, why, with what the person can do (`Ask`), which the app
//! does.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use althar_client::elsewhere::model::WorkspaceProjectRemote;
use althar_client::reads::keys;
use althar_client::{HERE, NotMoved, Standing, Stop, Workspace, Workspaces};
use althar_contract::ProjectSummary;
use althar_kit::css::El;
use althar_kit::foundations::keys::{command_down, primary_down};
use althar_kit::text::Typed as _;
use althar_kit::theme::ActiveTheme as _;
use althar_store::store::{CollectionView, ShownById};
use althar_store::sync::Runtime;
use althar_store::wire::CollectionKey;
use althar_words::words;
use futures_lite::future::{BoxedLocal, FutureExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    AnyElement, AnyView, App, AppContext, Context, Div, Entity, EventEmitter, FocusHandle,
    FontWeight, HeldStates, InteractiveElement, IntoElement, KeyDownEvent, KeyUpEvent, Keystroke,
    KeystrokeEvent, ModifiersChangedEvent, ParentElement, Render, Role, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Subscription, Task, TestSupportExt, Window, WindowId, div,
    px,
};

use althar_kit::foundations::loops;
use althar_kit_screens::Launch;
use althar_kit_screens::not_open::{
    ApiVersionMismatch, Broke, DataNotMoved, OpenFailed, ProfileInUse, StoppedAt,
};

mod bar;
mod links;

use super::opening::{Opening, Opens};
use super::style::{self, EDGE, GAP, colour, theme};
use super::{
    Goes, Going, HomeScreen, Live, NewProjectScreen, ProjectScreen, SettingsScreen, SettingsState,
    TaskScreen,
};
use super::{parts, settling};
use crate::data::merges::Merges;
use crate::features::automations::view::AutomationsScreen;
use crate::features::browser::host as browser;
use crate::features::browser::pages::Pages;
use crate::features::browser::tab_view::PageTabScreen;
use crate::features::finder::screen::{FinderOverlay, OpenedFor};
use crate::features::home::kept_chats::KeptChats;
use crate::features::news::{News, view::NewsScreen};
use crate::features::phones::view::PhonesDialog;
use crate::features::project::screen::{MakesSettings, Rooms};
use crate::features::project_settings::page::ProjectSettingsScreen;
use crate::features::quit::{QuitAsked, QuitSaid};
use crate::features::report::words::About;
use crate::features::start::screen::StartScreen;
use crate::features::start::workspace_view::WorkspaceStart;
use crate::features::tabs::bar_end::BarEnd;
use crate::features::tabs::link_drafts::Links;
use crate::features::tabs::looks::Looks;
use crate::features::tabs::warm::Warm;
use crate::features::tabs::yours::{Yours, behind};
use crate::features::workspaces::report::Places;
use crate::features::workspaces::window_workspace::Away;
use crate::host::{Hosted, ToolsHere};
use crate::model::Scope;
use crate::navigation::origins::{Origins, on_view};
use crate::navigation::tabs::{self, TabPlace, Tabs, TabsState};
use crate::navigation::{At, Navigator, Place, REST, Resting, Shows, key_of};
use crate::shared::code::view::find_ahead;
use crate::shared::composer::comments::Comments;
use crate::shared::composer::open_coordinator::Coordinators;
use crate::shared::conversation::live_thread::Composing;
use crate::shared::dictation::dictation;
use crate::shared::dictation::view::DictationOver;
use crate::shared::window::evenness;
use crate::shared::window::pending_view::{page_pending, thread_pending, workspace_pending};
use crate::shared::window::preferences::PreferenceStore;
use crate::shared::words::device;
use crate::shared::words::workspace_name;
use crate::state::Saved;
use crate::views::around::Around;
use althar_kit::css::el::stacked;
use althar_kit::dom::InFront;

/// What the person asks of a workspace that couldn't open or stopped, which the app does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Open it again: connect again, or, where another Althar had the profile, have the runtime try it again.
    TryAgain(String),
    /// Show the copy of its data from before an update that couldn't move it.
    ShowBackup(String),
    /// Go back from a workspace elsewhere that didn't open, to the window it took the place of.
    GoBack(String),
    /// Draw it again, from Home, after a screen of it couldn't be drawn, twice.
    DrawAgain(String),
}

/// Where a version of Althar is downloaded from; the newest, where none is named (the renderer's `links.ts`).
fn release_of(version: Option<&str>) -> String {
    let releases = "https://github.com/AltharIDE/althar/releases";
    match version {
        Some(version) => format!("{releases}/tag/v{version}"),
        None => format!("{releases}/latest"),
    }
}

/// A saved workspace elsewhere, by the id the app keeps it by: what its window shows while it opens.
pub type Elsewhere = Rc<dyn Fn(&str) -> Option<althar_client::elsewhere::model::RemoteWorkspace>>;

/// This computer's own MCP servers and skills, for the window's workspace elsewhere.
pub type OwnToolsOf = Rc<dyn Fn(&str) -> Option<Rc<dyn ToolsHere>>>;

/// A workspace's projects, and the store's objects they were read from.
struct ProjectsRead {
    listed: Arc<CollectionView>,
    objects: Arc<ShownById>,
    projects: Rc<Vec<ProjectSummary>>,
}

/// What the window reads of its own workspace's projects is something else than it was: heard while it is parked too,
/// when nothing draws it.
pub struct ProjectsMoved;

/// What was last told of a workspace's projects: as read, and what waits where a merge is under way.
type ProjectsTold = (Rc<Vec<ProjectSummary>>, HashMap<String, usize>);

impl EventEmitter<ProjectsMoved> for WindowView {}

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
    /// A web page in a tab of its own.
    Page(Entity<PageTabScreen>),
    /// Althar's own page: what's new, and what's coming next.
    News(Entity<NewsScreen>),
}

/// Reads a thread's items ahead: held until read, then let go, the store keeping them.
fn items_ahead(workspace: Rc<Workspace>, thread_id: &str) -> BoxedLocal<()> {
    let key = CollectionKey::items(thread_id.to_owned());
    let hold = workspace.synced().hold(key.clone());
    async move {
        hold.await;
        workspace.synced().release(&key);
    }
    .boxed_local()
}

impl Screen {
    fn ready(&self, cx: &App) -> bool {
        match self {
            Screen::Home(home) => home.read(cx).ready(),
            Screen::Board(board) => board.read(cx).ready(cx),
            Screen::Thread(thread) => thread.read(cx).ready(),
            Screen::Settings(settings) => settings.read(cx).ready(),
            Screen::New(new) => new.read(cx).ready(),
            Screen::Page(_) | Screen::News(_) => true,
        }
    }

    /// Whether the window may show it: ready, or, as the launch's `first` screen, what is read before the agents are asked about.
    fn opens(&self, first: bool, cx: &App) -> bool {
        match self {
            Screen::Board(board) if first => board.read(cx).opens(cx),
            _ => self.ready(cx),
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
            Screen::Page(page) => page.update(cx, |page, cx| page.set_shown(shown, cx)),
            Screen::News(news) => news.update(cx, |news, cx| news.set_shown(shown, cx)),
        }
    }

    pub fn view(&self) -> AnyView {
        match self {
            Screen::Home(home) => home.clone().into(),
            Screen::Board(board) => board.clone().into(),
            Screen::Thread(thread) => thread.clone().into(),
            Screen::Settings(settings) => settings.clone().into(),
            Screen::New(new) => new.clone().into(),
            Screen::Page(page) => page.clone().into(),
            Screen::News(news) => news.clone().into(),
        }
    }

    /// It drawn, again only as it changes (`views::parts`). What its elements hold is in `states` while it is hidden.
    fn drawn(&self, states: &HeldStates) -> AnyElement {
        match self {
            Screen::Home(home) => parts::view(home).holding(states).into_any_element(),
            Screen::Board(board) => parts::view(board).holding(states).into_any_element(),
            Screen::Thread(thread) => parts::view(thread).holding(states).into_any_element(),
            Screen::Settings(settings) => parts::view(settings).holding(states).into_any_element(),
            Screen::New(new) => parts::view(new).holding(states).into_any_element(),
            Screen::Page(page) => parts::view(page).holding(states).into_any_element(),
            Screen::News(news) => parts::view(news).holding(states).into_any_element(),
        }
    }
}

/// Which of the person's ways of reaching for a place: each rests apart, so one moving on leaves the other's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reach {
    Pointer,
    Focus,
    /// The row chosen in the finder.
    Chosen,
}

/// What the window does once, when it comes to it.
type Used = Rc<dyn Fn(&App)>;
type Then = Box<dyn FnOnce(&mut App)>;

/// Who does what the person asks of a workspace.
type Asks = Rc<dyn Fn(Ask, &mut App)>;

/// A workspace elsewhere with no projects: the person's chats there, which keep it the home, and its welcome.
struct Welcomed {
    chats: (Entity<KeptChats>, Subscription),
    screen: Option<Entity<WorkspaceStart>>,
}

pub struct WindowView {
    /// How it opens, under the light and the mark.
    opening: Opening,
    /// Draws the window once what it opens onto has been waited for long enough: the mark, still, asks for no frame.
    opening_waits: Option<Task<()>>,
    /// The workspace it is a window on, whose tabs and places it keeps: this computer's (`HERE`), or a saved one.
    on: String,
    workspaces: Rc<Workspaces>,
    /// The window's own buttons in its bar, as the desktop has them.
    pub(super) chrome: super::WindowChrome,
    /// Each workspace whose store is open, said changed as it moves.
    lives: HashMap<String, (Entity<Live>, Subscription)>,
    /// The workspace of each of those: what draws reads it here, as what reads a [`Live`] is drawn again for every move of its
    /// store, whatever moved. What of the store the window itself draws, [`Self::moved`] tells it of.
    opened: HashMap<String, Rc<Workspace>>,
    navigator: Navigator,
    /// The projects' tabs, kept between launches as the renderer kept them (`althar.tabs`).
    tabs: Tabs,
    /// What the window keeps on disk, for the screens that keep the person's habits (the board's lanes and order).
    saved: Saved,
    /// Each workspace's projects as last read ([`WindowView::projects_of`]).
    projects_read: RefCell<HashMap<String, ProjectsRead>>,
    /// What the screens ask of the app itself.
    host: Hosted,
    /// Althar's news on this computer, for its tab and its page.
    news: Rc<News>,
    /// The first screen, while this computer has no project yet, and over the one made on its way until it opens it.
    start: Option<(Entity<StartScreen>, Subscription)>,
    /// Where the page under the bar starts, which Tab can go on from, and whether it is to: the welcome's Open went
    /// with the welcome.
    page_start: FocusHandle,
    into_page: bool,
    /// Which project's coordinator is asked for, in each workspace: Home says words to one, its project's screen takes
    /// them.
    coordinators: HashMap<String, Coordinators>,
    /// What is drawn round the whole window: Quit's question, Report a problem, the Feature flags menu.
    around: Entity<Around>,
    /// Pair a phone, while it is open.
    phones: Option<Entity<PhonesDialog>>,
    /// The links that draft a task, and what is said of the last.
    links: Links,
    /// Where the person looks, said to the workspace the window is on.
    looks: Option<Looks>,
    /// Where each task was opened from, and whether a tab opens the place gone to next.
    origins: Origins,
    by_tab: bool,
    /// The app's own preferences, one store for every screen.
    preferences: Rc<PreferenceStore>,
    /// What the settings hold from one section to another, in each workspace, while their tab is open.
    settings: HashMap<String, Entity<SettingsState>>,
    /// The project being made in each workspace, while its tab is open: the same whichever tab the person went to meanwhile.
    new_projects: HashMap<String, Entity<NewProjectScreen>>,
    /// Whether the person has chats on no project, asked while they have no project.
    kept_chats: Option<(Entity<KeptChats>, Subscription)>,
    /// The workspaces it was made in, or where its tab closed: its page stays until the next one shows, then goes.
    leaving_new: HashSet<String>,
    /// The welcome of each workspace elsewhere with no projects yet, and whether the person has chats there.
    welcomes: HashMap<String, Welcomed>,
    /// What stands at the bar's end, for each workspace whose store is open, heard as it changes.
    bar_ends: HashMap<String, (Entity<BarEnd>, Subscription)>,
    /// Each workspace's finder, once it was opened: drawn over the window, closed or not, so what it says shows.
    finders: HashMap<String, Entity<FinderOverlay>>,
    /// Where dictation said from anywhere goes, asked in a finder of its own, in the workspace it was opened on.
    placing: Option<(String, Entity<FinderOverlay>)>,
    /// Dictation over the window, once a workspace is open, where the window can dictate.
    dictation: Option<Entity<DictationOver>>,
    /// The screens made, by their key: those kept, the one opening, and the one read ahead.
    screens: HashMap<String, Screen>,
    /// What each made screen's elements hold (what is picked, open or scrolled in them) while it is hidden.
    held: HashMap<String, HeldStates>,
    /// Which made screens are told they show, so each is told once as that changes.
    shown: HashMap<String, bool>,
    /// Each made screen, heard as it changes: the one opening may show now, and the first may be drawn.
    observing: HashMap<String, Subscription>,
    pointer: Resting,
    focus: Resting,
    chosen: Resting,
    shows: Shows,
    goes: Goes,
    /// What it showed couldn't be drawn, and again as it was made anew.
    broke: bool,
    asks: Option<Asks>,
    /// The saved workspaces elsewhere, which a place on one shows as it opens.
    elsewhere: Option<Elsewhere>,
    /// What reads this computer's own tools for a workspace elsewhere.
    tools_here: Option<OwnToolsOf>,
    workspaces_menu: Option<MenuOf>,
    /// That menu is open: from the bar, or by File › Computers… and its keys.
    workspaces_open: bool,
    /// Why the window couldn't go to a workspace from it.
    workspaces_problem: Option<String>,
    /// The window was all page, before there was a project: the tabs' strip comes to it.
    all_page: std::cell::Cell<bool>,
    started: Instant,
    /// Once the first screen is up: what the window says then, once.
    first_screen: Option<Then>,
    /// The open tabs of its own workspace, kept warm.
    warm: Option<Warm>,
    /// What waits in each project while a merge in it is under way, and what draws the bar again as one moves.
    yours: Option<(Yours, Task<()>)>,
    waiting: HashMap<String, usize>,
    /// Its own workspace's projects as last told ([`ProjectsMoved`]).
    told: Option<ProjectsTold>,
    /// The projects the bar was drawn from last, or is about to be.
    barred: Option<Rc<Vec<ProjectSummary>>>,
    /// Where this computer's projects are on their code hosts, told with them, and what tells that one was read.
    places: Places,
    placed: Rc<dyn Fn()>,
    _placing: Task<()>,
    _telling: Subscription,
    looking: Option<Task<()>>,
    /// The window's listener on the workspaces, and what hears it on this thread.
    hearing: u64,
    /// Parked in its OS window behind another (`views::Frame`): kept alive, every screen hidden, until it shows again.
    parked: bool,
    /// The OS window it was last drawn in: the keys heard there are its own.
    drawn_in: Option<WindowId>,
    /// The whole frame drawn once the person's hand rests.
    settling: Option<Task<()>>,
    hand: settling::Hand,
    /// When a key or the pointer was last pressed in it.
    touched: Instant,
    /// Told as the person presses a key or the pointer in it, or scrolls.
    used: Option<Used>,
    /// What the app does each time it draws.
    drawn: Option<Used>,
    _hearing: Task<()>,
    _keys: Subscription,
}

impl WindowView {
    /// The window on `workspaces`, on `on` of them, its own state (its tabs among it) kept in `saved`.
    pub fn new(
        on: &str,
        workspaces: Rc<Workspaces>,
        saved: Saved,
        host: Hosted,
        runtime: Runtime,
        cx: &mut Context<WindowView>,
    ) -> WindowView {
        super::keep_host(host.clone(), cx);
        let news = Rc::new(News::new(saved.clone(), host.app_version()));
        let me = cx.entity().downgrade();
        let (placed, placing) = super::live::once_drawn();
        let _placing = cx.spawn(async move |this, cx| {
            while placing.next().await {
                let told = this.update(cx, |_: &mut WindowView, cx| cx.emit(ProjectsMoved));
                if told.is_err() {
                    break;
                }
            }
        });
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
            opening: Opening::of_a_window(),
            opening_waits: None,
            on: on.to_owned(),
            workspaces: workspaces.clone(),
            chrome: super::WindowChrome::default(),
            lives: HashMap::new(),
            opened: HashMap::new(),
            navigator: Navigator::new(),
            tabs: Tabs::new(saved.clone()),
            projects_read: RefCell::default(),
            saved,
            looks: None,
            origins: Origins::default(),
            by_tab: false,
            phones: None,
            links: Links::default(),
            around: cx.new(|cx| Around::new(runtime, host.clone(), cx)),
            preferences: super::preferences(&host, cx),
            settings: HashMap::new(),
            new_projects: HashMap::new(),
            kept_chats: None,
            leaving_new: HashSet::new(),
            welcomes: HashMap::new(),
            host,
            news,
            start: None,
            page_start: cx.focus_handle(),
            into_page: false,
            coordinators: HashMap::new(),
            bar_ends: HashMap::new(),
            finders: HashMap::new(),
            placing: None,
            dictation: None,
            screens: HashMap::new(),
            held: HashMap::new(),
            shown: HashMap::new(),
            observing: HashMap::new(),
            pointer: Resting::default(),
            focus: Resting::default(),
            chosen: Resting::default(),
            shows: Shows::Screen,
            goes,
            broke: false,
            asks: None,
            elsewhere: None,
            tools_here: None,
            workspaces_menu: None,
            workspaces_open: false,
            workspaces_problem: None,
            all_page: Default::default(),
            started: cx.background_executor().now(),
            first_screen: None,
            warm: None,
            yours: None,
            waiting: HashMap::new(),
            told: None,
            barred: None,
            places: Places::default(),
            placed: Rc::new(placed),
            _placing,
            // A merge pressed moves what waits, and says so to the window alone.
            _telling: cx.observe_self(Self::tell_projects),
            looking: None,
            hearing,
            parked: false,
            drawn_in: None,
            settling: None,
            hand: settling::Hand::new(cx.background_executor().now()),
            touched: Instant::now(),
            used: None,
            drawn: None,
            _keys: cx.observe_keystrokes(Self::heard_key),
            _hearing,
        };
        window.tabs_kept();
        let (tell, told) = async_channel::unbounded();
        window.pages().listen(move || {
            let _ = tell.try_send(());
        });
        cx.spawn(async move |this, cx| {
            while told.recv().await.is_ok() {
                if this.update(cx, |this, cx| this.pages_moved(cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
        for id in workspaces.ids() {
            window.workspace_moved(&id, cx);
        }
        window
    }

    /// What to do once the first screen is up: as itself, or its outline while it is read.
    pub fn on_first_screen(&mut self, then: impl FnOnce(&mut App) + 'static) {
        self.first_screen = Some(Box::new(then));
    }

    /// What to do as the person uses it: at each key, press and step of a scroll, so little.
    pub fn on_used(&mut self, used: impl Fn(&App) + 'static) {
        self.used = Some(Rc::new(used));
    }

    /// What to do each time it draws, whoever asked it to: so little too.
    pub fn on_drawn(&mut self, drawn: impl Fn(&App) + 'static) {
        self.drawn = Some(Rc::new(drawn));
    }

    /// The person used it.
    pub fn used(&self, cx: &App) {
        if let Some(used) = &self.used {
            used(cx);
        }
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

    /// What reads this computer's own MCP servers and skills for a workspace elsewhere, and adds them there.
    pub fn on_tools_here(
        &mut self,
        tools_here: impl Fn(&str) -> Option<Rc<dyn ToolsHere>> + 'static,
    ) {
        self.tools_here = Some(Rc::new(tools_here));
    }

    /// Opens the workspaces' menu, as File › Computers… does; whether the window has the bar it is on.
    pub fn show_workspaces(&mut self, cx: &mut Context<WindowView>) -> bool {
        let workspace = &self.navigator.asked().workspace;
        let up = matches!(
            self.workspaces.standing(workspace),
            Some(Standing::Connected | Standing::Reconnecting | Standing::Disconnected { .. })
        ) && self.lives.contains_key(workspace);
        if !up {
            return false;
        }
        self.set_workspaces(true, None, cx);
        true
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

    /// The workspace the window is on, once it is open ([`Self::opened`]).
    fn workspace_on(&self) -> Option<&Rc<Workspace>> {
        self.opened.get(&self.navigator.asked().workspace)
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
            if self.dictation.is_none()
                && let Some(host) = dictation(cx)
            {
                let (saved, goes) = (self.saved.clone(), self.goes.clone());
                self.dictation = Some(DictationOver::new(host, &workspace, &saved, goes, cx));
            }
            workspace.name(self.name_of(id));
            self.opened.insert(id.to_owned(), workspace.clone());
            let live = Live::new(workspace, cx);
            let observing = cx.observe(&live, |this: &mut WindowView, _, cx| this.moved(cx));
            let (host, goes) = (self.host.clone(), self.goes.clone());
            let (preferences, saved) = (self.preferences.clone(), self.saved.clone());
            let end = cx.new(|cx| BarEnd::new(&live, host, goes, &preferences, saved, cx));
            // The bar draws it, and is drawn again as it moves; the window's own draw goes by its versions alone.
            let mut apart = end.read(cx).versions_apart();
            let hearing = cx.observe(&end, move |_: &mut WindowView, end, cx| {
                let now = end.read(cx).versions_apart();
                if std::mem::replace(&mut apart, now) != now {
                    cx.notify();
                }
            });
            self.bar_ends.insert(id.to_owned(), (end, hearing));
            self.lives.insert(id.to_owned(), (live, observing));
            self.sync(cx);
            self.moved(cx);
            if id == HERE {
                for link in self.links.waited() {
                    self.follow_link(link, cx);
                }
            }
        } else if let Some((end, _)) = self.bar_ends.get(id) {
            // Renamed, it is called so from here on.
            if let (Some((live, _)), name) = (self.lives.get(id), self.name_of(id)) {
                live.read(cx).workspace().name(name);
            }
            // Connected again, it may run another release: an update of it is over.
            end.update(cx, |end, cx| end.connected_again(cx));
        }
        cx.notify();
    }

    /// Goes to a place: shown at once where its screen is ready, else once it is, the screen before staying meanwhile
    /// and its outline showing from its time. A place on a workspace not open yet opens once it is.
    pub fn go(&mut self, place: Place, cx: &mut Context<WindowView>) {
        let place = self.not_home(place);
        let Some(key) = key_of(&place) else {
            // A page that is no place's.
            return;
        };
        let screen_key = key.clone();
        let by_tab = std::mem::take(&mut self.by_tab);
        let from = self.navigator.asked().clone();
        let room = match &from.at {
            At::Project { project_id, .. } => {
                let TabsState { kept, pending, .. } = self.tabs.get();
                let kept = kept.and_then(|kept| kept.rooms.get(project_id).cloned());
                kept.or_else(|| pending.get(project_id).cloned())
            }
            _ => None,
        };
        let open = key_of(&from).and_then(|key| match self.screens.get(&key) {
            Some(Screen::Board(project)) => project.read(cx).automations().read(cx).asked(),
            _ => None,
        });
        let from = on_view(&from, room, open);
        self.origins.went(Some(&from), &place, by_tab);
        let first = self.navigator.is_first();
        let ready = match self.screen(&key, &place, cx) {
            Some(screen) => {
                if let (Screen::Thread(thread), At::Thread { thread_id }) = (&screen, &place.at) {
                    let origin = self.origins.of(&place.workspace, thread_id).cloned();
                    thread.update(cx, |thread, cx| thread.set_origin(origin, cx));
                }
                screen.set_shown(true, cx);
                self.shown.insert(key, true);
                screen.opens(first, cx)
            }
            None => false,
        };
        // Gone elsewhere from the first screen, its project made: it is over.
        if !matches!(place.at, At::Home { .. })
            && let Some((start, _)) = &self.start
        {
            start.clone().update(cx, |start, cx| start.left(cx));
        }
        // One settings page, whichever section it is on: another opens where the last stood.
        if matches!(place.at, At::Settings { .. })
            && !(matches!(from.at, At::Settings { .. }) && from.workspace == place.workspace)
            && let Some(settings) = self.settings.get(&place.workspace)
        {
            settings.read(cx).at_top();
        }
        if let At::Settings { worker, .. } = &place.at
            && let Some(Screen::Settings(settings)) = self.screens.get(&screen_key)
        {
            let worker = worker.clone();
            settings.update(cx, |settings, cx| settings.set_computer(worker, cx));
        }
        let now = self.now(cx);
        self.keep_tab(&place, cx);
        self.navigator.go(place, now, ready);
        // One removed keeps its tab only while the window is on it.
        self.seed_tabs(cx);
        if self.navigator.opening() {
            self.shows = Shows::Before;
            self.look(cx);
        } else {
            self.shows = Shows::Screen;
        }
        self.sync(cx);
        cx.notify();
    }

    /// What the window keeps between launches.
    pub fn saved(&self) -> &Saved {
        &self.saved
    }

    /// What the app does for the window.
    pub fn host(&self) -> &Hosted {
        &self.host
    }

    /// The screen of the place asked for, where it is made.
    pub fn asked_screen(&self) -> Option<&Screen> {
        key_of(self.navigator.asked()).and_then(|key| self.screens.get(&key))
    }

    fn shown_screen(&self) -> Option<Screen> {
        self.screens.get(self.navigator.shown()?).cloned()
    }

    /// Goes to a thread that asks the person something itself (computer use), unless what shows has its aside open: the
    /// question shows there, and the window stays where it was.
    pub fn go_to_asking(&mut self, thread_id: &str, cx: &mut Context<Self>) {
        if let Some(Screen::Board(project)) = self.shown_screen()
            && let Some(talk) = project.read(cx).talk()
            && talk.read(cx).shows_aside(thread_id, cx)
        {
            return;
        }
        let at = At::Thread {
            thread_id: thread_id.to_owned(),
        };
        self.go(Place::on(HERE.to_owned(), at), cx);
    }

    /// The task's conversation on show, where one is.
    pub fn shown_thread(&self) -> Option<Entity<TaskScreen>> {
        let shown = self.navigator.shown()?;
        match self.screens.get(shown)? {
            Screen::Thread(thread) => Some(thread.clone()),
            _ => None,
        }
    }

    /// The list of the conversation on show, a task's or a project's with its coordinator.
    #[cfg(feature = "test-hooks")]
    pub fn shown_list(&self, cx: &App) -> Option<gpui_kit::ListState> {
        match self.screens.get(self.navigator.shown()?)? {
            Screen::Thread(thread) => Some(thread.read(cx).list().clone()),
            Screen::Board(board) => Some(board.read(cx).talk()?.read(cx).list(cx)),
            _ => None,
        }
    }

    /// Where this window's web pages show.
    pub fn pages(&self) -> Pages {
        Pages::of(&self.saved)
    }

    /// Whose page is on show in a tab of its own; none where no such tab is.
    pub fn page_tab(&self, cx: &App) -> Option<String> {
        match self.shown_screen() {
            Some(Screen::Page(page)) => Some(page.read(cx).owner().to_owned()),
            _ => None,
        }
    }

    /// The comments waiting in the window's composers, which a page's are among; none before a workspace is open.
    pub fn comments(&self) -> Option<Comments> {
        let runtime = self.workspace_on()?.runtime().clone();
        let scope = Scope::new(runtime, || {});
        Some(Composing::of(&self.saved, &scope).comments)
    }

    /// A page moved, to a tab or from one: the bar's tabs are as they are now, and a tab left goes back where it came
    /// from.
    fn pages_moved(&mut self, cx: &mut Context<WindowView>) {
        if let Some(Screen::Page(page)) = self.shown_screen() {
            page.clone().update(cx, |page, cx| page.leaves(cx));
        }
        cx.notify();
    }

    /// How long nothing has been pressed in it.
    pub fn rested(&self) -> Duration {
        self.touched.elapsed()
    }

    /// Whether a project has a tab in it.
    pub fn has_project(&self) -> bool {
        (self.tabs.get().kept).is_some_and(|kept| !kept.open.is_empty())
    }

    /// The project on show.
    pub fn shown_project(&self) -> Option<Entity<ProjectScreen>> {
        let shown = self.navigator.shown()?;
        match self.screens.get(shown)? {
            Screen::Board(project) => Some(project.clone()),
            _ => None,
        }
    }

    /// Its parts ask the app's host as this window has it.
    pub fn keep_host(&self, cx: &mut App) {
        super::keep_host(self.host.clone(), cx);
    }

    /// Nothing moves: no light and mark over it, no place opening, the store reading nothing, and the conversation on show reading no earlier
    /// page. What a test waits for before it measures.
    pub fn still(&self, cx: &App) -> bool {
        let Some(live) = self.live() else {
            // Not open yet; or it can't be, and says why until the person asks again.
            let standing = (self.workspaces).standing(&self.navigator.asked().workspace);
            return matches!(
                standing,
                Some(
                    Standing::Failed { .. } | Standing::Stopped(_) | Standing::Disconnected { .. }
                )
            );
        };
        let busy = live.read(cx).workspace().synced().busy();
        !self.opening.under()
            && !self.navigator.opening()
            && !busy.gathering
            && !busy.reading
            && self
                .shown_thread()
                .is_none_or(|thread| !thread.read(cx).reading_earlier())
    }

    /// The workspaces' menu opened or shut, with what it says went wrong; its workers are read while it is open.
    fn set_workspaces(
        &mut self,
        open: bool,
        problem: Option<String>,
        cx: &mut Context<WindowView>,
    ) {
        self.workspaces_open = open;
        self.workspaces_problem = problem;
        if let Some(end) = self.bar_end() {
            end.read(cx).menu_opened(open);
        }
        cx.notify();
    }

    fn going(&mut self, going: Going, cx: &mut Context<WindowView>) {
        match going {
            Going::To(place) => self.go(place, cx),
            Going::Back { from, to } => {
                if self.navigator.asked().at == from.at {
                    self.go(to, cx);
                }
            }
            Going::Rests(place) => self.rests(Reach::Pointer, place, cx),
            Going::Left(place) => {
                if let Some(key) = key_of(&place) {
                    self.pointer.leave(&key);
                }
            }
            Going::Pressed(place) => self.pressed(place, cx),
            Going::Focused(place) => self.rests(Reach::Focus, place, cx),
            Going::FocusLeft(place) => {
                if let Some(key) = key_of(&place) {
                    self.focus.leave(&key);
                }
            }
            Going::Chosen(Some(place)) => {
                if self.task_key(&place).is_none() {
                    self.chosen.settle(None);
                }
                self.rests(Reach::Chosen, place, cx);
            }
            Going::Chosen(None) => {
                self.chosen.settle(None);
            }
            Going::LeaveHomeChat(workspace) => self.navigator.leave_home_chat(&workspace),
            Going::CloseTab(tab) => self.close_tab(tab, cx),
            Going::Bar(bar) => self.on_bar(bar, cx),
            Going::OpenSettings(section) => self.open_settings(section, cx),
            Going::OpenComputer(worker) => {
                self.open_settings_on(Some("computers".to_owned()), worker, cx);
            }
            Going::AddWorker => self.add_worker(cx),
            Going::SignIn { agent, account } => self.sign_in(agent, account, cx),
            Going::SignInToAlthar => self.sign_in_to_althar(cx),
            Going::OpenAgent(agent) => self.open_agent(agent, cx),
            Going::Dictate => {
                if let Some(over) = &self.dictation {
                    over.read(cx).dictations().shortcut_down();
                }
            }
            Going::Workspaces(open) => {
                self.set_workspaces(open, None, cx);
            }
            Going::WorkspacesProblem(why) => self.set_workspaces(true, Some(why), cx),
            Going::Load => {
                if let Some(end) = self.bar_end() {
                    end.update(cx, |end, cx| end.open_load(cx));
                }
            }
            Going::PlaceDictation => self.place_dictation(cx),
            Going::Usage => {
                if let Some(end) = self.bar_end() {
                    end.update(cx, |end, cx| end.open_usage(cx));
                }
            }
            Going::Report(about) => self.report(about, cx),
            Going::PairPhone => self.pair_phone(cx),
        }
    }

    /// Asks Quit's question, over whatever the window shows; a window gone before it is answered is a cancel.
    pub fn ask_quit(&self, asked: QuitAsked, answered: impl FnOnce(QuitSaid) + 'static, cx: &App) {
        self.around.read(cx).quit.ask(asked, answered);
    }

    /// The window is gone: a question still asked in it is a cancel, however long its view is held.
    pub fn gone(&self, cx: &App) {
        self.around.read(cx).quit.answer(QuitSaid::Cancel);
    }

    /// Whether the window may pair a phone with the workspace it is on.
    pub(crate) fn pairs_phones(&self) -> bool {
        self.workspace_on()
            .is_some_and(|workspace| workspace.calls().can_call("GetPhoneAccess"))
    }

    /// Pair a phone, with the workspace the window is on.
    fn pair_phone(&mut self, cx: &mut Context<WindowView>) {
        let Some(workspace) = self.workspace_on().cloned() else {
            return;
        };
        let name = if workspace.id == HERE {
            words().app.connections.workspace_menu.this_mac.to_owned()
        } else {
            let elsewhere = self.name_of(&workspace.id);
            workspace_name(true, elsewhere.as_deref()).title
        };
        let host = self.host.clone();
        let me = cx.entity().downgrade();
        self.phones = Some(cx.new(|cx| {
            PhonesDialog::new(
                workspace,
                name,
                host,
                move |_, cx| {
                    let _ = me.update(cx, |this, cx| {
                        // Under the search, neither Escape nor a press on it closes it, as Electron's layers have it.
                        if this.searching(cx) {
                            return;
                        }
                        this.phones = None;
                        cx.notify();
                    });
                },
                cx,
            )
        }));
        cx.notify();
    }

    /// Reports a problem, from where the window is.
    pub fn report(&self, about: About, cx: &App) {
        let place = self.navigator.asked();
        self.around.read(cx).report.ask(about, place);
    }

    /// A project's tab closes: kept closed, its screens let go, and where it was on show, the tab after it takes the
    /// window, else the one before, else the home (`after_closing`).
    fn close_tab(&mut self, tab: Place, cx: &mut Context<WindowView>) {
        let Some(project_id) = tab.project_id().map(str::to_owned) else {
            return;
        };
        let next = self.navigator.after_closing(&tab);
        // The last project's tab gone, the window falls back to Home, shown again rather than still dismissed.
        if self.open_tabs() == [project_id.clone()] {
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
            Reach::Chosen => &mut self.chosen,
        }
    }

    /// The key of the screen a task's thread opens. None of a project's own conversation, which opens as its project, nor
    /// before the projects are read, when which it is can't be told.
    fn task_key(&self, place: &Place) -> Option<String> {
        let At::Thread { thread_id } = &place.at else {
            return None;
        };
        let projects = self.projects_of(&place.workspace)?;
        let conversation = (projects.iter())
            .any(|one| one.coordinator_thread_id.as_deref() == Some(thread_id.as_str()));
        (!conversation).then(|| key_of(place)).flatten()
    }

    /// The pointer or the focus rests on a place: once it stays there for `REST`, its task is read; once read, if it
    /// still rests there, its screen is made ahead, hidden, so the click shows it as a kept one shows again. A screen
    /// kept already is read all the same: it may be out of date.
    fn rests(&mut self, reach: Reach, place: Place, cx: &mut Context<WindowView>) {
        let Some(key) = self.task_key(&place) else {
            return;
        };
        let Some(rest) = self.resting(reach).settle(Some(&key)) else {
            return;
        };
        let timer = cx.background_executor().timer(Duration::from_millis(REST));
        cx.spawn(async move |this, cx| {
            timer.await;
            let read = this.update(cx, |this, _| {
                this.resting(reach)
                    .still(&key, rest)
                    .then(|| this.read_ahead(&place))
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
                    if let (At::Thread { thread_id }, Some(workspace)) =
                        (&place.at, this.opened.get(&place.workspace))
                    {
                        find_ahead(workspace, thread_id);
                    }
                }
            });
        })
        .detach();
    }

    /// The pointer presses on a place: its task is read at once, its click on its way, and not again as the pointer
    /// goes on resting there. Its screen isn't made ahead: the click follows too soon for that.
    fn pressed(&mut self, place: Place, cx: &mut Context<WindowView>) {
        let Some(key) = self.task_key(&place) else {
            return;
        };
        self.pointer.press(&key);
        if let Some(read) = self.read_ahead(&place) {
            cx.spawn(async move |_, _| read.await).detach();
        }
    }

    /// Reads a task's thread ahead, its head and its items, both of which its screen waits for: held until read, then
    /// let go, the store keeping them. Only a task's: nothing else is read ahead.
    fn read_ahead(&self, place: &Place) -> Option<BoxedLocal<()>> {
        let At::Thread { thread_id } = &place.at else {
            return None;
        };
        let workspace = self.opened.get(&place.workspace)?.clone();
        workspace.reads().read_ahead(&keys::thread(thread_id));
        Some(items_ahead(workspace, thread_id))
    }

    /// Keeps the open tabs warm, from once the first screen shows: not before, so the launch waits on none of them.
    fn keep_warm(&mut self, cx: &mut Context<WindowView>) {
        if self.first_screen.is_some() || self.navigator.opening() {
            return;
        }
        let (Some(live), Some(projects)) =
            (self.live_of(&self.on).cloned(), self.projects_of(&self.on))
        else {
            return;
        };
        let workspace = live.read(cx).workspace().clone();
        let kept = self.tabs.kept();
        let warm = match &mut self.warm {
            Some(warm) if warm.of(&workspace) => warm,
            gone => gone.insert(Warm::new(workspace.clone())),
        };
        for thread_id in warm.keep(kept.as_ref(), &projects) {
            let read = items_ahead(workspace.clone(), &thread_id);
            cx.spawn(async move |_, _| read.await).detach();
        }
    }

    /// Counts what waits in the projects of the workspace on show whose merges are under way, for the bar, and says whether
    /// that isn't what the bar was drawn from.
    fn count_yours(&mut self, cx: &mut Context<WindowView>) -> bool {
        let on = self.navigator.asked().workspace.clone();
        let Some(workspace) = self.opened.get(&on).cloned() else {
            let moved = !self.waiting.is_empty();
            self.waiting.clear();
            return moved;
        };
        if !matches!(&self.yours, Some((yours, _)) if yours.of(&workspace)) {
            let (scope, hearing) = super::live::scope(&workspace, cx);
            let merges = Merges::of(&workspace, &scope);
            self.yours = Some((Yours::new(workspace, merges), hearing));
        }
        (self.yours.as_mut()).is_some_and(|(yours, _)| yours.recount(&mut self.waiting))
    }

    /// Parks the window behind another in its OS window, or shows it again: parked, its screens are told they are
    /// hidden, and read nothing as their stores move; shown, the one on show is told again.
    pub fn set_parked(&mut self, parked: bool, cx: &mut Context<WindowView>) {
        if self.parked != parked {
            self.parked = parked;
            for screen in self.screens.values() {
                if let Screen::Thread(thread) = screen {
                    thread.update(cx, |thread, _| thread.set_parked(parked));
                }
            }
            self.sync(cx);
            cx.notify();
        }
    }

    pub fn parked(&self) -> bool {
        self.parked
    }

    /// The projects' tabs, as kept: on the window's own workspace.
    fn tabs_kept(&mut self) {
        let open = self.tabs.kept().map(|kept| kept.open).unwrap_or_default();
        self.navigator.set_tabs(
            open.into_iter()
                .map(|id| Place::project(id).in_workspace(self.on.clone()))
                .collect(),
        );
    }

    /// A workspace's projects, once its store has read them whole: read from the store's objects again only as they
    /// change, since this is asked as anything in the window moves, each streamed word among it.
    pub fn projects_of(&self, workspace: &str) -> Option<Rc<Vec<ProjectSummary>>> {
        let snapshot = self.opened.get(workspace)?.synced().snapshot();
        let listed = snapshot.collections.get(&CollectionKey::Projects.name())?;
        if !(listed.read && listed.whole) {
            return None;
        }
        if let Some(read) = self.projects_read.borrow().get(workspace)
            && Arc::ptr_eq(&read.listed, listed)
            && Arc::ptr_eq(&read.objects, &snapshot.projects)
        {
            return Some(read.projects.clone());
        }
        let projects: Rc<Vec<ProjectSummary>> = Rc::new(
            listed
                .members
                .iter()
                .filter_map(|member| snapshot.projects.get(member.id()))
                .filter_map(|project| {
                    serde_json::from_value(project.field("project")?.clone()).ok()
                })
                .collect(),
        );
        self.projects_read.borrow_mut().insert(
            workspace.to_owned(),
            ProjectsRead {
                listed: listed.clone(),
                objects: snapshot.projects.clone(),
                projects: projects.clone(),
            },
        );
        Some(projects)
    }

    /// Once its workspace's projects are read: the tabs a window opens with where it kept none (the busy projects, else
    /// the one worked in last), and those of projects removed since forgotten.
    fn seed_tabs(&mut self, cx: &mut Context<WindowView>) {
        let Some(projects) = self.projects_of(&self.on) else {
            return;
        };
        let known: BTreeSet<String> = projects.iter().map(|project| project.id.clone()).collect();
        let before = self.tabs.kept();
        let current = Some(self.navigator.asked())
            .filter(|asked| asked.workspace == self.on)
            .and_then(|_| self.current_tab());
        self.tabs
            .seed(tabs::first_open(&projects), &known, current.as_deref());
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
        if place.workspace != self.on {
            return;
        }
        match &place.at {
            At::Project { project_id, .. } => self
                .tabs
                .change(|kept| tabs::arrived(kept, project_id, TabPlace::Project)),
            At::Thread { thread_id } => {
                let project = self.lives.get(&self.on).and_then(|(live, _)| {
                    let snapshot = live.read(cx).workspace().synced().snapshot();
                    crate::shared::tasks::by_thread::project_of_thread(thread_id, &snapshot)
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
            At::Settings { section, .. } => {
                self.tabs.change(|kept| tabs::settings_on(kept, section))
            }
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
        self.keep_warm(cx);
        self.tell_projects(cx);
        // The bar counts what waits in a project by its board from the press of a merge on.
        if (self.yours.as_ref()).is_some_and(|(yours, _)| yours.counts_by_board()) {
            cx.notify();
        }
    }

    fn tell_projects(&mut self, cx: &mut Context<WindowView>) {
        let Some(projects) = self.projects_of(&self.on) else {
            return;
        };
        // What was told may be the same again, as where a merge was taken back, and the bar drawn since from another: it
        // draws the store's as it stands, told of it yet or not.
        if self.count_yours(cx) | behind(&mut self.barred, &projects) {
            cx.notify();
        }
        let same = |(told, waiting): &ProjectsTold| {
            Rc::ptr_eq(told, &projects) && *waiting == self.waiting
        };
        if self.told.as_ref().is_some_and(same) {
            return;
        }
        if self.on == HERE
            && let Some(live) = self.live_of(HERE)
        {
            let (reads, placed) = (
                live.read(cx).workspace().reads().clone(),
                self.placed.clone(),
            );
            (self.places).follow(&projects, &reads, move || placed());
        }
        self.told = Some((projects, self.waiting.clone()));
        cx.emit(ProjectsMoved);
    }

    /// Where a project of this computer's is on its code hosts, as read so far: [`ProjectsMoved`] says as more is.
    pub fn places_of(&self, project_id: &str) -> Vec<WorkspaceProjectRemote> {
        self.places.of(project_id)
    }

    /// The first screen, made once this computer's projects are read and there is none, and let go once it is over.
    fn begin(&mut self, cx: &mut Context<WindowView>) {
        self.begin_elsewhere(cx);
        if let Some((start, _)) = &self.start {
            if start.read(cx).ended() {
                if start.read(cx).opened() {
                    self.into_page = true;
                }
                self.start = None;
                cx.notify();
            }
            return;
        }
        if self.navigator.asked().workspace != HERE
            || self
                .projects_of(HERE)
                .is_none_or(|projects| !projects.is_empty())
        {
            return;
        }
        let Some(live) = self.live_of(HERE).cloned() else {
            return;
        };
        // With no project, the person's chats on no project still have the home: the last project removed takes none.
        let (chats, _) = self.kept_chats.get_or_insert_with(|| {
            let chats = KeptChats::new(live.clone(), cx);
            let observing = cx.observe(&chats, |this: &mut WindowView, _, cx| this.moved(cx));
            (chats, observing)
        });
        if chats.update(cx, |chats, cx| chats.kept(cx)) != Some(false) {
            return;
        }
        let (host, goes, saved) = (self.host.clone(), self.goes.clone(), self.saved.clone());
        let preferences = self.preferences.clone();
        let start = cx.new(|cx| StartScreen::new(live, host, goes, saved, &preferences, cx));
        let observing = cx.observe(&start, |this: &mut WindowView, _, cx| this.moved(cx));
        self.start = Some((start, observing));
        cx.notify();
    }

    /// The welcome of the workspace elsewhere the window is on, made once its projects are read and there is none, nor a
    /// chat of the person's there, and let go once there is one.
    fn begin_elsewhere(&mut self, cx: &mut Context<WindowView>) {
        let on = self.navigator.asked().workspace.clone();
        if on == HERE {
            return;
        }
        let (Some(projects), Some(live)) = (self.projects_of(&on), self.live_of(&on).cloned())
        else {
            return;
        };
        if !projects.is_empty() {
            self.welcomes.remove(&on);
            return;
        }
        let welcomed = self.welcomes.entry(on.clone()).or_insert_with(|| {
            let chats = KeptChats::new(live.clone(), cx);
            let observing = cx.observe(&chats, |this: &mut WindowView, _, cx| this.moved(cx));
            Welcomed {
                chats: (chats, observing),
                screen: None,
            }
        });
        if welcomed.chats.0.update(cx, |chats, cx| chats.kept(cx)) != Some(false) {
            welcomed.screen = None;
            return;
        }
        if welcomed.screen.is_some() {
            return;
        }
        let Some(saved_as) = self.elsewhere.as_ref().and_then(|elsewhere| elsewhere(&on)) else {
            return;
        };
        let (host, goes, saved) = (self.host.clone(), self.goes.clone(), self.saved.clone());
        welcomed.screen =
            Some(cx.new(|cx| WorkspaceStart::new(live, saved_as, host, goes, saved, cx)));
        cx.notify();
    }

    /// The welcome on show: the home of a workspace elsewhere with no projects yet.
    fn welcoming(&self) -> Option<&Entity<WorkspaceStart>> {
        let asked = self.navigator.asked();
        matches!(asked.at, At::Home { chat: None })
            .then(|| self.welcomes.get(&asked.workspace)?.screen.as_ref())
            .flatten()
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
        if let Some(Screen::Thread(thread)) = self.asked_screen() {
            thread.read(cx).came_forward();
        }
        if let Some(welcome) = self.welcoming() {
            welcome.read(cx).came_forward();
        }
        for new in self.new_projects.values() {
            new.read(cx).came_forward();
        }
    }

    fn look(&mut self, cx: &mut Context<WindowView>) {
        let first = self.navigator.is_first();
        let ready = (self.asked_screen()).is_some_and(|screen| screen.opens(first, cx));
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
        self.first_screen(cx);
    }

    fn first_screen(&mut self, cx: &mut Context<WindowView>) {
        let stands = self.navigator.is_first() && !self.navigator.opening();
        if stands
            && let Some(key) = self.navigator.shown()
            && (self.screens.get(key)).is_some_and(|screen| screen.ready(cx))
        {
            self.navigator.came_up();
        }
        if self.first_screen.is_none() {
            return;
        }
        // One opening has its screen from once its workspace is open: nothing is read, and nothing held, before then.
        let screen = match self.navigator.opening() {
            true => self.asked_screen(),
            false => (self.navigator.shown()).and_then(|key| self.screens.get(key)),
        };
        let up = screen.is_some_and(|screen| self.shows.is_up(screen.opens(true, cx)))
            || !self.navigator.opening() && self.starting().is_some();
        if up && let Some(then) = self.first_screen.take() {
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
        let elsewhere = (self.elsewhere.as_ref())
            .and_then(|elsewhere| elsewhere(workspace))
            .map(|one| Away::of(&one));
        let tools_here = (self.tools_here.as_ref()).and_then(|here| here(workspace));
        let (host, preferences) = (self.host.clone(), self.preferences.clone());
        let saved = self.saved.clone();
        let state = cx.new(|cx| {
            SettingsState::new(live, host, &preferences, saved, elsewhere, tools_here, cx)
        });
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
                let home = elsewhere.clone();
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
                let automations = cx.new(|cx| {
                    let (goes, saved) = (goes.clone(), saved.clone());
                    let (preferences, home) = (&self.preferences, home.as_deref());
                    AutomationsScreen::new(&project_id, &live, preferences, goes, saved, home, cx)
                });
                let rooms = Rooms {
                    settings,
                    automations,
                    preferences: self.preferences.clone(),
                    tabs: self.tabs.clone(),
                };
                Screen::Board(cx.new(|cx| {
                    ProjectScreen::new(project_id, live, goes, saved, coordinators, rooms, cx)
                }))
            }
            At::Thread { thread_id } => {
                let (thread_id, saved) = (thread_id.clone(), self.saved.clone());
                let (preferences, host) = (self.preferences.clone(), self.host.clone());
                let away = self.name_of(&place.workspace);
                Screen::Thread(cx.new(|cx| {
                    TaskScreen::new(thread_id, live, goes, saved, &preferences, host, cx).away(away)
                }))
            }
            At::Settings { section, .. } => {
                let state = self.settings_state(&place.workspace, &live, cx);
                Screen::Settings(cx.new(|cx| SettingsScreen::new(section, state, goes, cx)))
            }
            At::New => {
                let (host, saved) = (self.host.clone(), self.saved.clone());
                let away = self.name_of(&place.workspace);
                let new = cx.new(|cx| NewProjectScreen::new(live, host, goes, saved, away, cx));
                (self.new_projects).insert(place.workspace.clone(), new.clone());
                Screen::New(new)
            }
            At::Page { owner } => {
                let saved = &self.saved;
                Screen::Page(
                    cx.new(|cx| {
                        PageTabScreen::new(owner, &place.workspace, &live, saved, goes, cx)
                    }),
                )
            }
            At::Althar => {
                let (news, host) = (self.news.clone(), self.host.clone());
                Screen::News(cx.new(|_| NewsScreen::new(news, host, goes)))
            }
            _ => {
                let (saved, coordinators) =
                    (self.saved.clone(), self.coordinators_of(place, &live, cx));
                Screen::Home(cx.new(|cx| {
                    HomeScreen::new(live, goes, saved, &self.preferences, coordinators, cx)
                }))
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
            Screen::Page(page) => cx.observe(page, |_: &mut WindowView, _, cx| cx.notify()),
            Screen::News(news) => cx.observe(news, |_: &mut WindowView, _, cx| cx.notify()),
        };
        self.screens.insert(key.to_owned(), screen.clone());
        self.held.insert(key.to_owned(), HeldStates::default());
        self.shown.insert(key.to_owned(), false);
        self.observing.insert(key.to_owned(), observing);
        Some(screen)
    }

    /// Makes the screens kept, opening and read ahead whose workspace is open, lets go of the others, and tells each
    /// whether it shows: the one on show, and the one opening, which reads what it shows meanwhile.
    fn sync(&mut self, cx: &mut Context<WindowView>) {
        if let TabsState {
            kept: Some(kept), ..
        } = self.tabs.get()
        {
            let of = |thread: &str| self.tabs.get().project_of(thread).map(str::to_owned);
            self.navigator.keep_tabbed(&self.on, &kept.open, of);
        }
        let asked = self.navigator.asked();
        let gone: Vec<String> = (self.leaving_new.iter())
            .filter(|on| {
                let new = Place::on((*on).clone(), At::New);
                *asked != new && self.navigator.shown() != key_of(&new).as_deref()
            })
            .cloned()
            .collect();
        for on in gone {
            self.let_new_go(&on);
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
            // The home's chat is its address's: the same screen, whichever is open in it.
            if let (At::Home { chat }, Some(Screen::Home(home))) =
                (&place.at, self.screens.get(key))
            {
                let (home, chat) = (home.clone(), chat.clone());
                home.update(cx, |home, cx| home.set_chat(chat, cx));
            }
        }
        self.screens
            .retain(|key, _| wanted.iter().any(|(one, _)| one == key));
        self.held
            .retain(|key, _| wanted.iter().any(|(one, _)| one == key));
        self.shown
            .retain(|key, _| wanted.iter().any(|(one, _)| one == key));
        self.observing
            .retain(|key, _| wanted.iter().any(|(one, _)| one == key));
        // What a project's address asks, its screen takes anew at each visit.
        for kept in self.navigator.kept().screens() {
            if let (At::Project { search, .. }, Some(Screen::Board(board))) =
                (&kept.place.at, self.screens.get(&kept.key))
            {
                board.update(cx, |board, cx| board.visited(search, kept.visit, cx));
            }
        }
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
        for (workspace, (end, _)) in &self.bar_ends {
            let shows = !self.parked && *workspace == self.navigator.asked().workspace;
            end.read(cx).set_shown(shows);
        }
        self.says_where();
        self.first_screen(cx);
        self.keep_warm(cx);
    }

    /// Says where the person looks to the workspace on show; to none while the window is parked, or on none open.
    fn says_where(&mut self) {
        let kept = self.navigator.kept();
        let place = (self.navigator.shown())
            .and_then(|shown| kept.screens().iter().find(|screen| screen.key == shown))
            .map(|screen| &screen.place);
        let on = place.map_or(&self.navigator.asked().workspace, |place| &place.workspace);
        let told = self.opened.get(on).filter(|_| !self.parked).cloned();
        match (told, &self.looks) {
            (None, _) => self.looks = None,
            (Some(told), Some(looks)) if looks.tells(&told) => looks.at(place),
            (Some(told), _) => self.looks = Some(Looks::new(told, place)),
        }
    }

    /// What stands at the end of the bar the window shows; none before there is a project, when there is no bar.
    fn bar_end(&self) -> Option<&Entity<BarEnd>> {
        if self.starting().is_some() {
            return None;
        }
        self.bar_ends
            .get(&self.navigator.asked().workspace)
            .map(|(end, _)| end)
    }

    /// An agent's page in Settings, with its sign-in started.
    fn sign_in(&mut self, agent: String, account: Option<String>, cx: &mut Context<WindowView>) {
        let workspace = self.navigator.asked().workspace.clone();
        let Some(live) = self.live_of(&workspace).cloned() else {
            return;
        };
        let settings = self.settings_state(&workspace, &live, cx);
        settings.read(cx).sign_in(agent, account);
        self.open_settings(Some("agents".to_owned()), cx);
    }

    /// Settings › Your account, with its sign-in started.
    fn sign_in_to_althar(&mut self, cx: &mut Context<WindowView>) {
        let Some(live) = self.live_of(HERE).cloned() else {
            return;
        };
        let settings = self.settings_state(HERE, &live, cx);
        settings.update(cx, |settings, cx| settings.sign_in_to_althar(cx));
        self.open_settings(Some("account".to_owned()), cx);
    }

    /// Settings › Computers with Add a worker open.
    fn add_worker(&mut self, cx: &mut Context<WindowView>) {
        let workspace = self.navigator.asked().workspace.clone();
        let Some(live) = self.live_of(&workspace).cloned() else {
            return;
        };
        let settings = self.settings_state(&workspace, &live, cx);
        settings.update(cx, |settings, cx| settings.add_worker(cx));
        self.open_settings(Some("computers".to_owned()), cx);
    }

    /// Settings, on an agent's page.
    fn open_agent(&mut self, agent: String, cx: &mut Context<WindowView>) {
        let workspace = self.navigator.asked().workspace.clone();
        let Some(live) = self.live_of(&workspace).cloned() else {
            return;
        };
        let settings = self.settings_state(&workspace, &live, cx);
        settings.read(cx).open_agent(agent);
        self.open_settings(Some("agents".to_owned()), cx);
    }

    /// The outline of the place opening, from 150 ms: the shape of what is coming, named by what it reads.
    fn outline(&self) -> El {
        match self.navigator.asked().at {
            At::Thread { .. } | At::Project { .. } => thread_pending(),
            At::Home { .. } => workspace_pending(),
            _ => page_pending(),
        }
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

    /// A press that asks the app something of a workspace.
    fn asked(&self, ask: Ask) -> impl Fn(&mut Window, &mut App) + use<> {
        let asks = self.asks.clone();
        move |_, cx| {
            if let Some(asks) = &asks {
                asks(ask.clone(), cx);
            }
        }
    }

    /// Shows that what it showed couldn't be drawn, in the place of all it shows.
    pub fn break_down(&mut self, cx: &mut Context<WindowView>) {
        self.broke = true;
        cx.notify();
    }

    /// What shows in the window's place while its workspace isn't open, and why where it can't (the kit's pages:
    /// `OpenFailed`, `ProfileInUse`, `ApiVersionMismatch`, `DataNotMoved`), and whether the page has the window's bar of its own;
    /// none once it is.
    fn opening(
        &self,
        workspace: &str,
        window: &Window,
        cx: &App,
    ) -> Option<(gpui_kit::AnyElement, bool)> {
        let id = workspace.to_owned();
        let (bar, on_bar) = self.chrome.bar_of(window);
        // Each page with the window's own bar on it.
        macro_rules! dressed {
            ($page:expr) => {
                $page.bar(bar).window(on_bar)
            };
        }
        if self.broke {
            let page = dressed!(Broke::new("broke"))
                .on_home(self.asked(Ask::DrawAgain(id)))
                .into_any_element();
            return Some((page, true));
        }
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
            let page = crate::features::workspaces::opening_view::workspace_opening(
                &saved,
                problem,
                ask(Ask::GoBack),
                ask(Ask::TryAgain),
            );
            return Some((page, false));
        }
        let page = match standing {
            Some(Standing::Connected | Standing::Reconnecting | Standing::Disconnected { .. })
                if self.lives.contains_key(workspace) =>
            {
                // Its runtime speaks another version of the API: the window never half-works against it.
                let end = self.bar_ends.get(workspace);
                let (window_version, runtime_version) =
                    end.and_then(|(end, _)| end.read(cx).versions_apart())?;
                let page = ApiVersionMismatch::new("versions", window_version, runtime_version);
                let page = dressed!(page)
                    .on_try_again(self.asked(Ask::TryAgain(id)))
                    .into_any_element();
                return Some((page, true));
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
            Some(Standing::Failed { reason } | Standing::Disconnected { reason }) => {
                let page = dressed!(OpenFailed::new("open-failed", reason))
                    .on_retry(self.asked(Ask::TryAgain(id)))
                    .into_any_element();
                return Some((page, true));
            }
            Some(Standing::Stopped(Stop::ProfileInUse { reason })) => {
                let page = dressed!(ProfileInUse::new("profile-in-use", reason))
                    .on_try_again(self.asked(Ask::TryAgain(id)))
                    .into_any_element();
                return Some((page, true));
            }
            Some(Standing::Stopped(Stop::NotMoved {
                stopped,
                backup,
                reason,
            })) => {
                let stopped = match stopped {
                    NotMoved::Copying => StoppedAt::Copying,
                    NotMoved::Moving => StoppedAt::Moving,
                };
                let show = &words().app.settings.update_stopped;
                let goes = self.goes.clone();
                let why = reason.clone();
                let page = DataNotMoved::new(
                    "data-not-moved",
                    stopped,
                    backup.map(SharedString::from),
                    reason,
                );
                let page = dressed!(page)
                    .show(show.show(device().files))
                    .on_show_backup(self.asked(Ask::ShowBackup(id)))
                    .on_report(move |_, cx| {
                        goes.tell(
                            Going::Report(About::Update {
                                reason: why.clone(),
                            }),
                            cx,
                        );
                    })
                    .into_any_element();
                return Some((page, true));
            }
            Some(Standing::Stopped(Stop::Newer { version })) => {
                let release = release_of(version.as_deref());
                let page = DataNotMoved::new("data-not-moved", StoppedAt::Newer, None, "")
                    .version(version.map(SharedString::from));
                let page = dressed!(page)
                    .on_get(move |_, cx| super::host(cx).open_page(&release))
                    .into_any_element();
                return Some((page, true));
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
            _ => self.outline().into_any_element(),
        };
        Some((page, false))
    }

    /// The finder of the workspace on show, made the first time it is asked for: opened, or closed where it is open.
    pub fn toggle_finder(&mut self, cx: &mut Context<WindowView>) {
        // Before there is a project there is nothing to find, and only the first screen is drawn.
        if self.starting().is_some() {
            return;
        }
        let place = self.navigator.asked().clone();
        let Some(live) = self.live_of(&place.workspace).cloned() else {
            return;
        };
        if let Some(finder) = self.finders.get(&place.workspace) {
            finder.update(cx, |finder, cx| finder.toggle(&place, &live, cx));
        } else {
            let (goes, host, saved) = (self.goes.clone(), self.host.clone(), self.saved.clone());
            let preferences = self.preferences.clone();
            let finder = cx.new(|cx| {
                FinderOverlay::new(
                    live,
                    goes,
                    host,
                    saved,
                    &preferences,
                    OpenedFor::Going(&place),
                    cx,
                )
            });
            self.finders.insert(place.workspace.clone(), finder);
        }
        // Over Pair a phone, the keys stay with that, as Electron's trap on them has it.
        if let Some(finder) = self.finders.get(&place.workspace) {
            let takes = self.phones.is_none();
            finder.update(cx, |finder, _| finder.takes_keys(takes));
        }
        cx.notify();
    }

    /// Whether the search is open over the workspace on show.
    fn searching(&self, cx: &App) -> bool {
        (self.finders.get(&self.navigator.asked().workspace))
            .is_some_and(|finder| !finder.read(cx).closed())
    }

    /// Asks where dictation said from anywhere goes: a project's coordinator, a task, an aside.
    fn place_dictation(&mut self, cx: &mut Context<WindowView>) {
        let place = self.navigator.asked().clone();
        let Some(live) = self.live_of(&place.workspace).cloned() else {
            return;
        };
        let (goes, host, saved) = (self.goes.clone(), self.host.clone(), self.saved.clone());
        let preferences = self.preferences.clone();
        let finder = cx.new(|cx| {
            FinderOverlay::new(
                live,
                goes,
                host,
                saved,
                &preferences,
                OpenedFor::Placing(&place),
                cx,
            )
        });
        self.placing = Some((place.workspace, finder));
        cx.notify();
    }

    /// What dictation hears before anything else: Escape, while a composer on screen listens, throws it away.
    fn key_first(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<WindowView>) {
        if event.keystroke.key == "escape"
            && let Some(over) = &self.dictation
            && over.read(cx).dictations().escape()
        {
            cx.stop_propagation();
        }
    }

    /// The shortcut held to talk is let go with any of its keys: on a Mac, letting go of D while ⌘ is down says nothing.
    fn let_go(&self, cx: &App) {
        if let Some(over) = &self.dictation {
            over.read(cx).dictations().shortcut_up();
        }
    }

    /// A key nothing took, with nothing focused or where it is focused has no use for it: ⌘K opens the finder from
    /// anywhere, and the screen on show does its own.
    fn heard_key(
        &mut self,
        event: &KeystrokeEvent,
        window: &mut Window,
        cx: &mut Context<WindowView>,
    ) {
        self.touched = Instant::now();
        self.used(cx);
        self.settling = Some(settling::once_at_rest(&self.hand, window, cx));
        // Parked behind another in the same OS window, it isn't the one the person is pressing keys in.
        if event.action.is_some()
            || self.parked
            || self.drawn_in != Some(window.window_handle().window_id())
        {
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
        // Held down, the shortcut that dictates is pressed once.
        if event.is_held && dictates(&event.keystroke) || self.own_key(&event.keystroke, window, cx)
        {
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
        // ⇧⌘D, or Ctrl+Shift+D off a Mac: dictation, wherever the person is.
        if dictates(keystroke)
            && let Some(over) = &self.dictation
        {
            over.read(cx).dictations().shortcut_down();
            return true;
        }
        // ⇧⌘C, or Ctrl+Shift+C off a Mac: a comment on the page on show.
        if comments_on(keystroke) {
            let tab = self.page_tab(cx);
            return browser::comment(tab.as_deref(), window, cx);
        }
        // ⇧⌘, or Ctrl+Shift+, off a Mac: Althar's settings, once the first screen is past.
        if matches!(keystroke.key.as_str(), "," | "<")
            && (modifiers.platform || modifiers.control)
            && modifiers.shift
            && !modifiers.alt
            && self.starting().is_none()
        {
            if let Some(end) = self.bar_end().cloned() {
                end.update(cx, |end, cx| end.close_quick(cx));
            }
            self.going(Going::OpenSettings(None), cx);
            return true;
        }
        // ⌘, alone: the quick settings; ⌘U: the plans' peek. Each opens, and closes again.
        if primary_down(&modifiers)
            && !modifiers.shift
            && !modifiers.alt
            && let Some(end) = self.bar_end().cloned()
        {
            match keystroke.key.as_str() {
                "," => end.update(cx, |end, cx| end.toggle_quick(cx)),
                "u" => end.update(cx, |end, cx| end.toggle_usage(cx)),
                _ => return self.bar_key(keystroke, cx),
            }
            return true;
        }
        // ⌘⌥⇧F, Ctrl+Alt+Shift+F off a Mac: the Feature flags menu, in a build from source.
        if keystroke.key.eq_ignore_ascii_case("f")
            && (modifiers.platform || modifiers.control)
            && modifiers.alt
            && modifiers.shift
        {
            return self.around.read(cx).flags.toggle();
        }
        if self.bar_key(keystroke, cx) {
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

/// ⇧⌘D, or Ctrl+Shift+D off a Mac.
fn dictates(keystroke: &Keystroke) -> bool {
    let modifiers = &keystroke.modifiers;
    keystroke.key.eq_ignore_ascii_case("d")
        && command_down(modifiers)
        && modifiers.shift
        && !modifiers.alt
}

/// ⇧⌘C, or Ctrl+Shift+C off a Mac.
fn comments_on(keystroke: &Keystroke) -> bool {
    let modifiers = &keystroke.modifiers;
    keystroke.key.eq_ignore_ascii_case("c")
        && primary_down(modifiers)
        && modifiers.shift
        && !modifiers.alt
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

/// How many times a window has drawn itself: with nothing else, each frame drawn draws it.
#[cfg(feature = "test-hooks")]
pub static DRAWN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl Render for WindowView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<WindowView>) -> impl IntoElement {
        loops::drawn_by(window);
        evenness::looks_at(
            window.window_handle().window_id().as_u64(),
            self.navigator.shown().map(|_| self.navigator.asked()),
        );
        #[cfg(feature = "test-hooks")]
        if !self.broke {
            super::breaking::window();
        }
        let page = self.page(window, cx);
        match self.launching(cx) {
            // Over the bar too, which stands before the rest of the window.
            Some(launch) => page
                .relative()
                .child(stacked(launch, althar_tokens::Z_FLOAT + 1)),
            None => page,
        }
    }
}

impl WindowView {
    fn opens(&self, workspace: &str, cx: &App) -> Opens {
        let live = self.lives.contains_key(workspace);
        let apart = || {
            let end = self.bar_ends.get(workspace);
            end.is_some_and(|(end, _)| end.read(cx).versions_apart().is_some())
        };
        match self.workspaces.standing(workspace) {
            Some(Standing::Connected | Standing::Reconnecting | Standing::Disconnected { .. })
                if live =>
            {
                match apart() {
                    true => Opens::Says,
                    false => Opens::Ready,
                }
            }
            // A workspace elsewhere shows itself as it opens.
            _ if workspace != HERE => Opens::Says,
            Some(
                Standing::Failed { .. } | Standing::Disconnected { .. } | Standing::Stopped(_),
            ) => Opens::Says,
            _ => Opens::Waits,
        }
    }

    /// What the window opens under, until it has (screens/Launch): the light and the mark where there is no project yet,
    /// and where there is something to come back to, the mark a moment.
    fn launching(&mut self, cx: &mut Context<WindowView>) -> Option<Launch> {
        let workspace = self.navigator.asked().workspace.clone();
        let opens = self.opens(&workspace, cx);
        let known = self.opening.settled() || self.first_known(&workspace, cx);
        let opens = self
            .opening
            .onto(opens, known, cx.background_executor().now());
        let left = self.opening.waits(cx.background_executor().now());
        if left.is_none() {
            self.opening_waits = None;
        } else if let (Some(left), None) = (left, &self.opening_waits) {
            let over = cx.background_executor().timer(left);
            self.opening_waits = Some(cx.spawn(async move |this, cx| {
                over.await;
                let _ = this.update(cx, |_, cx| cx.notify());
            }));
        }
        let projects = self.projects_of(&workspace);
        let comes_back = projects.is_some_and(|projects| !projects.is_empty());
        let plays = self.opening.now(opens, workspace == HERE, comes_back);
        if !self.opening.under() {
            self.host.opened();
        }
        let (ready, quick) = plays?;
        let launch = Launch::new("launch").ready(ready).quick(quick);
        let (over, host) = (self.opening.over(), self.host.clone());
        Some(launch.on_over(move || {
            over();
            host.opened();
        }))
    }

    /// Whether it is known what a window with no project comes to first: the welcome, once it is made, or the home, which
    /// the person's chats keep.
    fn first_known(&self, workspace: &str, cx: &mut App) -> bool {
        if !matches!(self.navigator.asked().at, At::Home { .. }) {
            return true;
        }
        let Some(projects) = self.projects_of(workspace) else {
            return false;
        };
        let (welcome, chats) = match workspace == HERE {
            true => (self.start.is_some(), self.kept_chats.as_ref()),
            false => {
                let welcomed = self.welcomes.get(workspace);
                let made = welcomed.is_some_and(|one| one.screen.is_some());
                (made, welcomed.map(|one| &one.chats))
            }
        };
        !projects.is_empty()
            || welcome
            || chats.is_some_and(|(chats, _)| {
                chats.update(cx, |chats, cx| chats.kept(cx)) == Some(true)
            })
    }

    /// Where the page starts, under the bar: nothing to see or to reach, but where Tab goes on from once what was
    /// pressed on the welcome has gone, as a browser goes on from where it was. It is let go once a frame has had it.
    fn page_start(&mut self, window: &mut Window, cx: &mut Context<WindowView>) -> Div {
        if std::mem::take(&mut self.into_page) {
            window.focus(&self.page_start, cx);
            window.on_next_frame(|window, cx| window.blur(cx));
        }
        div().absolute().size_0().track_focus(&self.page_start)
    }

    /// All the window shows.
    fn page(&mut self, window: &mut Window, cx: &mut Context<WindowView>) -> Stateful<Div> {
        #[cfg(feature = "test-hooks")]
        DRAWN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.drawn_in = Some(window.window_handle().window_id());
        if let Some(drawn) = &self.drawn {
            drawn(cx);
        }
        self.keep_host(cx);
        let workspace = self.navigator.asked().workspace.clone();
        super::opens::shows(window, self.goes.clone(), workspace, cx);
        let theme = theme();
        // What is pressed or dropped anywhere in it asks its own host, whatever is open over it.
        let presses = {
            let (host, me) = (self.host.clone(), cx.entity().downgrade());
            let (used, hand) = (self.used.clone(), self.hand.clone());
            gpui_kit::canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    let (down, up) = (host.clone(), host.clone());
                    let (pressed, let_go) = (hand.clone(), hand.clone());
                    window.on_mouse_event(move |_: &gpui_kit::MouseDownEvent, phase, _, cx| {
                        if phase.capture() {
                            super::keep_host(down.clone(), cx);
                            pressed.holds(true);
                        }
                    });
                    let used = used.clone();
                    let moving = hand.clone();
                    window.on_mouse_event(move |event: &gpui_kit::MouseMoveEvent, _, _, cx| {
                        moving.moved(cx.background_executor().now());
                        // A release the window never heard, outside it.
                        moving.holds(event.pressed_button.is_some());
                    });
                    let scrolling = hand.clone();
                    window.on_mouse_event(move |_: &gpui_kit::ScrollEvent, phase, _, cx| {
                        scrolling.moved(cx.background_executor().now());
                        if let Some(used) = used.as_ref().filter(|_| phase.capture()) {
                            used(cx);
                        }
                    });
                    window.on_mouse_event(move |_: &gpui_kit::MouseUpEvent, phase, window, cx| {
                        if phase.capture() {
                            super::keep_host(up.clone(), cx);
                            let_go.holds(false);
                            let _ = me.update(cx, |this, cx| {
                                this.touched = Instant::now();
                                this.used(cx);
                                this.settling =
                                    Some(settling::once_at_rest(&this.hand, window, cx));
                            });
                        }
                    });
                },
            )
            .absolute()
            .size_0()
        };
        let root = div()
            .child(presses)
            .id("window")
            .size_full()
            .flex()
            .flex_col()
            .bg(colour(theme.n_2))
            // The kit's root type, its face among it, which each part of the kit inherits.
            .root_type(cx.theme())
            .on_key_down(cx.listener(Self::key_down))
            .capture_key_down(cx.listener(|this, event, window, cx| {
                this.keep_host(cx);
                this.key_first(event, window, cx);
            }))
            .on_key_up(cx.listener(|this, event: &KeyUpEvent, _, cx| {
                if event.keystroke.key == "d" {
                    this.let_go(cx);
                }
            }))
            .on_modifiers_changed(cx.listener(|this, event: &ModifiersChangedEvent, _, cx| {
                if !(event.modifiers.shift && command_down(&event.modifiers)) {
                    this.let_go(cx);
                }
            }));
        let around = self.around.clone();
        let workspace = self.navigator.asked().workspace.clone();
        if let (Some(Screen::Home(home)), Some(menu)) = (self.shown_screen(), &self.workspaces_menu)
        {
            home.update(cx, |home, _| home.set_elsewhere(menu.clone()));
        }
        if let Some((opening, dressed)) = self.opening(&workspace, window, cx) {
            // The workspace leads its bar, as it does once its window is open.
            if !dressed && workspace != HERE {
                let bar = self.bar_over_start(window, cx);
                return (root.relative())
                    .child(InFront::new(bar))
                    .child(opening)
                    .child(around);
            }
            let bar = (self.chrome.bare_bar(window))
                .filter(|_| !dressed)
                .map(|bar| InFront::new(div().absolute().top_0().left_0().w_full().child(bar)));
            return root.children(bar).child(opening).child(around);
        }
        // Before there is a project the window is all page.
        if let Some(start) = self.starting() {
            self.all_page.set(true);
            return root
                .relative()
                .child(InFront::new(self.bar_over_start(window, cx)))
                .child(start.clone())
                .child(around)
                .children(self.phones.clone());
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
        let body = match (self.welcoming(), self.shows) {
            (Some(welcome), _) => welcome.clone().into_any_element(),
            (None, Shows::Outline) => self.outline().into_any_element(),
            _ => self
                .navigator
                .shown()
                .and_then(|key| Some(self.screens.get(key)?.drawn(self.held.get(key)?)))
                .unwrap_or_else(|| div().into_any_element()),
        };
        if let Some(over) = &self.dictation {
            let project = self.current_tab();
            let at = project.and_then(|id| Some((self.workspaces.workspace(&workspace)?, id)));
            (over.read(cx)).about(at.as_ref().map(|(workspace, id)| (workspace, id.as_str())));
        }
        let bar = parts::part("bar", cx, |this, window, cx| {
            this.count_yours(cx);
            this.barred = this.projects_of(&this.on);
            this.tabs(window, cx)
        });
        root.child(bar)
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
            .child(self.page_start(window, cx))
            .child(div().flex_1().min_h_0().child(body))
            // Over the window, out of its flow: the box and its scrim take no room among the screens. The search is
            // over Pair a phone, being opened after it.
            .children(self.phones.as_ref().map(parts::view))
            .children(self.finder_over(&workspace).map(|finder| {
                let over = div().absolute().top_0().left_0().size_full();
                over.child(parts::view(&finder))
            }))
            .children(self.link_refused(cx))
            .children(self.dictation.as_ref().map(parts::view))
            .children(
                (self.placing.as_ref())
                    .filter(|(on, _)| *on == workspace)
                    .map(|(_, finder)| {
                        let over = div().absolute().top_0().left_0().size_full();
                        over.child(parts::view(finder))
                    }),
            )
            .child(parts::view(&around))
    }
}

impl WindowView {
    /// The finder of the workspace on show, over the window, once it was opened.
    fn finder_over(&self, workspace: &str) -> Option<Entity<FinderOverlay>> {
        self.finders.get(workspace).cloned()
    }
}
