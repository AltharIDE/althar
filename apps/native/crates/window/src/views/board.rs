//! A project's board, as a placeholder lists it (the renderer's `features/board`): its open tasks, then its settled
//! ones, each opening its conversation, read ahead as the person reaches for it.
//!
//! Kept hidden, it reads nothing as the store moves: only while it shows, and once as it is made or comes back, and
//! then only where what it reads (its cards, the projects' names) is not the same as last time.

use std::sync::Arc;

use althar_store::screens::Board;
use althar_store::store::ShownById;
use althar_words::words;
use gpui_kit::{
    Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Subscription, TestSupportExt, Window, div,
    px,
};

use super::live::{Holds, Live};
use super::style::{self, EDGE, GAP, colour, theme};
use super::{Goes, Openers, opener};
use crate::models::{BoardView, TaskRow, board_view, board_wants};
use crate::navigation::Place;

pub struct BoardScreen {
    workspace: String,
    project_id: String,
    live: Entity<Live>,
    holds: Holds,
    shown: bool,
    view: BoardView,
    /// What the view was made of: its board and the projects, the same `Arc`s while the store's are.
    read: Option<(Arc<Board>, Arc<ShownById>)>,
    goes: Goes,
    openers: Openers,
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
            workspace: workspace.id.clone(),
            project_id,
            live,
            holds: Holds::new(workspace),
            shown: false,
            view: BoardView::default(),
            read: None,
            goes,
            openers: Openers::default(),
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

    /// The view again, from the store as it is now, while it shows, or as it is first made.
    fn refresh(&mut self, cx: &mut Context<BoardScreen>) {
        if !self.shown && self.read.is_some() {
            return;
        }
        let workspace = self.live.read(cx).workspace().clone();
        let synced = workspace.synced();
        let snapshot = synced.snapshot();
        let board = synced
            .store()
            .screens()
            .board(&self.project_id)
            .read(&snapshot);
        if let Some((was, projects)) = &self.read
            && Arc::ptr_eq(was, &board)
            && Arc::ptr_eq(projects, &snapshot.projects)
        {
            return;
        }
        let view = board_view(&self.project_id, &board, &snapshot);
        self.read = Some((board, snapshot.projects.clone()));
        if view != self.view {
            self.view = view;
            cx.notify();
        }
    }

    fn task(
        &mut self,
        task: &TaskRow,
        window: &mut Window,
        cx: &mut Context<BoardScreen>,
    ) -> impl IntoElement + use<> {
        let theme = theme();
        let id = format!("task-{}", task.task_id);
        let place = Place::thread(task.thread_id.clone()).in_workspace(self.workspace.clone());
        let focus = self.openers.focus(&id, &place, &self.goes, window, cx);
        opener(id, task.title.clone(), place, &self.goes, &focus)
            .py(px(GAP / 2.))
            .text_size(style::prose())
            .text_color(colour(theme.t_1))
            .hover(|style| style.bg(colour(theme.hover_paper)))
            .child(SharedString::from(task.title.clone()))
            .test_support()
    }
}

impl Render for BoardScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<BoardScreen>) -> impl IntoElement {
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
        let rows = self.view.clone();
        let open: Vec<_> = rows
            .open
            .iter()
            .map(|task| self.task(task, window, cx))
            .collect();
        let settled: Vec<_> = rows
            .settled
            .iter()
            .map(|task| self.task(task, window, cx))
            .collect();
        let listed: Vec<String> = rows
            .open
            .iter()
            .chain(&rows.settled)
            .map(|task| format!("task-{}", task.task_id))
            .collect();
        self.openers
            .keep_only(&listed.iter().map(String::as_str).collect::<Vec<_>>());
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
            .children(open)
            .child(heading(lanes.settled))
            .children(settled)
    }
}
