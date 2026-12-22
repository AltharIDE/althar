//! A project's screen (the renderer's `ProjectScreen` and `ProjectView`): its header, and under it the coordinator's
//! conversation beside its board, each shown or not as the person lays the home out.
//!
//! The conversation is the coordinator's own (`talk_view`); the board is the board's own screen.

use std::collections::HashSet;
use std::rc::Rc;

use althar_kit::primitives::{Edge, ResizeHandle, ResizeHandleProps};
use althar_kit_coordinator::TeamDialog;
use althar_words::words;
use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, IntoElement, Keystroke, ParentElement as _,
    Render, Styled, Subscription, Task, Window, div,
};
use jiff::Timestamp;

use super::model::ProjectModel;
use super::room::ProjectRoom;
use super::rooms::{HomeRoom, Pane, Room, home_of, shown_of, toggled};
use super::talk_view::{Said, TalkScreen};
use super::view::{On, ProjectIntent, ProjectShown, project};
use crate::features::automations::view::AutomationsScreen;
use crate::features::board::folds::BoardPlace;
use crate::features::board::lanes::{lanes_of, yours_of};
use crate::features::board::needs::{first_need_of, needs_of};
use crate::features::board::screen::{BoardScreen, ChangesTeam, OpensArtifact, Talk};
use crate::features::project_settings::page::{AskCoordinator, ProjectSettingsScreen};
use crate::features::runs::model::with_ask;
use crate::features::team::{ChangeTeam, team_change_of, view::team_dialog};
use crate::model::Scope;
use crate::navigation::tabs::Tabs;
use crate::navigation::{Place, place::ProjectSearch};
use crate::shared::code::bench::{BenchWidth, TALK_BENCH};
use crate::shared::composer::open_coordinator::{Coordinators, Showing};
use crate::state::Saved;
use crate::views::live::{Live, scope};
use crate::views::{Goes, taken};

/// Whether the conversation is on the right of the board, as the person last put it.
const SWAPPED: &str = "althar.swapped";

/// Makes the project's settings, beside its board, which says what trackers its tasks are on.
pub type MakesSettings =
    Rc<dyn Fn(&str, Entity<BoardScreen>, &mut App) -> Entity<ProjectSettingsScreen>>;

/// The project's rooms beside its home, as the window makes them.
pub struct Rooms {
    pub settings: MakesSettings,
    pub automations: Entity<AutomationsScreen>,
    /// The window's tabs, which keep the view each project was last on.
    pub tabs: Tabs,
}

pub struct ProjectScreen {
    workspace: String,
    live: Entity<Live>,
    model: ProjectModel,
    board: Entity<BoardScreen>,
    /// The coordinator's conversation, made once its thread is known.
    talk: Option<Entity<TalkScreen>>,
    /// The project's settings, made the first time they are opened.
    settings: Option<Entity<ProjectSettingsScreen>>,
    makes_settings: MakesSettings,
    /// Its automations: read while the project shows, as its header says one needs the person.
    automations: Entity<AutomationsScreen>,
    /// Which project's coordinator the window asks for: words said to this one from elsewhere (Home's place to ask) are
    /// taken here, and said in its conversation.
    coordinators: Coordinators,
    /// While it shows, the window knows a screen of this project can take words.
    showing: Option<Showing>,
    goes: Goes,
    saved: Saved,
    /// The view on show, and the home's layout to come back to from another view.
    room: Room,
    home: HomeRoom,
    tabs: Tabs,
    /// The visit whose address it took what it asks of, of the times its place was shown.
    visit: u32,
    swapped: bool,
    /// The conversation's width beside the board.
    width: BenchWidth,
    /// The error the person dismissed, until another is said.
    dismissed: Option<String>,
    shown: bool,
    /// A task's team, open from its row up next.
    team: Option<ChangeTeam>,
    scope: Scope,
    /// Its board is read, or said why it can't be.
    ready: bool,
    _saying: Option<[Subscription; 2]>,
    _telling: Task<()>,
    _observing: [Subscription; 6],
    _asked: Option<Subscription>,
}

impl ProjectScreen {
    pub fn new(
        project_id: String,
        live: Entity<Live>,
        goes: Goes,
        saved: Saved,
        coordinators: Coordinators,
        rooms: Rooms,
        cx: &mut Context<ProjectScreen>,
    ) -> ProjectScreen {
        let workspace = live.read(cx).workspace().clone();
        let (scope, telling) = scope(&workspace, cx);
        let model = ProjectModel::new(workspace.clone(), &project_id, &scope);
        let board = {
            let (live, goes, saved) = (live.clone(), goes.clone(), saved.clone());
            let room = ProjectRoom::new(
                workspace.clone(),
                &project_id,
                model.conversation().clone(),
                &scope,
            );
            cx.new(|cx| BoardScreen::new(project_id, live, goes, saved, room, cx))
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
            // Asked from the board, the coordinator's composer takes the keys, whichever pane it is under.
            cx.subscribe(&board, |this: &mut ProjectScreen, _, _: &Talk, cx| {
                if let Some(talk) = this.talk.clone() {
                    talk.update(cx, |talk, cx| talk.focus_composer(cx));
                }
            }),
            cx.observe(&rooms.automations, |_, _, cx| cx.notify()),
            cx.subscribe(
                &board,
                |this: &mut ProjectScreen, _, asked: &ChangesTeam, cx| {
                    this.change_team(&asked.0, cx)
                },
            ),
            // Its room opens; which one of its artifacts shows is the room's to take, once there is one.
            cx.subscribe(
                &board,
                |this: &mut ProjectScreen, _, _: &OpensArtifact, cx| {
                    this.asked(ProjectIntent::Room(Room::Artifacts), cx)
                },
            ),
        ];
        // The view it was last on, unless its address asks for one.
        let room = rooms
            .tabs
            .kept()
            .and_then(|kept| room_of(kept.rooms.get(model.project_id())?))
            .unwrap_or(Room::Both);
        ProjectScreen {
            workspace: workspace.id.clone(),
            live,
            model,
            board,
            talk: None,
            settings: None,
            makes_settings: rooms.settings,
            automations: rooms.automations,
            coordinators,
            showing: None,
            goes,
            room,
            home: home_of(room).unwrap_or(HomeRoom::Both),
            tabs: rooms.tabs,
            visit: 0,
            swapped: saved.get(SWAPPED).as_deref() == Some("true"),
            width: BenchWidth::new(saved.clone(), TALK_BENCH, 1280., &scope),
            dismissed: None,
            shown: false,
            team: None,
            scope,
            ready: false,
            saved,
            _saying: None,
            _telling: telling,
            _observing: observing,
            _asked: None,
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
            let (live, goes, saved) = (self.live.clone(), self.goes.clone(), self.saved.clone());
            let conversation = self.model.conversation().clone();
            let project = self.model.project_id().to_owned();
            let talk = cx.new(|cx| {
                TalkScreen::new(&project, &thread_id, conversation, live, goes, saved, cx)
            });
            // Said from under the board, the conversation comes back for the answer.
            let saying = cx.subscribe(&talk, |this, _, _: &Said, cx| {
                let panes = shown_of(this.room);
                if panes.board && !panes.talk {
                    this.asked(ProjectIntent::TogglePane(Pane::Talk), cx);
                }
            });
            // Its conversation read, it takes the words that waited for it.
            let reading = cx.observe(&talk, |this, _, cx| this.claim(cx));
            self._saying = Some([saying, reading]);
            self.talk = Some(talk);
        }
        let panes = shown_of(self.room);
        if let Some(talk) = &self.talk {
            // Its composer shows under the board where the conversation doesn't.
            let shows = self.shown && (panes.talk || panes.board);
            talk.update(cx, |talk, cx| talk.set_shown(shows, cx));
        }
        // Settings read what trackers the project is on from its board.
        let settles = self.room == Room::Settings;
        let shows = self.shown && (panes.board || settles);
        let place = match panes.talk && panes.board {
            true => BoardPlace::Beside,
            false => BoardPlace::Alone,
        };
        self.board.update(cx, |board, cx| {
            board.set_place(place, cx);
            board.set_shown(shows, cx);
        });
        if settles && self.settings.is_none() {
            let make = self.makes_settings.clone();
            let settings = make(self.model.project_id(), self.board.clone(), cx);
            self._asked = Some(cx.subscribe(
                &settings,
                |this: &mut ProjectScreen, _, _: &AskCoordinator, cx| this.ask_what_runs(cx),
            ));
            self.settings = Some(settings);
        }
        if let Some(settings) = &self.settings {
            settings.read(cx).set_shown(self.shown && settles, cx);
        }
        let (name, talk) = (self.model.name().unwrap_or_default(), self.talk.clone());
        let (read, shows) = (self.shown, self.shown && self.room == Room::Automations);
        self.automations.update(cx, |automations, cx| {
            automations.follow(&name, talk.as_ref());
            automations.set_read(read);
            automations.set_shown(shows, cx);
        });
        self.claim(cx);
    }

    /// Takes what the window asks of this project's coordinator, once its conversation is read: the conversation shows,
    /// and words said to it from elsewhere go as its composer's do, shown at once at the thread's end, on the agent
    /// picked. Those it doesn't take wait in its composer, under the line saying why.
    fn claim(&mut self, cx: &mut Context<ProjectScreen>) {
        if !self.shown {
            self.showing = None;
            return;
        }
        let project_id = self.model.project_id().to_owned();
        if self.showing.is_none() {
            self.showing = self.coordinators.shown_screen(&project_id, false);
        }
        let Some(talk) = self
            .talk
            .as_ref()
            .map(|talk| talk.read(cx))
            .filter(|talk| talk.read_whole())
            .map(|talk| talk.model().clone())
        else {
            return;
        };
        let mut wanted = false;
        self.coordinators.claim(Some(&project_id), |words| {
            wanted = true;
            words.map(|words| talk.say_for(&words))
        });
        if wanted {
            self.asked(ProjectIntent::Room(Room::Talk), cx);
        }
    }

    /// It shows, or no longer does: its panes are told, each as the layout shows it.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<ProjectScreen>) {
        self.shown = shown;
        self.model.set_shown(shown);
        self.follow(cx);
        self.ready = self.board.read(cx).ready();
        cx.notify();
    }

    /// Asks the coordinator to work out what the project runs: its conversation, the ask in its composer unsent, after
    /// what the person had written there, for them to change or send.
    fn ask_what_runs(&mut self, cx: &mut Context<ProjectScreen>) {
        self.asked(ProjectIntent::Room(Room::Talk), cx);
        if let Some(talk) = self.talk.clone() {
            let model = talk.read(cx).model().clone();
            model.composing().drafts.set_text(model.draft(), with_ask);
            talk.update(cx, |talk, cx| talk.focus_composer(cx));
        }
    }

    /// What its address asks, taken anew at each visit: a room, of its settings a section, and of its automations the one
    /// open.
    pub fn visited(&mut self, search: &ProjectSearch, visit: u32, cx: &mut Context<ProjectScreen>) {
        if std::mem::replace(&mut self.visit, visit) == visit {
            return;
        }
        if let Some(room) = search.room.as_deref().and_then(room_of) {
            self.asked(ProjectIntent::Room(room), cx);
        }
        if let (Some(section), Some(settings)) = (&search.section, &self.settings) {
            settings.update(cx, |settings, cx| settings.open(section, cx));
        }
        if let Some(automation) = &search.automation {
            self.automations
                .update(cx, |all, cx| all.open(automation, cx));
        }
    }

    /// Opens a task's team, while it can still change.
    fn change_team(&mut self, task_id: &str, cx: &mut Context<ProjectScreen>) {
        let board = self.board.read(cx).model().board();
        let task = (board.iter().flat_map(|board| &board.tasks))
            .find(|task| task.task_id == task_id && team_change_of(task).is_some());
        let workspace = self.live.read(cx).workspace().clone();
        self.team = task.and_then(|task| ChangeTeam::open(&workspace, task, &self.scope));
        cx.notify();
    }

    /// The team's dialog, for its task as the board reads it now, until it is closed.
    fn team_dialog(&mut self, cx: &App) -> Option<TeamDialog> {
        self.team.take_if(|team| team.closed());
        let team = self.team.as_ref()?;
        let board = self.board.read(cx);
        let snapshot = board.model().board();
        let task = (snapshot.iter().flat_map(|board| &board.tasks))
            .find(|task| task.task_id == team.task_id());
        let models = board.models();
        Some(team_dialog(
            team,
            task,
            &board.agents(),
            models.as_ref().map_or(&[][..], |models| models.as_slice()),
            &self.saved,
        ))
    }

    /// The window came back to the front.
    pub fn came_forward(&self, cx: &App) {
        if let Some(settings) = &self.settings {
            settings.read(cx).came_forward();
        }
    }

    /// Read, or said why it can't be: it draws as itself once its board does.
    pub fn ready(&self) -> bool {
        self.ready
    }

    /// Does what a key of the screen's does, wherever the focus is but where something is typed: whether it was one.
    pub fn pressed(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<ProjectScreen>,
    ) -> bool {
        let modifiers = keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform || taken(window, cx) {
            return false;
        }
        let covered = self.room == Room::Settings
            && self
                .settings
                .as_ref()
                .is_some_and(|settings| settings.read(cx).covered());
        if covered {
            return false;
        }
        // The home's panes: away from it, the pane picked goes back to it, showing.
        let pane = match keystroke.key.as_str() {
            "c" => Pane::Talk,
            "b" => Pane::Board,
            _ => return false,
        };
        self.asked(ProjectIntent::TogglePane(pane), cx);
        true
    }

    /// The divider between the conversation and the board, which draws the conversation wider or narrower.
    fn divider(&self, width: f32, cx: &mut Context<ProjectScreen>) -> AnyElement {
        let me = cx.entity().downgrade();
        let hears = |then: fn(&BenchWidth, f64)| {
            let me = me.clone();
            move |width: f32, _: &mut Window, cx: &mut App| {
                let _ = me.update(cx, |this, cx| {
                    then(&this.width, f64::from(width));
                    cx.notify();
                });
            }
        };
        let resets = me.clone();
        ResizeHandle::new(
            "project-divider",
            ResizeHandleProps {
                value: width,
                min: self.width.min() as f32,
                max: self.width.max(None) as f32,
                label: words().app.projects.project_view.width.into(),
                edge: if self.swapped { Edge::Start } else { Edge::End },
                ..ResizeHandleProps::default()
            },
        )
        .on_change(hears(|both, width| both.set(width)))
        .on_commit(hears(|both, width| both.keep(width)))
        .on_reset(move |_, cx| {
            let _ = resets.update(cx, |this, cx| {
                this.width.reset();
                cx.notify();
            });
        })
        .into_any_element()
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
            ProjectIntent::SwapPanes => {
                self.swapped = !self.swapped;
                self.saved.set(SWAPPED, self.swapped.to_string());
            }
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
        self.tabs.view(self.model.project_id(), self.room.as_str());
        self.follow(cx);
        cx.notify();
    }
}

/// The view an address or the tabs name, if they name one.
fn room_of(name: impl AsRef<str>) -> Option<Room> {
    Room::ALL
        .into_iter()
        .find(|room| room.as_str() == name.as_ref())
}

impl Render for ProjectScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<ProjectScreen>) -> impl IntoElement {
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
        let panes = shown_of(self.room);
        let docked = self
            .talk
            .as_ref()
            .filter(|_| panes.board && !panes.talk)
            .map(|talk| talk.read(cx).composer().clone().into_any_element());
        self.width
            .resized(f64::from(f32::from(window.viewport_size().width)));
        let width = self.width.width(None) as f32;
        let divider = self.divider(width, cx);
        let team = self.team_dialog(cx);
        let drawn = project(
            ProjectShown {
                name: &name,
                seed: self.model.project_id(),
                ink: &ink,
                running: lanes.as_ref().map(|lanes| lanes.at_work),
                yours: lanes.as_ref().map(yours_of),
                first_need: first_need.as_deref(),
                needs: &needs,
                room: self.room,
                panes,
                swapped: self.swapped,
                keys: self.shown,
                error: error.as_deref(),
                talk_width: width,
                divider: Some(divider),
                conversation,
                docked,
                board: self.board.clone().into_any_element(),
                instead: match self.room {
                    Room::Settings => self.settings.clone().map(IntoElement::into_any_element),
                    Room::Automations => Some(self.automations.clone().into_any_element()),
                    _ => None,
                },
                automations_need_you: self.automations.read(cx).needs_you(),
            },
            on,
        );
        div().size_full().child(drawn).children(team)
    }
}
