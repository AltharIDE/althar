//! Home, as a placeholder shows it (the renderer's `features/home`): the projects, each opening its board, and the
//! tasks Home shows across them, each opening its conversation, read ahead as the person reaches for it.
//!
//! Kept hidden, it reads nothing as the store moves: only while it shows, and once as it is made or comes back, and
//! then only where what it reads (Home's cards, the projects listed, their names) is not the same as last time.

use std::sync::Arc;

use althar_store::screens::HomeScreen as Home;
use althar_store::store::{CollectionView, ShownById, Snapshot};
use althar_store::wire::CollectionKey;
use althar_words::words;
use gpui_kit::{
    Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Subscription, TestSupportExt, Window, div,
    px,
};

use super::live::{Holds, Live};
use super::style::{self, EDGE, GAP, colour, theme};
use super::{Goes, Openers, opener};
use crate::models::{HomeView, home_view, home_wants};
use crate::navigation::Place;

/// What Home's view was made of, the same `Arc`s while the store's are.
type Read = (Arc<Home>, Option<Arc<CollectionView>>, Arc<ShownById>);

pub struct HomeScreen {
    workspace: String,
    live: Entity<Live>,
    holds: Holds,
    shown: bool,
    view: HomeView,
    read: Option<Read>,
    goes: Goes,
    openers: Openers,
    _observing: Subscription,
}

impl HomeScreen {
    pub fn new(live: Entity<Live>, goes: Goes, cx: &mut Context<HomeScreen>) -> HomeScreen {
        let workspace = live.read(cx).workspace().clone();
        let observing = cx.observe(&live, |this: &mut HomeScreen, _, cx| this.refresh(cx));
        let mut screen = HomeScreen {
            workspace: workspace.id.clone(),
            live,
            holds: Holds::new(workspace),
            shown: false,
            view: HomeView::default(),
            read: None,
            goes,
            openers: Openers::default(),
            _observing: observing,
        };
        screen.refresh(cx);
        screen
    }

    /// The workspace's Home lets go of the chat it had open: its tab opens it bare from now on.
    pub fn leave_chat(&self, cx: &mut Context<HomeScreen>) {
        self.goes
            .tell(super::Going::LeaveHomeChat(self.workspace.clone()), cx);
    }

    /// It shows, or no longer does: what it holds goes as it hides, and coming back it reads the store as it is now.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<HomeScreen>) {
        self.shown = shown;
        if !shown {
            self.holds.set(Vec::new(), cx);
        }
        self.refresh(cx);
    }

    pub fn ready(&self) -> bool {
        self.view.ready
    }

    pub fn view(&self) -> &HomeView {
        &self.view
    }

    /// The view again, from the store as it is now, while it shows, or as it is first made.
    fn refresh(&mut self, cx: &mut Context<HomeScreen>) {
        if !self.shown && self.read.is_some() {
            return;
        }
        let workspace = self.live.read(cx).workspace().clone();
        let synced = workspace.synced();
        let snapshot = synced.snapshot();
        let home = synced.store().screens().home().read(&snapshot);
        // What it holds follows what it lists: each project's open tasks once the projects are read.
        if self.shown {
            self.holds.set(home_wants(&snapshot), cx);
        }
        let read = read_of(home, &snapshot);
        if self.read.as_ref().is_some_and(|was| same(was, &read)) {
            return;
        }
        let view = home_view(&read.0, &snapshot);
        self.read = Some(read);
        if view != self.view {
            self.view = view;
            cx.notify();
        }
    }
}

fn read_of(home: Arc<Home>, snapshot: &Snapshot) -> Read {
    (
        home,
        snapshot
            .collections
            .get(&CollectionKey::Projects.name())
            .cloned(),
        snapshot.projects.clone(),
    )
}

fn same(a: &Read, b: &Read) -> bool {
    Arc::ptr_eq(&a.0, &b.0)
        && match (&a.1, &b.1) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
        && Arc::ptr_eq(&a.2, &b.2)
}

impl Render for HomeScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<HomeScreen>) -> impl IntoElement {
        let theme = theme();
        let heading = |words: &'static str| {
            div()
                .pt(px(EDGE))
                .pb(px(GAP / 2.))
                .text_size(style::text())
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colour(theme.t_2))
                .child(words)
        };
        let ws = self.workspace.clone();
        let projects: Vec<_> = self
            .view
            .projects
            .iter()
            .map(|project| {
                let id = format!("project-{}", project.id);
                let place = Place::project(project.id.clone()).in_workspace(ws.clone());
                let focus = self.openers.focus(&id, &place, &self.goes, window, cx);
                opener(id, project.name.clone(), place, &self.goes, &focus)
                    .py(px(GAP / 2.))
                    .text_size(style::lede())
                    .text_color(colour(theme.t_1))
                    .hover(|style| style.bg(colour(theme.hover_paper)))
                    .child(SharedString::from(project.name.clone()))
                    .test_support()
            })
            .collect();
        let tasks: Vec<_> = self
            .view
            .tasks
            .iter()
            .map(|task| {
                let id = format!("task-{}", task.task_id);
                let place = Place::thread(task.thread_id.clone()).in_workspace(ws.clone());
                let focus = self.openers.focus(&id, &place, &self.goes, window, cx);
                opener(id, task.title.clone(), place, &self.goes, &focus)
                    .py(px(GAP / 2.))
                    .flex()
                    .gap(px(GAP))
                    .hover(|style| style.bg(colour(theme.hover_paper)))
                    .child(
                        div()
                            .text_size(style::prose())
                            .text_color(colour(theme.t_1))
                            .child(SharedString::from(task.title.clone())),
                    )
                    .children(task.project.clone().map(|project| {
                        div()
                            .text_size(style::text())
                            .text_color(colour(theme.t_3))
                            .child(SharedString::from(project))
                    }))
                    .test_support()
            })
            .collect();
        let listed: Vec<String> = self
            .view
            .projects
            .iter()
            .map(|project| format!("project-{}", project.id))
            .chain(
                self.view
                    .tasks
                    .iter()
                    .map(|task| format!("task-{}", task.task_id)),
            )
            .collect();
        self.openers
            .keep_only(&listed.iter().map(String::as_str).collect::<Vec<_>>());
        div()
            .id("home")
            .size_full()
            .overflow_y_scroll()
            .px(px(EDGE * 2.))
            .bg(colour(theme.n_2))
            .child(heading(words().kit.home.project_list.title))
            .children(projects)
            .child(heading(words().kit.foundations.board_lane.running))
            .children(tasks)
    }
}
