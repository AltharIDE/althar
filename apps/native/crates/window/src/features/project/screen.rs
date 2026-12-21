//! A project's screen (the renderer's `ProjectScreen` and `ProjectView`): its header, and under it the coordinator's
//! conversation beside its board, each shown or not as the person lays the home out.
//!
//! The conversation is drawn by the window's thread view on the coordinator's thread (`views::thread`), standing in for
//! the project's own thread with its cards until that is ported; the board is the board's own screen.

use std::collections::HashSet;
use std::rc::Rc;

use gpui_kit::{
    App, AppContext, Context, Entity, IntoElement, Render, Styled, Subscription, Task, Window, div,
};
use jiff::Timestamp;

use super::model::ProjectModel;
use super::rooms::{HomeRoom, Room, home_of, shown_of, toggled};
use super::view::{On, ProjectIntent, ProjectShown, project};
use crate::features::board::lanes::{lanes_of, yours_of};
use crate::features::board::needs::{first_need_of, needs_of};
use crate::features::board::screen::BoardScreen;
use crate::navigation::Place;
use crate::shared::composer::open_coordinator::{Coordinators, Showing};
use crate::state::Saved;
use crate::views::live::{Live, scope};
use crate::views::{Goes, ThreadScreen};

pub struct ProjectScreen {
    workspace: String,
    live_workspace: Rc<althar_client::Workspace>,
    live: Entity<Live>,
    model: ProjectModel,
    board: Entity<BoardScreen>,
    /// The coordinator's conversation, made once its thread is known.
    talk: Option<Entity<ThreadScreen>>,
    /// Which project's coordinator the window asks for: words said to this one from elsewhere (Home's place to ask) are
    /// taken here, and said in its conversation.
    coordinators: Coordinators,
    /// While it shows, the window knows a screen of this project can take words.
    showing: Option<Showing>,
    goes: Goes,
    /// The view on show, and the home's layout to come back to from another view.
    room: Room,
    home: HomeRoom,
    swapped: bool,
    /// The error the person dismissed, until another is said.
    dismissed: Option<String>,
    shown: bool,
    /// Its board is read, or said why it can't be.
    ready: bool,
    _telling: Task<()>,
    _observing: [Subscription; 2],
}

impl ProjectScreen {
    pub fn new(
        project_id: String,
        live: Entity<Live>,
        goes: Goes,
        saved: Saved,
        coordinators: Coordinators,
        cx: &mut Context<ProjectScreen>,
    ) -> ProjectScreen {
        let workspace = live.read(cx).workspace().clone();
        let (scope, telling) = scope(&workspace, cx);
        let model = ProjectModel::new(workspace.clone(), &project_id, &scope);
        let board = {
            let (live, goes) = (live.clone(), goes.clone());
            cx.new(|cx| BoardScreen::new(project_id, live, goes, saved, cx))
        };
        let observing = [
            cx.observe(&live, |this: &mut ProjectScreen, _, cx| {
                if this.shown {
                    this.follow(cx);
                    cx.notify();
                }
            }),
            // The board moves: the header's counts follow, and the window hears the screen is ready.
            cx.observe(&board, |this: &mut ProjectScreen, board, cx| {
                this.ready = board.read(cx).ready();
                cx.notify();
            }),
        ];
        ProjectScreen {
            workspace: workspace.id.clone(),
            live_workspace: workspace.clone(),
            live,
            model,
            board,
            talk: None,
            coordinators,
            showing: None,
            goes,
            room: Room::Both,
            home: HomeRoom::Both,
            swapped: false,
            dismissed: None,
            shown: false,
            ready: false,
            _telling: telling,
            _observing: observing,
        }
    }

    pub fn project_id(&self) -> &str {
        self.model.project_id()
    }

    pub fn model(&self) -> &ProjectModel {
        &self.model
    }

    /// The coordinator's conversation, made the first time its thread is known, and told whether it shows.
    fn follow(&mut self, cx: &mut Context<ProjectScreen>) {
        if self.talk.is_none()
            && let Some(thread_id) = self.model.coordinator_thread_id()
        {
            let live = self.live.clone();
            let talk = cx.new(|cx| ThreadScreen::new(thread_id, live, cx));
            self.talk = Some(talk);
        }
        let panes = shown_of(self.room);
        if let Some(talk) = &self.talk {
            let shows = self.shown && panes.talk;
            talk.update(cx, |talk, cx| talk.set_shown(shows, cx));
        }
        let shows = self.shown && panes.board;
        self.board
            .update(cx, |board, cx| board.set_shown(shows, cx));
        self.claim();
    }

    /// Where the coordinator's thread ends, as the store holds it: what the person says goes after it.
    fn last_sequence(&self, thread_id: &str) -> f64 {
        let synced = self.live_workspace.synced();
        let snapshot = synced.snapshot();
        let thread = synced.store().screens().thread(thread_id);
        thread
            .read(&snapshot)
            .items
            .last()
            .and_then(|item| item.item()?.get("sequence")?.as_f64())
            .unwrap_or(0.)
    }

    /// Takes what the window asks of this project's coordinator, once its conversation is read: words said to it from
    /// elsewhere are said here, shown at once at the thread's end.
    fn claim(&mut self) {
        if !self.shown {
            self.showing = None;
            return;
        }
        let project_id = self.model.project_id().to_owned();
        if self.showing.is_none() {
            self.showing = self.coordinators.shown_screen(&project_id, false);
        }
        let conversation = self.model.conversation().clone();
        let Some(thread_id) = conversation.thread_id() else {
            return;
        };
        let after = self.last_sequence(&thread_id);
        self.coordinators.claim(Some(&project_id), |words| {
            words.map(|words| conversation.say(&words, false, after))
        });
    }

    /// It shows, or no longer does: its panes are told, each as the layout shows it.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<ProjectScreen>) {
        self.shown = shown;
        self.model.set_shown(shown);
        self.follow(cx);
        self.ready = self.board.read(cx).ready();
        cx.notify();
    }

    /// Read, or said why it can't be: it draws as itself once its board does.
    pub fn ready(&self) -> bool {
        self.ready
    }

    fn asked(&mut self, intent: ProjectIntent, cx: &mut Context<ProjectScreen>) {
        match intent {
            ProjectIntent::Room(room) => {
                if let Some(home) = home_of(room) {
                    self.home = home;
                }
                self.room = room;
            }
            ProjectIntent::TogglePane(pane) => {
                self.home = toggled(self.room, self.home, pane);
                self.room = self.home.into();
            }
            ProjectIntent::SwapPanes => self.swapped = !self.swapped,
            ProjectIntent::OpenNeed { thread_id } => self.goes.go(
                Place::thread(thread_id).in_workspace(self.workspace.clone()),
                cx,
            ),
            ProjectIntent::Talk => {
                self.home = HomeRoom::Both;
                self.room = Room::Both;
            }
            ProjectIntent::DismissError => self.dismissed = self.model.error(),
        }
        self.follow(cx);
        cx.notify();
    }
}

impl Render for ProjectScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<ProjectScreen>) -> impl IntoElement {
        let listed = self.model.project();
        let name = self.model.name().unwrap_or_default();
        let ink = listed
            .as_ref()
            .map(|project| project.ink.as_str().to_owned())
            .unwrap_or_default();
        // What runs and what needs the person, as the board's lanes count them; none before the board is read.
        let board = self.board.read(cx);
        let lanes = board.model().board().map(|snapshot| {
            let actions = board.model().actions();
            lanes_of(&snapshot, &actions.merging(), &HashSet::new())
        });
        let now = Timestamp::now()
            .strftime("%Y-%m-%dT%H:%M:%S%.3fZ")
            .to_string();
        let needs = lanes
            .as_ref()
            .map(|lanes| needs_of(lanes, &|id| id.unwrap_or_default().to_owned(), None, &now))
            .unwrap_or_default();
        let first_need = lanes.as_ref().and_then(|lanes| first_need_of(lanes, None));
        let error = self
            .model
            .error()
            .filter(|error| self.dismissed.as_ref() != Some(error));
        let me = cx.entity().downgrade();
        let on: On = Rc::new(move |intent: ProjectIntent, _: &mut Window, cx: &mut App| {
            let _ = me.update(cx, |this, cx| this.asked(intent, cx));
        });
        let conversation = match &self.talk {
            Some(talk) => talk.clone().into_any_element(),
            None => div().size_full().into_any_element(),
        };
        project(
            ProjectShown {
                name: &name,
                seed: self.model.project_id(),
                ink: &ink,
                running: lanes.as_ref().map(|lanes| lanes.at_work),
                yours: lanes.as_ref().map(yours_of),
                first_need: first_need.as_deref(),
                needs: &needs,
                room: self.room,
                panes: shown_of(self.room),
                swapped: self.swapped,
                keys: self.shown,
                error: error.as_deref(),
                conversation,
                board: self.board.clone().into_any_element(),
            },
            on,
        )
    }
}
