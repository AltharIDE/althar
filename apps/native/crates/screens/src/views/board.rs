//! A project's board, as a placeholder lists it (the renderer's `features/board`): its open tasks, then its settled
//! ones, each opening its conversation, read ahead as the pointer rests on it.

use althar_words::words;
use gpui_kit::{
    Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Render, Role,
    SharedString, StatefulInteractiveElement, Styled, Subscription, TestSupportExt, Window, div,
    px,
};

use super::Goes;
use super::live::{Holds, Live};
use super::style::{self, EDGE, GAP, colour, theme};
use crate::models::{BoardView, TaskRow, board_view, board_wants};
use crate::navigation::Place;

pub struct BoardScreen {
    project_id: String,
    live: Entity<Live>,
    holds: Holds,
    shown: bool,
    view: BoardView,
    goes: Goes,
    _observing: Subscription,
}

impl BoardScreen {
    pub fn new(
        project_id: String,
        live: Entity<Live>,
        goes: Goes,
        cx: &mut Context<BoardScreen>,
    ) -> BoardScreen {
        let workspace = live.read(cx).workspace().clone();
        let observing = cx.observe(&live, |this: &mut BoardScreen, _, cx| this.refresh(cx));
        let mut screen = BoardScreen {
            project_id,
            live,
            holds: Holds::new(workspace),
            shown: false,
            view: BoardView::default(),
            goes,
            _observing: observing,
        };
        screen.refresh(cx);
        screen
    }

    pub fn project_id(&self) -> &str {
        &self.project_id
    }

    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<BoardScreen>) {
        self.shown = shown;
        let wanted = if shown {
            board_wants(&self.project_id)
        } else {
            Vec::new()
        };
        self.holds.set(wanted, cx);
        self.refresh(cx);
    }

    pub fn ready(&self) -> bool {
        self.view.ready
    }

    pub fn view(&self) -> &BoardView {
        &self.view
    }

    fn refresh(&mut self, cx: &mut Context<BoardScreen>) {
        let workspace = self.live.read(cx).workspace().clone();
        let synced = workspace.synced();
        let snapshot = synced.snapshot();
        let board = synced
            .store()
            .screens()
            .board(&self.project_id)
            .read(&snapshot);
        let view = board_view(&self.project_id, &board, &snapshot);
        if view != self.view {
            self.view = view;
            cx.notify();
        }
    }

    fn task(&self, task: &TaskRow) -> impl IntoElement + use<> {
        let theme = theme();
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
            .text_size(style::prose())
            .text_color(colour(theme.t_1))
            .hover(|style| style.bg(colour(theme.hover_paper)))
            .child(SharedString::from(task.title.clone()))
            .test_support()
    }
}

impl Render for BoardScreen {
    fn render(&mut self, _: &mut Window, _: &mut Context<BoardScreen>) -> impl IntoElement {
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
        let lanes = words().kit.foundations.board_lane;
        div()
            .id(SharedString::from(format!("board-{}", self.project_id)))
            .size_full()
            .overflow_y_scroll()
            .px(px(EDGE * 2.))
            .bg(colour(theme.n_2))
            .child(
                div()
                    .pt(px(EDGE))
                    .text_size(style::lede())
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colour(theme.t_1))
                    .child(SharedString::from(
                        self.view.name.clone().unwrap_or_default(),
                    )),
            )
            .child(heading(lanes.running))
            .children(self.view.open.iter().map(|task| self.task(task)))
            .child(heading(lanes.settled))
            .children(self.view.settled.iter().map(|task| self.task(task)))
    }
}
