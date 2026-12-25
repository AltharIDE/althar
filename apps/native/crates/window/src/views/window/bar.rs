//! The window's bar: the home's tab, which can be dismissed, the settings' while they are open, and the projects', in the
//! order the person put them (the renderer's `features/tabs`: `useTabs`, `TabsFrame`).

use std::rc::Rc;

use althar_client::HERE;
use althar_contract::ProjectSummary;
use althar_kit::foundations::ProjectInk;
use althar_kit::foundations::keys::{command_down, primary_down};
use althar_kit_chrome::project_tabs::{
    AltharTab, PageTab, ProjectTab, ProjectTabs, ProjectTabsProps, SettingsTab,
};
use althar_kit_chrome::title_bar::TitleBar;
use althar_words::words;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    App, Context, Div, Empty, IntoElement, Keystroke, ParentElement as _, Styled as _, Window, div,
};

use super::WindowView;
use crate::features::browser::host::host as page_host;
use crate::features::workspaces::menu_view::{Placed, Then, workspaces_menu};
use crate::navigation::tabs::{self, TabPlace, beside, by_number};
use crate::navigation::{At, Place, key_of};
use crate::shared::thread::kit as thread_kit;
use crate::views::{Bar, Going, NewStart};

/// The settings' tab, as a stop between the home's and the projects'.
const SETTINGS_STOP: &str = "settings";

impl WindowView {
    /// The projects with a tab, in their order, on the workspace on show.
    pub(super) fn open_tabs(&self) -> Vec<String> {
        let workspace = &self.navigator.asked().workspace;
        self.navigator
            .tabs()
            .iter()
            .filter(|tab| tab.workspace == *workspace)
            .filter_map(|tab| tab.project_id().map(str::to_owned))
            .collect()
    }

    /// The home's tab shows: until it is dismissed, and again where there is nothing else to show.
    fn home_shows(&self, open: &[String]) -> bool {
        let dismissed = self
            .tabs
            .kept()
            .is_some_and(|kept| kept.home == Some(false));
        !dismissed || (matches!(self.navigator.asked().at, At::Home { .. }) && open.is_empty())
    }

    /// Where a project's tab goes: where in it the window last was.
    fn place_of_tab(&self, id: &str) -> Place {
        let place = self
            .tabs
            .kept()
            .and_then(|kept| kept.places.get(id).cloned());
        let workspace = self.navigator.asked().workspace.clone();
        match place {
            Some(TabPlace::Thread { thread_id }) => Place::thread(thread_id),
            _ => Place::project(id.to_owned()),
        }
        .in_workspace(workspace)
    }

    /// The home as it was left, a chat open in it; from the home itself, the home bare.
    fn home_place(&self) -> Place {
        let asked = self.navigator.asked();
        let on_home = matches!(asked.at, At::Home { .. });
        let chat = (!on_home)
            .then(|| {
                self.navigator
                    .home_chat(&asked.workspace)
                    .map(str::to_owned)
            })
            .flatten();
        Place::on(asked.workspace.clone(), At::Home { chat })
    }

    /// New project, on the workspace the window is on, as the bar's own press opens it.
    pub fn new_project(&mut self, cx: &mut Context<WindowView>) {
        self.on_bar(Bar::NewProject(Vec::new()), cx);
    }

    /// New project with a folder of its workspace's computer in it, by its path.
    pub fn new_project_with(&mut self, path: String, cx: &mut Context<WindowView>) {
        self.on_bar(Bar::NewFrom(NewStart::Folder(path)), cx);
    }

    pub(super) fn on_bar(&mut self, bar: Bar, cx: &mut Context<WindowView>) {
        match bar {
            Bar::Select(Some(id)) if self.made_as(&id, cx) => {
                let on = self.navigator.asked().workspace.clone();
                self.go(Place::on(on, At::New), cx);
            }
            Bar::NewProject(folders) => {
                // Made where the window is: on another computer's workspace, there.
                let on = self.navigator.asked().workspace.clone();
                if self.leaving_new.contains(&on) {
                    self.let_new_go(&on);
                }
                self.go(Place::on(on.clone(), At::New), cx);
                if let Some(new) = (self.new_projects.get(&on)).filter(|_| !folders.is_empty()) {
                    new.read(cx).drop_in(&folders);
                }
            }
            Bar::NewFrom(from) => {
                self.on_bar(Bar::NewProject(Vec::new()), cx);
                let on = &self.navigator.asked().workspace;
                if let Some(new) = self.new_projects.get(on) {
                    new.read(cx).begin_from(&from);
                }
            }
            Bar::CloseNew => self.close_new(cx),
            Bar::Made(project) => {
                self.leaving_new.insert(project.workspace.clone());
                self.go(project, cx);
            }
            Bar::Select(None) => {
                self.tabs.change(tabs::home_opened);
                self.go(self.home_place(), cx);
            }
            Bar::Select(Some(id)) | Bar::Open(id) => {
                self.by_tab = true;
                self.go(self.place_of_tab(&id), cx);
            }
            Bar::CloseHome => {
                // Where another tab is left to have the window: the first project's, else the settings'.
                let first = self.open_tabs().into_iter().next();
                let settings = self.tabs.kept().is_some_and(|kept| kept.settings.is_some());
                if first.is_none() && !settings {
                    return;
                }
                self.tabs.change(tabs::home_dismissed);
                if matches!(self.navigator.asked().at, At::Home { .. }) {
                    match first {
                        Some(first) => {
                            self.by_tab = true;
                            self.go(self.place_of_tab(&first), cx);
                        }
                        None => self.open_settings(None, cx),
                    }
                }
            }
            Bar::Reorder { id, before } => {
                self.tabs
                    .change(|kept| tabs::moved(kept, &id, before.as_deref()));
                self.tabs_kept();
            }
            Bar::Althar => {
                let workspace = self.navigator.asked().workspace.clone();
                self.go(Place::on(workspace, At::Althar), cx);
            }
            Bar::CloseAlthar => {
                self.news.close();
                // The tab after it has the window: the first project's, else the home's.
                if self.navigator.asked().at == At::Althar {
                    let next = self.open_tabs().into_iter().next();
                    self.on_bar(Bar::Select(next), cx);
                }
            }
            Bar::CloseSettings => {
                self.tabs.change(tabs::settings_closed);
                self.settings.remove(&self.navigator.asked().workspace);
                // The tab after the settings' has the window: the first project's, else the home's.
                if matches!(self.navigator.asked().at, At::Settings { .. }) {
                    let next = self.open_tabs().into_iter().next();
                    self.on_bar(Bar::Select(next), cx);
                }
            }
        }
        cx.notify();
    }

    /// The new project's tab closes: nothing is made, and where it had the window, the last project's tab has it, else
    /// the home.
    fn close_new(&mut self, cx: &mut Context<WindowView>) {
        let on = self.navigator.asked().workspace.clone();
        let Some(new) = self.new_projects.get(&on) else {
            return;
        };
        new.read(cx).close();
        self.leaving_new.insert(on);
        if self.navigator.asked().at == At::New {
            let last = self.open_tabs().pop();
            self.on_bar(Bar::Select(last), cx);
        }
        self.sync(cx);
    }

    /// The page of a project made or let go goes, once it isn't on show.
    pub(super) fn let_new_go(&mut self, on: &str) {
        self.leaving_new.remove(on);
        self.new_projects.remove(on);
        self.navigator.close_new(on);
        if let Some(key) = key_of(&Place::on(on.to_owned(), At::New)) {
            self.screens.remove(&key);
            self.held.remove(&key);
            self.shown.remove(&key);
            self.observing.remove(&key);
        }
    }

    /// The pages in tabs of their own, by title, or by address where they have none yet.
    fn page_tabs(&self, cx: &App) -> Vec<PageTab> {
        let host = page_host(cx);
        let on = &self.navigator.asked().at;
        let tab = |owner: String| PageTab {
            title: (host.as_ref().and_then(|host| host.title(&owner)))
                .unwrap_or_else(|| words().app.projects.tabs_frame.page.to_owned())
                .into(),
            current: matches!(on, At::Page { owner: one } if *one == owner),
            id: owner.into(),
        };
        self.pages().tabs().into_iter().map(tab).collect()
    }

    /// The tab of the project being made, at the end of the bar; once made, its own has its id and stands in its place.
    fn making(&self, cx: &App) -> Option<ProjectTab> {
        let on = &self.navigator.asked().workspace;
        let new = (self.new_projects.get(on)).filter(|_| !self.leaving_new.contains(on))?;
        let making = new.read(cx).tab()?;
        Some(ProjectTab {
            seed: making.id.clone().into(),
            id: making.id.into(),
            name: making.name.into(),
            ink: making.ink,
            running: false,
            yours: 0,
            fixed: true,
        })
    }

    /// Whether `id` is the tab of the project being made.
    fn made_as(&self, id: &str, cx: &App) -> bool {
        self.making(cx)
            .is_some_and(|making| making.id.as_ref() == id)
    }

    /// Althar's settings, on `section` or the one their tab was last on.
    pub(super) fn open_settings(&mut self, section: Option<String>, cx: &mut Context<WindowView>) {
        self.open_settings_on(section, None, cx);
    }

    /// [`WindowView::open_settings`], with a computer opened out in Computers.
    pub(super) fn open_settings_on(
        &mut self,
        section: Option<String>,
        worker: Option<String>,
        cx: &mut Context<WindowView>,
    ) {
        let section = section
            .or_else(|| self.tabs.kept()?.settings)
            .unwrap_or_else(|| tabs::FIRST_SECTION.to_owned());
        let workspace = self.navigator.asked().workspace.clone();
        self.go(Place::on(workspace, At::Settings { section, worker }), cx);
    }

    /// Where Home is dismissed, the window never rests on it while a project has a tab: a launch starts there, and so
    /// does what goes home on its own.
    pub(super) fn not_home(&self, place: Place) -> Place {
        let dismissed = matches!(place.at, At::Home { .. })
            && self
                .tabs
                .kept()
                .is_some_and(|kept| kept.home == Some(false));
        let first = self
            .navigator
            .tabs()
            .iter()
            .filter(|_| dismissed)
            .find(|tab| tab.workspace == place.workspace)
            .cloned();
        first.unwrap_or(place)
    }

    /// The bar's own keys: a tab by its number, and the next or the last by Control-Tab. Whether it was one.
    pub(super) fn bar_key(&mut self, keystroke: &Keystroke, cx: &mut Context<WindowView>) -> bool {
        let modifiers = keystroke.modifiers;
        let open = self.open_tabs();
        let home = self.home_shows(&open);
        if primary_down(&modifiers) && !modifiers.alt && !modifiers.shift {
            let number = keystroke
                .key
                .parse::<usize>()
                .ok()
                .filter(|number| (1..=9).contains(number));
            if let Some(to) = number.and_then(|number| by_number(&open, number, home)) {
                self.on_bar(Bar::Select(to), cx);
                return true;
            }
        }
        // ⌘N: a project in a tab of its own, or, before there is one, a folder on the first screen, which hears it itself.
        if command_down(&modifiers)
            && !modifiers.alt
            && !modifiers.shift
            && keystroke.key == "n"
            && self.starting().is_none()
        {
            self.on_bar(Bar::NewProject(Vec::new()), cx);
            return true;
        }
        if modifiers.control && !modifiers.platform && !modifiers.alt && keystroke.key == "tab" {
            let on_settings = matches!(self.navigator.asked().at, At::Settings { .. });
            let settings =
                on_settings || self.tabs.kept().is_some_and(|kept| kept.settings.is_some());
            let mut stops = open;
            if settings {
                stops.insert(0, SETTINGS_STOP.to_owned());
            }
            let current = if on_settings {
                Some(SETTINGS_STOP.to_owned())
            } else {
                self.current_tab()
            };
            let step = if modifiers.shift { -1 } else { 1 };
            let next = beside(&stops, current.as_deref(), step, home);
            if next.as_deref() == Some(SETTINGS_STOP) {
                self.open_settings(None, cx);
            } else {
                self.on_bar(Bar::Select(next), cx);
            }
            return true;
        }
        false
    }

    /// How many wait on the person in a project: its board's count from the press of a merge on, else the runtime's.
    pub fn yours_in(&self, project: &ProjectSummary) -> u32 {
        match self.waiting.get(&project.id) {
            Some(count) => *count as u32,
            None => project.yours.get() as u32,
        }
    }

    /// The project whose tab has the window: the one on show, or a task's.
    pub(super) fn current_tab(&self) -> Option<String> {
        let asked = self.navigator.asked();
        match &asked.at {
            At::Thread { thread_id } => self.tabs.get().project_of(thread_id).map(str::to_owned),
            _ => asked.project_id().map(str::to_owned),
        }
    }

    pub(super) fn tabs(&self, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
        let asked = self.navigator.asked();
        let workspace = asked.workspace.clone();
        let projects = self.projects_of(&workspace).unwrap_or_default();
        // One not read yet has its tab, nameless until it is.
        let tab_of = |id: &str| {
            let project = projects.iter().find(|project| project.id == id);
            ProjectTab {
                id: id.to_owned().into(),
                name: project
                    .map(|project| project.name.clone())
                    .unwrap_or_default()
                    .into(),
                seed: id.to_owned().into(),
                ink: project
                    .and_then(|project| thread_kit::named(project.ink.as_str()))
                    .unwrap_or(ProjectInk::Clay),
                running: project.is_some_and(|project| project.working.get() > 0.0),
                yours: project.map_or(0, |project| self.yours_in(project)),
                fixed: false,
            }
        };
        let open = self.open_tabs();
        let others = projects
            .iter()
            .filter(|project: &&ProjectSummary| !open.contains(&project.id))
            .map(|project| tab_of(&project.id))
            .collect();
        let on_settings = matches!(asked.at, At::Settings { .. });
        // The project being made, at the end; on its page before it has a tab, the home's isn't the one on show.
        let making = self.making(cx);
        let on_new = asked.at == At::New;
        let making_id = making.as_ref().map(|making| making.id.clone());
        let settings = on_settings || self.tabs.kept().is_some_and(|kept| kept.settings.is_some());
        // Althar's own tab, until it's closed; an update with news brings it back, with its dot. On another computer's
        // home, the app's news is this computer's window's to tell: its tab shows there only while the window is on it.
        let on_althar = asked.at == At::Althar;
        let althar = (self.news.tab() && (workspace == HERE || on_althar)).then(|| AltharTab {
            current: on_althar,
            news: self.news.unseen(),
        });
        let props = ProjectTabsProps {
            althar,
            home: self.home_shows(&open),
            current: (self.current_tab().map(Into::into))
                .or_else(|| making_id.clone().filter(|_| on_new)),
            yours: projects.iter().map(|project| self.yours_in(project)).sum(),
            others,
            settings: settings.then_some(SettingsTab {
                current: on_settings,
            }),
            tabs: open.iter().map(|id| tab_of(id)).chain(making).collect(),
            pages: self.page_tabs(cx),
            lights: self.chrome.lights_in(window),
            controls: self.chrome.controls.clone(),
            maximized: super::super::chrome::buttons::maximized(window),
        };
        // The first project's too, while it is made in its tab.
        let any = !props.tabs.is_empty() || !props.others.is_empty();
        let says = |going: Going| {
            let goes = self.goes.clone();
            move |_: &mut Window, cx: &mut App| goes.tell(going.clone(), cx)
        };
        let (selects, closes, orders, opens) = (
            self.goes.clone(),
            self.goes.clone(),
            self.goes.clone(),
            self.goes.clone(),
        );
        let on = workspace.clone();
        self.chrome
            .wired(ProjectTabs::new("tabs", props).arrives(self.all_page.take()))
            .on_select(move |id, _, cx| {
                selects.tell(Going::Bar(Bar::Select(id.map(|id| id.to_string()))), cx)
            })
            .on_close(move |id, _, cx| {
                if making_id.as_ref() == Some(&id) {
                    return closes.tell(Going::Bar(Bar::CloseNew), cx);
                }
                let tab = Place::project(id.to_string()).in_workspace(on.clone());
                closes.tell(Going::CloseTab(tab), cx)
            })
            .on_reorder(move |id, before, _, cx| {
                orders.tell(
                    Going::Bar(Bar::Reorder {
                        id: id.to_string(),
                        before: before.map(|before| before.to_string()),
                    }),
                    cx,
                )
            })
            .on_open(move |id, _, cx| opens.tell(Going::Bar(Bar::Open(id.to_string())), cx))
            .on_open_home(says(Going::Bar(Bar::Select(None))))
            .when(!open.is_empty() || on_new || settings, |bar| {
                bar.on_close_home(says(Going::Bar(Bar::CloseHome)))
            })
            .on_new_project(says(Going::Bar(Bar::NewProject(Vec::new()))))
            .on_select_page({
                let (goes, on) = (self.goes.clone(), workspace.clone());
                move |owner, _, cx| {
                    let page = At::Page {
                        owner: owner.to_string(),
                    };
                    goes.go(Place::on(on.clone(), page), cx);
                }
            })
            .on_close_page({
                let pages = self.pages();
                move |owner, _, cx| {
                    if let Some(host) = page_host(cx) {
                        host.close(&owner, cx);
                    }
                    pages.forget(&owner);
                }
            })
            .on_select_settings(says(Going::OpenSettings(None)))
            .on_close_settings(says(Going::Bar(Bar::CloseSettings)))
            .on_select_althar(says(Going::Bar(Bar::Althar)))
            .on_close_althar(says(Going::Bar(Bar::CloseAlthar)))
            .when_some(
                self.workspaces_placed(&workspace, window, cx),
                |bar, menu| match menu.leads {
                    true => bar.start(menu.drawn),
                    // Its place before the tabs stays, empty, with the bar's gap after it, as Electron's bar has it.
                    false => bar.start(Empty).end(menu.drawn),
                },
            )
            .when_some(self.bar_end(), |bar, end| {
                (end.read(cx).parts(any))
                    .into_iter()
                    .fold(bar, ProjectTabs::end)
            })
    }

    /// The bar over the first screen, which is all page (`BareBar`), and over a workspace elsewhere as it opens: it drags the window, and has its buttons and the
    /// workspaces' menu.
    pub(super) fn bar_over_start(&self, window: &mut Window, cx: &mut App) -> Div {
        let (props, does) = self.chrome.bar_of(window);
        let bar = TitleBar::new("window-bar", props).window(does);
        let bar = match self.workspaces_placed(&self.navigator.asked().workspace, window, cx) {
            Some(menu) if menu.leads => bar.child(menu.drawn),
            Some(menu) => bar.end(menu.drawn),
            None => bar,
        };
        div()
            .absolute()
            .top_0()
            .left_0()
            .w_full()
            .child(bar.bg(gpui_kit::transparent_black()).border_b_0())
    }

    /// The workspaces' menu for the workspace the bar is on, where the app gives one, and which end of the bar it is at.
    fn workspaces_placed(
        &self,
        workspace: &str,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Placed> {
        let mut menu = self.workspaces_menu.as_ref()?(workspace, cx)?;
        let goes = self.goes.clone();
        // A phone pairs only where the workspace takes that from this window.
        if self.pairs_phones() {
            let goes = goes.clone();
            menu.pair = Some(Rc::new(move |_, cx| goes.tell(Going::PairPhone, cx)));
        }
        let says = |going: Going| -> Then {
            let goes = goes.clone();
            Rc::new(move |_, cx| goes.tell(going.clone(), cx))
        };
        menu.add_worker = Some(says(Going::AddWorker));
        let has_workers = (self.bar_end()).is_some_and(|end| end.read(cx).has_workers());
        menu.manage_workers = has_workers.then(|| says(Going::OpenComputer(None)));
        menu.problem = self.workspaces_problem.clone();
        menu.on_problem = Some({
            let goes = goes.clone();
            // The press that failed shuts the menu after it: heard past that, the menu opens again.
            Rc::new(move |why, cx: &mut App| {
                let goes = goes.clone();
                cx.defer(move |cx| goes.tell(Going::WorkspacesProblem(why), cx));
            })
        });
        Some(workspaces_menu(
            menu,
            self.workspaces_open,
            Rc::new(move |open, _, cx| goes.tell(Going::Workspaces(open), cx)),
            window,
            cx,
        ))
    }
}
