//! The window (the renderer's `shared/window` and its router): the projects open as tabs, the screen on show, the
//! screens kept hidden behind it as they were, the place opening while its screen is read (the screen before stays,
//! then an outline of the new one from 150 ms, for at least 300 ms), and the screen read ahead as the pointer rests on
//! a place for 80 ms. Before the workspace is connected it says so, and why where it stopped.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use althar_store::store::Snapshot;
use althar_words::words;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    AnyView, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, Role, SharedString, StatefulInteractiveElement, Styled, Subscription,
    Task, TestSupportExt, Window, div, px,
};

use super::style::{self, BAR, EDGE, GAP, colour, theme};
use super::{BoardScreen, Goes, Going, HomeScreen, Live, ThreadScreen};
use crate::models::home::name_of;
use crate::navigation::{Navigator, Place, REST, Resting, Shows, key_of};

/// Where the window stands with its workspace.
pub enum Stage {
    /// The runtime is starting, or the window connecting to it.
    Starting,
    Connected(Entity<Live>),
    /// The runtime stopped, or the window can't open: what to say.
    Stopped {
        title: String,
        why: Option<String>,
    },
}

/// A screen the window keeps.
#[derive(Clone)]
pub enum Screen {
    Home(Entity<HomeScreen>),
    Board(Entity<BoardScreen>),
    Thread(Entity<ThreadScreen>),
}

impl Screen {
    fn ready(&self, cx: &App) -> bool {
        match self {
            Screen::Home(home) => home.read(cx).ready(),
            Screen::Board(board) => board.read(cx).ready(),
            Screen::Thread(thread) => thread.read(cx).ready(),
        }
    }

    fn set_shown(&self, shown: bool, cx: &mut App) {
        match self {
            Screen::Home(home) => home.update(cx, |home, cx| home.set_shown(shown, cx)),
            Screen::Board(board) => board.update(cx, |board, cx| board.set_shown(shown, cx)),
            Screen::Thread(thread) => thread.update(cx, |thread, cx| thread.set_shown(shown, cx)),
        }
    }

    fn view(&self) -> AnyView {
        match self {
            Screen::Home(home) => home.clone().into(),
            Screen::Board(board) => board.clone().into(),
            Screen::Thread(thread) => thread.clone().into(),
        }
    }
}

/// What the window does once, when it comes to it.
type Then = Box<dyn FnOnce(&mut App)>;

pub struct WindowView {
    stage: Stage,
    navigator: Navigator,
    /// The screens made, by their key: those kept, the one opening, and the one read ahead.
    screens: HashMap<String, Screen>,
    /// Which made screens are told they show, so each is told once as that changes.
    shown: HashMap<String, bool>,
    /// Each made screen, heard as it changes: the one opening may show now, and the first may be drawn.
    observing: HashMap<String, Subscription>,
    resting: Resting,
    shows: Shows,
    goes: Goes,
    started: Instant,
    /// Once the first screen shows as itself: what the window says then, once.
    first_screen: Option<Then>,
    _observing: Option<Subscription>,
    looking: Option<Task<()>>,
}

impl WindowView {
    pub fn new(cx: &mut Context<WindowView>) -> WindowView {
        let me = cx.entity().downgrade();
        let goes = Goes::new(move |going, cx| {
            let _ = me.update(cx, |this, cx| this.going(going, cx));
        });
        WindowView {
            stage: Stage::Starting,
            navigator: Navigator::new(),
            screens: HashMap::new(),
            shown: HashMap::new(),
            observing: HashMap::new(),
            resting: Resting::default(),
            shows: Shows::Screen,
            goes,
            started: cx.background_executor().now(),
            first_screen: None,
            _observing: None,
            looking: None,
        }
    }

    /// What to do once the first screen shows as itself.
    pub fn on_first_screen(&mut self, then: impl FnOnce(&mut App) + 'static) {
        self.first_screen = Some(Box::new(then));
    }

    pub fn set_stage(&mut self, stage: Stage, cx: &mut Context<WindowView>) {
        self.screens.clear();
        self.shown.clear();
        self.observing.clear();
        self._observing = match &stage {
            Stage::Connected(live) => {
                Some(cx.observe(live, |this: &mut WindowView, _, cx| this.moved(cx)))
            }
            _ => None,
        };
        self.stage = stage;
        self.sync(cx);
        cx.notify();
    }

    pub fn live(&self) -> Option<&Entity<Live>> {
        match &self.stage {
            Stage::Connected(live) => Some(live),
            _ => None,
        }
    }

    pub fn navigator(&self) -> &Navigator {
        &self.navigator
    }

    fn now(&self, cx: &App) -> u64 {
        cx.background_executor()
            .now()
            .saturating_duration_since(self.started)
            .as_millis() as u64
    }

    /// Goes to a place: shown at once where its screen is ready, else once it is, the screen before staying meanwhile.
    pub fn go(&mut self, place: Place, cx: &mut Context<WindowView>) {
        let Some(key) = key_of(&place) else {
            // Settings, a new project, a page and Althar's own tab are wave 2's and later screens.
            return;
        };
        if self.live().is_none() {
            return;
        }
        let screen = self.screen(&key, &place, cx);
        screen.set_shown(true, cx);
        self.shown.insert(key, true);
        let ready = screen.ready(cx);
        let now = self.now(cx);
        self.navigator.go(place, now, ready);
        self.shows = if self.navigator.opening() {
            Shows::Before
        } else {
            Shows::Screen
        };
        self.sync(cx);
        cx.notify();
    }

    /// The screen of the place asked for, where it is made.
    pub fn asked_screen(&self) -> Option<&Screen> {
        key_of(self.navigator.asked()).and_then(|key| self.screens.get(&key))
    }

    /// The task's conversation on show, where one is.
    pub fn shown_thread(&self) -> Option<Entity<ThreadScreen>> {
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
            Going::Toward(place) => self.toward(place, cx),
        }
    }

    /// The pointer rests on a place: once it stays there for `REST`, its screen is made ahead and its thread read.
    fn toward(&mut self, place: Option<Place>, cx: &mut Context<WindowView>) {
        let key = place.as_ref().and_then(key_of);
        let Some(rest) = self.resting.settle(key.as_deref()) else {
            return;
        };
        let (Some(place), Some(key)) = (place, key) else {
            return;
        };
        let timer = cx.background_executor().timer(Duration::from_millis(REST));
        cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |this, cx| {
                if !this.resting.still(&key, rest)
                    || this.live().is_none()
                    || this.screens.contains_key(&key)
                {
                    return;
                }
                this.navigator.prepare(&place);
                this.sync(cx);
                if let Some(Screen::Thread(thread)) = this.screens.get(&key) {
                    thread.update(cx, |thread, cx| thread.read_ahead(cx));
                }
            });
        })
        .detach();
    }

    /// The store moved, or a screen with it: a place opening may show now, and the first screen may be drawn.
    fn moved(&mut self, cx: &mut Context<WindowView>) {
        if self.navigator.opening() {
            self.look(cx);
        }
        self.first_screen(cx);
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
            .is_some_and(|screen| screen.ready(cx));
        if shown && let Some(then) = self.first_screen.take() {
            cx.defer(then);
        }
    }

    fn screen(&mut self, key: &str, place: &Place, cx: &mut Context<WindowView>) -> Screen {
        if let Some(screen) = self.screens.get(key) {
            return screen.clone();
        }
        let live = self
            .live()
            .expect("a screen is made once connected")
            .clone();
        let goes = self.goes.clone();
        let screen = match place {
            Place::Project { project_id, .. } => {
                let project_id = project_id.clone();
                Screen::Board(cx.new(|cx| BoardScreen::new(project_id, live, goes, cx)))
            }
            Place::Thread { thread_id } => {
                let thread_id = thread_id.clone();
                Screen::Thread(cx.new(|cx| ThreadScreen::new(thread_id, live, cx)))
            }
            _ => Screen::Home(cx.new(|cx| HomeScreen::new(live, goes, cx))),
        };
        let observing = match &screen {
            Screen::Home(home) => cx.observe(home, |this: &mut WindowView, _, cx| this.moved(cx)),
            Screen::Board(board) => {
                cx.observe(board, |this: &mut WindowView, _, cx| this.moved(cx))
            }
            Screen::Thread(thread) => {
                cx.observe(thread, |this: &mut WindowView, _, cx| this.moved(cx))
            }
        };
        self.screens.insert(key.to_owned(), screen.clone());
        self.shown.insert(key.to_owned(), false);
        self.observing.insert(key.to_owned(), observing);
        screen
    }

    /// Makes the screens kept, opening and read ahead, lets go of the others, and tells each whether it shows: the
    /// one on show, and the one opening, which reads what it shows meanwhile.
    fn sync(&mut self, cx: &mut Context<WindowView>) {
        if self.live().is_none() {
            return;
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
            let shows = shown.as_deref() == Some(key.as_str())
                || (opening && asked_key.as_deref() == Some(key.as_str()));
            if self.shown.get(&key) != Some(&shows) {
                self.shown.insert(key, shows);
                screen.set_shown(shows, cx);
            }
        }
        self.first_screen(cx);
    }

    fn tab(&self, id: String, label: String, place: Place, on: bool) -> impl IntoElement + use<> {
        let theme = theme();
        let goes = self.goes.clone();
        div()
            .id(SharedString::from(id))
            .role(Role::Tab)
            .aria_label(SharedString::from(label.clone()))
            .on_click(move |_, _, cx| goes.go(place.clone(), cx))
            .px(px(EDGE))
            .h_full()
            .flex()
            .items_center()
            .text_size(style::text())
            .font_weight(if on {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::NORMAL
            })
            .text_color(colour(if on { theme.t_1 } else { theme.t_2 }))
            .when(on, |tab| tab.bg(colour(theme.paper)))
            .child(SharedString::from(label))
            .test_support()
    }

    fn tabs(&self, snapshot: &Snapshot) -> impl IntoElement + use<> {
        let theme = theme();
        let asked = self.navigator.asked();
        let home_on = matches!(asked, Place::Home { .. });
        let mut tabs = vec![
            self.tab(
                "tab-home".to_owned(),
                words().kit.chrome.project_tabs.home.to_owned(),
                Place::home(),
                home_on,
            )
            .into_any_element(),
        ];
        for project_id in self.navigator.tabs() {
            let name = snapshot
                .projects
                .get(project_id)
                .map(|project| name_of(project))
                .unwrap_or_default();
            let on = matches!(asked, Place::Project { project_id: id, .. } if id == project_id);
            tabs.push(
                self.tab(
                    format!("tab-{project_id}"),
                    name,
                    Place::project(project_id.clone()),
                    on,
                )
                .into_any_element(),
            );
        }
        div()
            .id("tabs")
            .role(Role::TabList)
            .aria_label(words().kit.chrome.project_tabs.label)
            .h(px(BAR))
            .flex()
            .flex_none()
            .bg(colour(theme.chrome))
            .border_b_1()
            .border_color(colour(theme.line))
            .children(tabs)
    }

    /// The outline of the place opening, from 150 ms: what a screen reader hears it is reading.
    fn outline(&self) -> impl IntoElement + use<> {
        let pending = words().app.shared.pending;
        let reading = match self.navigator.asked() {
            Place::Thread { .. } => pending.thread,
            Place::Home { .. } => pending.home,
            _ => pending.page,
        };
        centred(reading.to_owned(), None)
    }
}

/// A line or two in the middle of the window: what it waits for, or why it stopped.
fn centred(title: String, why: Option<String>) -> impl IntoElement {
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
        .children(why.map(|why| {
            div()
                .max_w(style::measure())
                .text_size(style::text())
                .text_color(colour(theme.t_3))
                .child(SharedString::from(why))
        }))
}

impl Render for WindowView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<WindowView>) -> impl IntoElement {
        let theme = theme();
        let root = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(colour(theme.n_2))
            .text_size(style::text())
            .line_height(style::line())
            .text_color(colour(theme.t_1));
        let live = match &self.stage {
            Stage::Starting => {
                return root.child(centred(words().app.shared.pending.page.to_owned(), None));
            }
            Stage::Stopped { title, why } => {
                return root.child(centred(title.clone(), why.clone()));
            }
            Stage::Connected(live) => live.clone(),
        };
        let snapshot = live.read(cx).workspace().synced().snapshot();
        let body = match self.shows {
            Shows::Outline => self.outline().into_any_element(),
            _ => self
                .navigator
                .shown()
                .and_then(|key| self.screens.get(key))
                .map(|screen| screen.view().into_any_element())
                .unwrap_or_else(|| div().into_any_element()),
        };
        root.child(self.tabs(&snapshot))
            .child(div().flex_1().min_h_0().child(body))
    }
}
