//! Home, as a placeholder shows it (the renderer's `features/home`): the projects, each opening its board, and the
//! tasks Home shows across them, each opening its conversation, read ahead as the pointer rests on it.

use althar_words::words;
use gpui_kit::{
    Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Render, Role,
    SharedString, StatefulInteractiveElement, Styled, Subscription, TestSupportExt, Window, div,
    px,
};

use super::Goes;
use super::live::{Holds, Live};
use super::style::{self, EDGE, GAP, colour, theme};
use crate::models::{HomeView, home_view, home_wants};
use crate::navigation::Place;

pub struct HomeScreen {
    live: Entity<Live>,
    holds: Holds,
    shown: bool,
    view: HomeView,
    goes: Goes,
    _observing: Subscription,
}

impl HomeScreen {
    pub fn new(live: Entity<Live>, goes: Goes, cx: &mut Context<HomeScreen>) -> HomeScreen {
        let workspace = live.read(cx).workspace().clone();
        let observing = cx.observe(&live, |this: &mut HomeScreen, _, cx| this.refresh(cx));
        let mut screen = HomeScreen {
            live,
            holds: Holds::new(workspace),
            shown: false,
            view: HomeView::default(),
            goes,
            _observing: observing,
        };
        screen.refresh(cx);
        screen
    }

    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<HomeScreen>) {
        self.shown = shown;
        self.refresh(cx);
    }

    pub fn ready(&self) -> bool {
        self.view.ready
    }

    pub fn view(&self) -> &HomeView {
        &self.view
    }

    fn refresh(&mut self, cx: &mut Context<HomeScreen>) {
        let workspace = self.live.read(cx).workspace().clone();
        let synced = workspace.synced();
        let snapshot = synced.snapshot();
        let home = synced.store().screens().home().read(&snapshot);
        // What it holds follows what it lists: each project's open tasks once the projects are read.
        let wanted = if self.shown {
            home_wants(&snapshot)
        } else {
            Vec::new()
        };
        self.holds.set(wanted, cx);
        let view = home_view(&home, &snapshot);
        if view != self.view {
            self.view = view;
            cx.notify();
        }
    }
}

impl Render for HomeScreen {
    fn render(&mut self, _: &mut Window, _: &mut Context<HomeScreen>) -> impl IntoElement {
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
        let projects = self.view.projects.iter().map(|project| {
            let goes = self.goes.clone();
            let place = Place::project(project.id.clone());
            div()
                .id(SharedString::from(format!("project-{}", project.id)))
                .role(Role::Link)
                .aria_label(SharedString::from(project.name.clone()))
                .on_click(move |_, _, cx| goes.go(place.clone(), cx))
                .py(px(GAP / 2.))
                .text_size(style::lede())
                .text_color(colour(theme.t_1))
                .hover(|style| style.bg(colour(theme.hover_paper)))
                .child(SharedString::from(project.name.clone()))
                .test_support()
        });
        let tasks = self.view.tasks.iter().map(|task| {
            let goes = self.goes.clone();
            let resting = self.goes.clone();
            let place = Place::thread(task.thread_id.clone());
            let ahead = place.clone();
            div()
                .id(SharedString::from(format!("task-{}", task.task_id)))
                .role(Role::Link)
                .aria_label(SharedString::from(task.title.clone()))
                .on_click(move |_, _, cx| goes.go(place.clone(), cx))
                .on_hover(move |rests, _, cx| resting.toward(rests.then(|| ahead.clone()), cx))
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
        });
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
