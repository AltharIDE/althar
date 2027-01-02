//! A project's screen (the renderer's `ProjectScreen` and `ProjectView`): its header, and under it the coordinator's
//! conversation beside its board, each shown or not as the person lays the home out.
//!
//! The conversation is the coordinator's own (`talk_view`); the board is the board's own screen.

use std::collections::HashSet;
use std::rc::Rc;

use althar_client::reads::cache::Watch;
use althar_client::reads::keys;
use althar_contract::ProjectRepository;
use althar_kit::css::{Module, el};
use althar_kit::primitives::{Edge, ResizeHandle, ResizeHandleProps};
use althar_kit_chrome::room_switch::ArtifactsNews;
use althar_kit_thread::thread::ThreadMeasure;
use althar_kit_thread::thread_skeleton::ThreadSkeleton;
use althar_store::wire::CollectionKey;
use althar_words::words;
use gpui_kit::{
    AnyElement, AnyView, App, AppContext, Context, Entity, IntoElement, Keystroke, ParentElement,
    Render, Styled, Subscription, Task, Window, div,
};

use super::header_reads::{HeaderReads, made_of};
use super::model::ProjectModel;
use super::room::ProjectRoom;
use super::rooms::{HomeRoom, Pane, Room, home_of, is_home, shown_of, toggled};
use super::runs::{RunsLead, have_of, runs_of};
use super::talk_view::{Said, ShowsTalk, TalkScreen, move_failed};
use super::view::{On, ProjectIntent, ProjectShown, RoomsShown, project, rooms};
use crate::features::automations::view::AutomationsScreen;
use crate::features::board::folds::BoardPlace;
use crate::features::board::lanes::{lanes_of, yours_of};
use crate::features::board::needs::{first_need_of, needs_of};
use crate::features::board::screen::{BoardScreen, ClearsAside, OpensArtifact, Talk, TeamWays};
use crate::features::browser::pages::{Pages, Where};
use crate::features::canvases::artifacts::{ArtifactsModel, is_new};
use crate::features::canvases::artifacts_view::ArtifactsScreen;
use crate::features::canvases::opening::ask_to_open;
use crate::features::foot::view::{FootAt, FootView};
use crate::features::project_settings::page::{AskCoordinator, ProjectSettingsScreen};
use crate::features::runs::model::with_ask;
use crate::features::runs::running_view::RunsView;
use crate::features::team::view::{team_dialog, team_not_yet};
use crate::features::team::{ChangesTeam, TeamOf, TeamStands, team_line};
use crate::model::Scope;
use crate::navigation::tabs::Tabs;
use crate::navigation::{Place, place::ProjectSearch};
use crate::shared::cards::run_of::RanAt;
use crate::shared::code::bench::{BenchWidth, TALK_BENCH};
use crate::shared::code::view::steps;
use crate::shared::composer::open_coordinator::{Coordinators, Showing};
use crate::shared::models::browser::Browsing;
use crate::shared::thread::workbench_view::Over;
use crate::shared::ticks::Ticks;
use crate::shared::window::preferences::PreferenceStore;
use crate::shared::window::read_failed::read_failed;
use crate::state::Saved;
use crate::styles;
use crate::views::live::{Live, Streams, scope};
use crate::views::parts;
use crate::views::{Goes, host, taken, typed};

static STYLES: Module = styles::module("renderer/features/project/Project.module.css");

/// Whether the conversation is on the right of the board, as the person last put it.
const SWAPPED: &str = "althar.swapped";

/// Makes the project's settings, beside its board, which says what trackers its tasks are on.
pub type MakesSettings =
    Rc<dyn Fn(&str, Entity<BoardScreen>, &mut App) -> Entity<ProjectSettingsScreen>>;

/// The project's rooms beside its home, as the window makes them.
pub struct Rooms {
    pub settings: MakesSettings,
    pub automations: Entity<AutomationsScreen>,
    /// The app's own preferences.
    pub preferences: Rc<PreferenceStore>,
    /// The window's tabs, which keep the view each project was last on.
    pub tabs: Tabs,
}

/// The error the person dismissed, for as long as it stands: said again after it was mended, or another, it shows.
#[derive(Default)]
struct Dismissed(Option<String>);

impl Dismissed {
    fn follow(&mut self, error: Option<&str>) {
        self.0
            .take_if(|dismissed| error != Some(dismissed.as_str()));
    }

    fn is(&self, error: &str) -> bool {
        self.0.as_deref() == Some(error)
    }
}

pub struct ProjectScreen {
    scope: Scope,
    /// What it runs, once its coordinator's thread is known, which holds each run's card.
    runs: Option<RunsView>,
    ticks: Ticks,
    /// A team opened from a card in the conversation or a row of the board, whichever of them shows.
    team: Option<TeamOf>,
    /// Every model, behind the team dialog's pickers.
    team_models: Browsing,
    _changing: Vec<Subscription>,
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
    /// What its agents made to keep: read while the project shows, as its header says one is new.
    artifacts: Entity<ArtifactsScreen>,
    /// Which project's coordinator the window asks for: words said to this one from elsewhere (Home's place to ask) are
    /// taken here, and said in its conversation.
    coordinators: Coordinators,
    /// What the project runs, its tasks' too, and its terminals, along its foot.
    foot: Entity<FootView>,
    /// A new terminal opens in its first repository, by its name.
    repositories: Watch<Vec<ProjectRepository>>,
    /// What its header says beside its board.
    header: HeaderReads,
    /// While it shows, the window knows a screen of this project can take words.
    showing: Option<Showing>,
    goes: Goes,
    saved: Saved,
    /// The view on show, and the home's layout to come back to from another view.
    room: Room,
    home: HomeRoom,
    tabs: Tabs,
    preferences: Rc<PreferenceStore>,
    /// The visit whose address it took what it asks of, of the times its place was shown.
    visit: u32,
    swapped: bool,
    /// The conversation's width beside the board.
    width: BenchWidth,
    /// Told as that is dragged: the panes alone are drawn again for it.
    sizes: Entity<Streams>,
    dismissed: Dismissed,
    shown: bool,
    /// The project's name as the store last had it, for what is drawn of the store itself.
    named: Option<String>,
    _saying: Option<[Subscription; 3]>,
    _telling: Task<()>,
    _observing: [Subscription; 7],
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
        let (sizing, sizes) = Streams::part_of(&scope, cx);
        let model = ProjectModel::new(workspace.clone(), &project_id, &scope);
        let room = ProjectRoom::new(
            workspace.clone(),
            &project_id,
            model.conversation().clone(),
            &scope,
        );
        let runs = (room.clone(), scope.clone());
        let board = {
            let (live, goes, saved) = (live.clone(), goes.clone(), saved.clone());
            let preferences = rooms.preferences.clone();
            cx.new(|cx| BoardScreen::new(project_id, live, goes, saved, room, &preferences, cx))
        };
        let foot = {
            cx.new(|cx| {
                FootView::new(
                    &workspace,
                    model.project_id(),
                    FootAt::default(),
                    &saved,
                    None,
                    // Its card in the coordinator's thread, as a card's Run again has it.
                    Rc::new(move |launch, _| {
                        let (room, scope) = &runs;
                        let again = room.run_again(&RanAt {
                            task_id: launch.task_id.clone(),
                            runnable_id: launch.runnable_id.clone(),
                            at: None,
                        });
                        scope.detach(async move {
                            again.await;
                        });
                        true
                    }),
                    cx,
                )
            })
        };
        let told = scope.clone();
        let repositories =
            workspace
                .reads()
                .watch(&keys::repositories(model.project_id()), false, move || {
                    told.changed()
                });
        let artifacts = {
            let (live, goes, saved) = (live.clone(), goes.clone(), saved.clone());
            let (id, preferences) = (model.project_id().to_owned(), rooms.preferences.clone());
            cx.new(|cx| ArtifactsScreen::new(&id, live, goes, saved, preferences, cx))
        };
        let observing = [
            cx.observe(&live, |this: &mut ProjectScreen, _, cx| {
                if this.shown {
                    this.follow(cx);
                    // Of the store its own draw has the project's name, and what stands in a home's place or over it. The
                    // board and the conversation each say as they move.
                    let name = this.model.name();
                    if this.named != name || !is_home(this.room) || this.team.is_some() {
                        this.named = name;
                        cx.notify();
                    }
                }
            }),
            // The board moves: the header's counts follow, and the window hears the screen is ready.
            cx.observe(&board, |_, _, cx| cx.notify()),
            // Asked from the board, the coordinator's composer takes the keys, whichever pane it is under.
            cx.subscribe(&board, |this: &mut ProjectScreen, _, _: &Talk, cx| {
                if let Some(talk) = this.talk.clone() {
                    talk.update(cx, |talk, cx| talk.focus_composer(cx));
                }
            }),
            // An aside cleared from the board's chip goes at once, as from its pill.
            cx.subscribe(
                &board,
                |this: &mut ProjectScreen, _, asked: &ClearsAside, cx| {
                    if let Some(talk) = &this.talk {
                        talk.read(cx).asides().clear(std::slice::from_ref(&asked.0));
                    }
                },
            ),
            cx.observe(&rooms.automations, |_, _, cx| cx.notify()),
            cx.observe(&artifacts, |_, _, cx| cx.notify()),
            // Its room opens on it, as itself.
            cx.subscribe(
                &board,
                |this: &mut ProjectScreen, _, asked: &OpensArtifact, cx| {
                    ask_to_open(&this.workspace, this.model.project_id(), &asked.0);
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
        let header_of = model.project_id().to_owned();
        ProjectScreen {
            ticks: Ticks::new(&scope),
            scope: scope.clone(),
            runs: None,
            team: None,
            team_models: Browsing::new(&workspace, &saved, &scope),
            _changing: vec![cx.subscribe(&board, |this, _, asked: &ChangesTeam, cx| {
                this.change_team(&asked.task_id, cx)
            })],
            workspace: workspace.id.clone(),
            live,
            model,
            board,
            talk: None,
            settings: None,
            makes_settings: rooms.settings,
            automations: rooms.automations,
            artifacts,
            coordinators,
            foot,
            repositories,
            header: HeaderReads::new(&workspace, &header_of, &scope),
            showing: None,
            goes,
            room,
            home: home_of(room).unwrap_or(HomeRoom::Both),
            tabs: rooms.tabs,
            preferences: rooms.preferences,
            visit: 0,
            swapped: saved.get(SWAPPED).as_deref() == Some("true"),
            width: BenchWidth::unmeasured(saved.clone(), TALK_BENCH, &sizing),
            sizes,
            dismissed: Dismissed::default(),
            shown: false,
            named: None,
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
            let board = self.board.clone();
            let preferences = self.preferences.clone();
            let talk = cx.new(|cx| {
                TalkScreen::new(
                    &thread_id,
                    conversation,
                    live,
                    goes,
                    saved,
                    &preferences,
                    board,
                    cx,
                )
            });
            // Said from under the board, the conversation comes back for the answer.
            let saying = cx.subscribe(&talk, |this, _, _: &Said, cx| {
                let panes = shown_of(this.room);
                if panes.board && !panes.talk {
                    if let Some(talk) = &this.talk {
                        talk.read(cx).asides().back();
                    }
                    this.asked(ProjectIntent::TogglePane(Pane::Talk), cx);
                }
            });
            // Its conversation read, it takes the words that waited for it.
            let reading = cx.observe(&talk, |this, _, cx| this.claim(cx));
            // A message found by a search is shown in the conversation, in the whole room.
            let showing = cx.subscribe(&talk, |this, _, _: &ShowsTalk, cx| {
                if this.room != Room::Talk {
                    this.asked(ProjectIntent::Room(Room::Talk), cx);
                }
            });
            self._saying = Some([saying, reading, showing]);
            let room = talk.read(cx).model().plans().room().clone();
            let me = cx.entity().downgrade();
            let foot = self.foot.clone();
            self.runs = Some(runs_of(
                room,
                &self.live.read(cx).workspace().clone(),
                self.model.project_id(),
                &self.saved,
                self.goes.clone(),
                RunsLead {
                    on_ask: Rc::new(move |_, cx| {
                        let _ = me.update(cx, |this, cx| this.ask_what_runs(cx));
                    }),
                    on_terminal: Rc::new(move |window, cx| {
                        foot.update(cx, |foot, cx| foot.new_terminal(window, cx));
                    }),
                },
                &self.scope,
            ));
            self._changing
                .push(cx.subscribe(&talk, |this, _, asked: &ChangesTeam, cx| {
                    this.change_team(&asked.task_id, cx)
                }));
            let helped = talk.read(cx).composer().downgrade();
            self.foot.update(cx, |foot, _| {
                foot.set_on_help(Rc::new(move |fix, printed, cx| {
                    let _ = helped.update(cx, |composer, _| composer.help(&fix, printed));
                }));
            });
            let ways = {
                let plans = talk.read(cx).model().plans().room().clone();
                let (starts, holds, names) = (plans.clone(), plans, talk.clone());
                TeamWays {
                    start: Rc::new(move |plan| starts.start_plan(plan, None)),
                    hold: Rc::new(move |plan| holds.hold_plan(plan)),
                    line: Rc::new(move |plan, cx| team_line(plan, &names.read(cx).model().names())),
                }
            };
            self.board.update(cx, |board, _| board.set_team(ways));
            self.talk = Some(talk);
        }
        if let Some(runs) = &self.runs {
            runs.set_shown(self.shown);
        }
        let panes = shown_of(self.room);
        if let Some(talk) = &self.talk {
            // Its composer shows under the board where the conversation doesn't.
            let shows = self.shown && (panes.talk || panes.board);
            talk.update(cx, |talk, cx| {
                talk.set_docked(panes.board && !panes.talk, cx);
                talk.set_shown(shows, cx);
            });
        }
        // Its header's counts, its asides' pills and its settings' trackers are read of its board, on every view.
        let settles = self.room == Room::Settings;
        let place = match panes.talk && panes.board {
            true => BoardPlace::Beside,
            false => BoardPlace::Alone,
        };
        self.board.update(cx, |board, cx| {
            if !panes.board {
                board.left();
            }
            board.set_place(place, cx);
            board.set_shown(self.shown, cx);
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
        let talk = (self.talk.as_ref()).map(|talk| talk.read(cx).model().clone());
        let here = self.shown && self.room == Room::Artifacts;
        self.artifacts.update(cx, |artifacts, cx| {
            artifacts.follow(talk, cx);
            artifacts.set_shown(read, here, cx);
        });
        self.claim(cx);
    }

    fn change_team(&mut self, task_id: &str, cx: &mut Context<ProjectScreen>) {
        self.team = Some(TeamOf::new(task_id));
        cx.notify();
    }

    /// The team being changed, over whichever of the conversation and the board shows, and before the board is read.
    fn draw_team(&mut self, cx: &mut Context<ProjectScreen>) -> Option<AnyElement> {
        // Saved, or closed: it goes.
        self.team.take_if(|team| team.closed());
        let team = self.team.as_ref()?;
        let workspace = self.live.read(cx).workspace().clone();
        let (board, error) = {
            let model = self.board.read(cx).model();
            (model.board(), model.error())
        };
        let tasks = board.as_deref().map(|board| board.tasks.as_slice());
        let stands = team.stands(&workspace, tasks, error, &self.scope);
        if let TeamStands::Team(open) = &stands {
            let task = tasks.and_then(|all| all.iter().find(|one| one.task_id == open.task_id()));
            let talk = self.talk.as_ref().map(|talk| talk.read(cx).model().clone());
            let agents = talk.as_ref().and_then(|talk| talk.agents());
            let models = talk.as_ref().and_then(|talk| talk.models());
            let dialog = team_dialog(
                open,
                task,
                &agents.unwrap_or_default(),
                models.as_deref().map_or(&[], Vec::as_slice),
                &self.saved,
                &self.team_models,
            );
            return Some(dialog.into_any_element());
        }
        let (project_id, me) = (self.model.project_id().to_owned(), cx.entity().downgrade());
        let scope = self.scope.clone();
        let again = move |_: &mut Window, _: &mut App| {
            // The store reads it again itself, in a moment: another try holds it again.
            let (at, key) = (workspace.clone(), CollectionKey::open(project_id.clone()));
            scope.detach(async move {
                at.synced().hold(key.clone()).await;
                at.synced().release(&key);
            });
        };
        let dialog = team_not_yet(stands, again, move |_, cx| {
            let _ = me.update(cx, |this, cx| {
                this.team = None;
                cx.notify();
            });
        });
        dialog.map(IntoElement::into_any_element)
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
            if let Some(talk) = &self.talk {
                talk.read(cx).asides().back();
            }
            self.asked(ProjectIntent::Room(Room::Talk), cx);
        }
    }

    /// The coordinator's conversation, once its thread is known.
    pub fn talk(&self) -> Option<&Entity<TalkScreen>> {
        self.talk.as_ref()
    }

    /// What is open beside the coordinator's conversation.
    pub fn beside(&self, cx: &App) -> Option<AnyView> {
        self.talk.as_ref()?.read(cx).beside().cloned()
    }

    /// Shows `view` beside the coordinator's conversation: the project goes to its conversation, the board stepping
    /// aside for it, and comes back to what was there before once it closes, even after Althar starts again. Whether it
    /// does: not before the conversation is known.
    pub fn set_beside(&mut self, view: Option<AnyView>, cx: &mut Context<ProjectScreen>) -> bool {
        let Some(talk) = self.talk.clone() else {
            return false;
        };
        let before = format!("althar.before.{}", self.model.project_id());
        let opens = view.is_some();
        let was = talk.read(cx).beside().is_some();
        talk.update(cx, |talk, cx| talk.set_beside(view, cx));
        if opens {
            if self.room != Room::Talk {
                self.saved.set(&before, self.room.as_str());
                self.asked(ProjectIntent::Room(Room::Talk), cx);
            }
        } else if was {
            let kept = self.saved.get(&before);
            self.saved.remove(&before);
            let back = [Room::Both, Room::Board]
                .into_iter()
                .find(|room| kept.as_deref() == Some(room.as_str()));
            // Gone to a tab of its own, it isn't closed: the conversation stays as it is.
            let tabbed =
                Pages::of(&self.saved).place_of(self.model.project_id()) == Some(Where::Tab);
            if let Some(back) = back.filter(|_| self.room == Room::Talk && !tabbed) {
                self.asked(ProjectIntent::Room(back), cx);
            }
        }
        true
    }

    /// It shows, or no longer does: its panes are told, each as the layout shows it.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<ProjectScreen>) {
        self.shown = shown;
        self.model.set_shown(shown);
        self.repositories.set_shown(shown);
        self.header.set_shown(shown);
        self.follow(cx);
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

    pub fn automations(&self) -> &Entity<AutomationsScreen> {
        &self.automations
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
                .update(cx, |all, cx| all.visit(automation, cx));
        }
    }

    /// The window came back to the front.
    pub fn came_forward(&self, cx: &App) {
        if let Some(settings) = &self.settings {
            settings.read(cx).came_forward();
        }
        if let Some(talk) = &self.talk {
            talk.read(cx).came_forward();
        }
    }

    /// Read, or said why it can't be: it draws as itself once its board does, and its conversation's head is read, which
    /// the header's Run and branch come with, or they would come in beside the views and move them from under the pointer.
    pub fn ready(&self, cx: &App) -> bool {
        let read = self.model.conversation().head().is_some() || self.model.error().is_some();
        read && self.board.read(cx).ready()
    }

    /// Whether a launch may open on it: its board is read. Its head waits on each agent's sign-in, which the workspace
    /// checks only once the first screen is up, and which can take seconds.
    pub fn opens(&self, cx: &App) -> bool {
        self.board.read(cx).ready()
    }

    /// Does what a key of the screen's does, wherever the focus is but where something is typed: whether it was one.
    pub fn pressed(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<ProjectScreen>,
    ) -> bool {
        // The terminal's key, wherever the focus is: in the terminal too, and in what is typed.
        if FootView::is_key(keystroke) {
            let foot = self.foot.clone();
            foot.update(cx, |foot, cx| foot.pressed(keystroke, window, cx));
            return true;
        }
        let modifiers = keystroke.modifiers;
        // From the artifact open, back to all of them.
        if keystroke.key == "escape"
            && !modifiers.modified()
            && self.room == Room::Artifacts
            && !taken(window, cx)
        {
            return self
                .artifacts
                .update(cx, |artifacts, cx| artifacts.back(cx));
        }
        // ⌘J, from anywhere in the window, over the conversation: the search over every one of them.
        if (modifiers.platform || modifiers.control)
            && !modifiers.shift
            && !modifiers.alt
            && keystroke.key.eq_ignore_ascii_case("j")
        {
            let Some(talk) = self.talk.clone().filter(|_| shown_of(self.room).talk) else {
                return false;
            };
            talk.update(cx, |talk, cx| talk.toggle_search(cx));
            return true;
        }
        // ⌥↓ and ⌥↑: the next and the last of the code the conversation names.
        if let Some(forward) = steps(keystroke)
            && let Some(talk) = self.talk.clone().filter(|_| shown_of(self.room).talk)
            && !typed(window)
        {
            talk.update(cx, |talk, cx| talk.step(forward, cx));
            return true;
        }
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
        if keystroke.key == "escape"
            && (self.talk.as_ref())
                .is_some_and(|talk| talk.update(cx, |talk, cx| talk.close_opened(cx)))
        {
            return true;
        }
        let pane = match keystroke.key.as_str() {
            "c" => Pane::Talk,
            "b" => Pane::Board,
            "t" => {
                self.asked(ProjectIntent::ToggleFoot, cx);
                return true;
            }
            _ => return false,
        };
        self.asked(ProjectIntent::TogglePane(pane), cx);
        true
    }

    /// The divider between the conversation and the board, which draws the conversation wider or narrower.
    fn divider(&self, width: f32) -> AnyElement {
        let hears = |then: fn(&BenchWidth, f64)| {
            let (width, sizes) = (self.width.clone(), self.sizes.clone());
            move |to: f32, _: &mut Window, cx: &mut App| {
                then(&width, f64::from(to));
                sizes.update(cx, |_, cx| cx.notify());
            }
        };
        let (reset, sizes) = (self.width.clone(), self.sizes.clone());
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
            reset.reset();
            sizes.update(cx, |_, cx| cx.notify());
        })
        .into_any_element()
    }

    /// The conversation and the board; `lands`: a card comes down on that.
    fn draw_rooms(
        &mut self,
        lands: bool,
        window: &mut Window,
        cx: &mut Context<ProjectScreen>,
    ) -> AnyElement {
        let panes = shown_of(self.room);
        // Why a move on an aside failed, over the board where the conversation doesn't show.
        let failed = (self.talk.as_ref().filter(|_| !panes.talk))
            .and_then(|talk| move_failed(talk.read(cx).asides().moves()));
        let docked = self
            .talk
            .as_ref()
            .filter(|_| panes.board && !panes.talk)
            .map(|talk| talk.read(cx).composer().clone().into_any_element());
        self.width
            .resized(f64::from(f32::from(window.viewport_size().width)));
        let width = self.width.width(None) as f32;
        // Each is drawn alone as it alone moves, but for what the project draws with it: a card coming down on the board, a
        // panel the conversation leaves over it.
        let board = match lands {
            true => self.board.clone().into_any_element(),
            false => parts::view(&self.board).into_any_element(),
        };
        let over_board = (panes.talk && panes.board).then(|| Over {
            talk: f64::from(width),
            room: f64::from(f32::from(window.viewport_size().width)) - f64::from(width),
            swapped: self.swapped,
        });
        let laid = self.talk.as_ref().map(|talk| {
            let place = talk.read(cx).board_place();
            place.set(over_board);
            place.place().into_any_element()
        });
        let conversation = match &self.talk {
            Some(talk) if talk.read(cx).leaves_a_bench() => talk.clone().into_any_element(),
            // Where the board is matters to it once a panel opens over that, which it is told of then.
            Some(talk) => parts::view_by(talk, over_board.is_some()).into_any_element(),
            // Its thread isn't known: being read, or why it couldn't be.
            None => match self.model.error() {
                None => el(&STYLES, "reading").element(ThreadMeasure::new().child(
                    ThreadSkeleton::new("project-reading", words().app.shared.pending.thread),
                )),
                Some(error) => {
                    let reads = self.live.read(cx).workspace().reads().clone();
                    el(&STYLES, "loading").element(read_failed("project-failed", error, &reads))
                }
            }
            .into_any_element(),
        };
        rooms(RoomsShown {
            panes,
            swapped: self.swapped,
            talk_width: width,
            divider: self.divider(width),
            conversation,
            laid,
            docked,
            // No taller than its room: the lanes scroll, and the composer stays under them.
            board: div()
                .size_full()
                .min_h_0()
                .flex()
                .flex_col()
                .children(failed)
                .child(div().flex_1().min_h_0().child(board))
                .into_any_element(),
        })
    }

    fn asked(&mut self, intent: ProjectIntent, cx: &mut Context<ProjectScreen>) {
        let was = self.room;
        match intent {
            ProjectIntent::Room(room) => {
                if let Some(home) = home_of(room) {
                    self.home = home;
                }
                self.room = room;
            }
            ProjectIntent::Home => self.room = self.home.into(),
            ProjectIntent::TogglePane(pane) => {
                let before = shown_of(self.room);
                self.home = toggled(self.room, self.home, pane);
                self.room = self.home.into();
                // What More shows again comes in.
                let now = shown_of(self.room);
                if now.board && !before.board {
                    self.board.update(cx, |board, cx| board.appear(cx));
                }
                if let Some(talk) = self.talk.as_ref().filter(|_| now.talk && !before.talk) {
                    talk.update(cx, |talk, cx| talk.appear(cx));
                }
            }
            ProjectIntent::SwapPanes => {
                self.swapped = !self.swapped;
                self.saved.set(SWAPPED, self.swapped.to_string());
            }
            ProjectIntent::ToggleFoot => self.foot.read(cx).toggle_shown(cx),
            ProjectIntent::OpenNeed { thread_id } => self.goes.go(
                Place::thread(thread_id).in_workspace(self.workspace.clone()),
                cx,
            ),
            ProjectIntent::Talk => {
                self.home = HomeRoom::Both;
                self.room = Room::Both;
            }
            ProjectIntent::DismissError => self.dismissed = Dismissed(self.model.error()),
        }
        self.tabs.view(self.model.project_id(), self.room.as_str());
        if shown_of(was).talk
            && !shown_of(self.room).talk
            && let Some(talk) = &self.talk
        {
            talk.read(cx).put_away();
        }
        self.follow(cx);
        cx.notify();
        if was == Room::Settings
            && self.room != Room::Settings
            && let Some(settings) = &self.settings
        {
            settings.update(cx, |settings, cx| settings.put_away(cx));
        }
    }
}

/// Violet on their room where one finished something you haven't opened, cobalt while one is drawn.
fn news_of(artifacts: &ArtifactsModel) -> Option<ArtifactsNews> {
    if artifacts.canvases().iter().any(is_new) {
        Some(ArtifactsNews::New)
    } else {
        let drawn = artifacts.drawing();
        (drawn.iter().any(|one| one.working == Some(true))).then_some(ArtifactsNews::Drawing)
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
        let now = althar_words::clock::now()
            .strftime("%Y-%m-%dT%H:%M:%S%.3fZ")
            .to_string();
        let needs = lanes
            .as_ref()
            .map(|lanes| needs_of(lanes, &|id| id.unwrap_or_default().to_owned(), None, &now))
            .unwrap_or_default();
        let first_need = lanes.as_ref().and_then(|lanes| first_need_of(lanes, None));
        // Not that the conversation can't be read, which is said where it would be.
        let read = self.model.conversation().head().is_some();
        self.dismissed.follow(self.model.error().as_deref());
        let error =
            (self.model.said_over(self.room)).filter(|error| read && !self.dismissed.is(error));
        let me = cx.entity().downgrade();
        let on: On = Rc::new(move |intent: ProjectIntent, _: &mut Window, cx: &mut App| {
            let _ = me.update(cx, |this, cx| this.asked(intent, cx));
        });
        let runs = self.runs.as_ref().zip(self.model.conversation().head());
        let (runs, over) = match runs {
            Some((runs, head)) => {
                let going = head.launches.iter().any(|launch| launch.ended.is_none());
                self.ticks.shown(self.shown, going);
                let board = self.board.read(cx).model().board();
                let drawn = runs.draw(have_of(&name, &head, board.as_deref(), &now));
                let shown = drawn.place.into_iter().chain([drawn.button]).collect();
                (shown, drawn.over)
            }
            None => (Vec::new(), None),
        };
        let over = over.or_else(|| self.draw_team(cx));
        let panes = shown_of(self.room);
        let place = (self.repositories.data())
            .and_then(|all| all.first().map(|one| one.name.clone()))
            .unwrap_or_else(|| name.clone());
        self.foot.update(cx, |foot, _| {
            foot.set_at(FootAt {
                task_id: None,
                place,
            });
        });
        let all = self.repositories.data();
        let listing = all.as_deref().map(Vec::as_slice);
        let trackers = self.header.trackers(lanes.as_ref());
        let opens = host(cx);
        let parts = made_of(
            listing,
            listed
                .as_ref()
                .map_or(&[], |one| one.repositories.as_slice()),
            (self.model.conversation().head())
                .as_ref()
                .and_then(|head| head.host.as_ref()),
            &trackers,
            Rc::new(move |url| opens.open_page(url)),
        );
        // With the board closed there is no card to come down on.
        let flights = (self.talk.as_ref())
            .filter(|_| panes.board && matches!(self.room, Room::Talk | Room::Board | Room::Both))
            .map(|talk| talk.read(cx).flights().clone());
        let flying = flights
            .as_ref()
            .and_then(|flights| flights.draw(window, cx));
        let landing = flights.and_then(|flights| flights.landing());
        let lands = landing.is_some();
        self.board.update(cx, |board, _| board.landing = landing);
        // Drawn again alone as the conversation is made wider or narrower.
        let rooms = parts::part_by("rooms-part", lands, cx, move |this, window, cx| {
            this.sizes.read(cx);
            this.draw_rooms(lands, window, cx)
        });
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
                panes,
                swapped: self.swapped,
                keys: self.shown,
                error: error.as_deref(),
                rooms: rooms.into_any_element(),
                runs,
                over,
                flying,
                instead: match self.room {
                    Room::Settings => self.settings.clone().map(IntoElement::into_any_element),
                    Room::Automations => Some(self.automations.clone().into_any_element()),
                    Room::Artifacts => Some(self.artifacts.clone().into_any_element()),
                    _ => None,
                },
                parts,
                settings_need_you: self.header.settings_need_you(listing, &trackers),
                artifacts: (self.room != Room::Artifacts)
                    .then(|| news_of(self.artifacts.read(cx).model()))
                    .flatten(),
                bare: self.room == Room::Artifacts && self.artifacts.read(cx).is_open(),
                automations_need_you: self.automations.read(cx).needs_you(),
                foot_shown: self.foot.read(cx).shown(cx),
                foot: self.foot.clone().into_any_element(),
            },
            on,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use althar_client::{HERE, Workspaces};
    use althar_store::sync::Options;
    use althar_store::testing::TestRuntime;
    use gpui_kit::{Modifiers, MouseButton, TestAppContext, point, px};

    use super::Dismissed;
    use crate::navigation::place::ProjectSearch;
    use crate::navigation::{At, Place};
    use crate::state::Saved;
    use crate::views::host;
    use crate::views::window::{Screen, WindowView};

    /// The edge dragged lays the conversation and the board out otherwise, and has nothing else of the screen drawn again.
    #[gpui_kit::test]
    fn the_edge_between_the_panes_draws_them_alone(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::views::init(cx);
        });
        let runtime = TestRuntime::new();
        let workspaces = Workspaces::new();
        workspaces.add(HERE, true);
        let host = cx.update(|cx| host(cx));
        let (on, saved, runs) = (workspaces.clone(), Saved::in_memory(), runtime.runtime());
        let (window, cx) =
            cx.add_window_view(move |_, cx| WindowView::new(HERE, on, saved, host, runs, cx));
        let opening = workspaces.open(HERE, runtime.runtime(), Options::default());
        assert!(runtime.at_once(opening).is_some());
        cx.run_until_parked();
        let search = ProjectSearch {
            room: Some("both".into()),
            section: None,
            automation: None,
        };
        let project_id = "p1".into();
        let place = Place::on(HERE, At::Project { project_id, search });
        window.update(cx, |window, cx| window.go(place, cx));
        let project = window.read_with(cx, |window, _| match window.asked_screen() {
            Some(Screen::Board(project)) => project.clone(),
            _ => panic!("no project"),
        });
        // In a window of its own: where nothing is read yet, the app's holds it back.
        struct Alone(gpui_kit::Entity<super::ProjectScreen>);
        impl gpui_kit::Render for Alone {
            fn render(
                &mut self,
                _: &mut gpui_kit::Window,
                _: &mut gpui_kit::Context<Alone>,
            ) -> impl gpui_kit::IntoElement {
                use gpui_kit::{ParentElement as _, Styled as _};
                gpui_kit::div()
                    .size_full()
                    .child(crate::views::parts::view(&self.0))
            }
        }
        let shown = project.clone();
        let (_, cx) = cx.add_window_view(|_, _| Alone(shown));
        // Once it has come in.
        for _ in 0..40 {
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(16));
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
        }
        let wide = |cx: &mut gpui_kit::VisualTestContext| {
            project.read_with(cx, |project, _| project.width.width(None) as f32)
        };
        let (was, told) = (wide(cx), Rc::new(Cell::new(0)));
        let high = cx.update(|window, _| window.viewport_size().height);
        let counts = told.clone();
        let _hearing =
            cx.update(|_, cx| cx.observe(&project, move |_, _| counts.set(counts.get() + 1)));
        let at = |x: f32| point(px(x), high / 2.);
        cx.simulate_mouse_down(at(was - 1.), MouseButton::Left, Modifiers::default());
        for step in 1..=5 {
            let to = at(was - 1. + 10. * step as f32);
            cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
            assert_eq!(wide(cx), was + 10. * step as f32);
        }
        cx.simulate_mouse_up(at(was + 49.), MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        assert_eq!((wide(cx), told.get()), (was + 50., 0));
    }

    #[test]
    fn an_error_dismissed_shows_again_where_it_comes_back() {
        let mut dismissed = Dismissed(Some("Couldn’t reach it".into()));
        dismissed.follow(Some("Couldn’t reach it"));
        assert!(dismissed.is("Couldn’t reach it"));
        dismissed.follow(None);
        assert!(!dismissed.is("Couldn’t reach it"));
    }
}
