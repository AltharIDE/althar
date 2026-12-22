//! The window's bar: the home's tab, which can be dismissed, the settings' while they are open, and the projects', in the
//! order the person put them (the renderer's `features/tabs`: `useTabs`, `TabsFrame`).

use althar_contract::ProjectSummary;
use althar_kit::foundations::ProjectInk;
use althar_kit_chrome::project_tabs::{ProjectTab, ProjectTabs, ProjectTabsProps, SettingsTab};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{App, Context, IntoElement, Keystroke, Window};

use super::WindowView;
use crate::navigation::tabs::{self, TabPlace, beside, by_number};
use crate::navigation::{At, Place};
use crate::shared::thread::kit as thread_kit;
use crate::views::{Bar, Going};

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

    pub(super) fn on_bar(&mut self, bar: Bar, cx: &mut Context<WindowView>) {
        match bar {
            Bar::Select(None) => {
                self.tabs.change(tabs::home_opened);
                self.go(self.home_place(), cx);
            }
            Bar::Select(Some(id)) | Bar::Open(id) => self.go(self.place_of_tab(&id), cx),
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
                        Some(first) => self.go(self.place_of_tab(&first), cx),
                        None => self.open_settings(None, cx),
                    }
                }
            }
            Bar::Reorder { id, before } => {
                self.tabs
                    .change(|kept| tabs::moved(kept, &id, before.as_deref()));
                self.tabs_kept();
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

    /// Althar's settings, on `section` or the one their tab was last on.
    pub(super) fn open_settings(&mut self, section: Option<String>, cx: &mut Context<WindowView>) {
        let section = section
            .or_else(|| self.tabs.kept()?.settings)
            .unwrap_or_else(|| tabs::FIRST_SECTION.to_owned());
        let workspace = self.navigator.asked().workspace.clone();
        self.go(Place::on(workspace, At::Settings { section }), cx);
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
        let primary = if cfg!(target_os = "macos") {
            modifiers.platform
        } else {
            modifiers.control
        };
        if primary && !modifiers.alt && !modifiers.shift {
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

    /// The project whose tab has the window: the one on show, or a task's.
    fn current_tab(&self) -> Option<String> {
        let asked = self.navigator.asked();
        match &asked.at {
            At::Thread { thread_id } => self.tabs.get().project_of(thread_id).map(str::to_owned),
            _ => asked.project_id().map(str::to_owned),
        }
    }

    pub(super) fn tabs(&self, window: &Window, cx: &App) -> impl IntoElement + use<> {
        let asked = self.navigator.asked();
        let workspace = asked.workspace.clone();
        let projects = self.projects_of(&workspace, cx).unwrap_or_default();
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
                yours: project.map_or(0, |project| project.yours.get() as u32),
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
        let settings = on_settings || self.tabs.kept().is_some_and(|kept| kept.settings.is_some());
        let props = ProjectTabsProps {
            home: self.home_shows(&open),
            current: self.current_tab().map(Into::into),
            yours: projects
                .iter()
                .map(|project| project.yours.get() as u32)
                .sum(),
            others,
            settings: settings.then_some(SettingsTab {
                current: on_settings,
            }),
            tabs: open.iter().map(|id| tab_of(id)).collect(),
            lights: self.chrome.lights_in(window),
            controls: self.chrome.controls.clone(),
            maximized: window.is_maximized(),
            ..ProjectTabsProps::default()
        };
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
            .wired(ProjectTabs::new("tabs", props))
            .on_select(move |id, _, cx| {
                selects.tell(Going::Bar(Bar::Select(id.map(|id| id.to_string()))), cx)
            })
            .on_close(move |id, _, cx| {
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
            .when(!open.is_empty() || settings, |bar| {
                bar.on_close_home(says(Going::Bar(Bar::CloseHome)))
            })
            .on_select_settings(says(Going::OpenSettings(None)))
            .on_close_settings(says(Going::Bar(Bar::CloseSettings)))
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
}
