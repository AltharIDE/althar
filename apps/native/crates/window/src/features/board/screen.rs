//! A project's board as a screen the window keeps (the renderer's `BoardView` under its `useBoard`): its model, what
//! the window keeps of the person's habits on it (the lanes they collapsed, Running's order), and each press on it
//! shown at once and sent behind. Drawn by `view::board` on the kit's board.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::rc::Rc;

use althar_client::reads::Watch;
use althar_client::reads::keys;
use althar_contract::{
    BoardTask, BoardTaskPlan, CanvasSummary, Lane, Status, TaskPhase, WorkspaceWorkers,
};
use althar_kit::css::{Module, el};
use althar_kit::motion::typed_title::typed_title;
use althar_kit::primitives::Problem;
use althar_kit_board::MoveAnswer;
use althar_kit_chrome::abandon_task::{AbandonTask, AbandonTaskProps};
use althar_words::words;
use futures_lite::future::BoxedLocal;
use gpui_kit::{
    App, Context, Div, Entity, EventEmitter, IntoElement, ParentElement, Render, SharedString,
    Styled, Subscription, Task, Window, div,
};

use super::arrived::Arrived;
use super::cards::{Acting, Press};
use super::folds::{BoardPlace, folds, keep_folds};
use super::landing::Landing;
use super::lanes::lanes_of;
use super::model::BoardModel;
use super::running_order::{keep_running_order, running_order};
use super::runs_on::runs_on_of;
use super::view::{BoardIntent, BoardShown, LaneScrolls, On, OnMove, Shelf, Teams, Titles, board};
use crate::data::merges::Merges;
use crate::data::models::{Models, Watching};
use crate::features::project::room::ProjectRoom;
use crate::features::team::{ChangesTeam, yet_to_begin};
use crate::model::{Scope, State};
use crate::navigation::Place;
use crate::shared::ticks::Ticks;
use crate::shared::window::pending_view::part_pending;
use crate::shared::window::preferences::{PreferenceStore, PreferencesModel};
use crate::shared::words::name_of;
use crate::state::Saved;
use crate::views::live::{Live, clocked, scope};
use crate::views::parts::part;
use crate::views::{Goes, Going};

static PROJECT: Module = Module::new("renderer/features/project/Project.module.css");

/// How often the workspace's workers are read again while the board shows them, in milliseconds.
const WORKERS_EVERY: u64 = 3_000;

/// Sends a plan's start or hold, by its id: whether it went.
pub type MovesPlan = Rc<dyn Fn(&str) -> BoxedLocal<bool>>;

/// A plan's team in a line.
pub type TeamLine = Rc<dyn Fn(&BoardTaskPlan, &App) -> Option<String>>;

/// What a plan's row does with its team, as the project's front gives it.
pub struct TeamWays {
    pub start: MovesPlan,
    pub hold: MovesPlan,
    pub line: TeamLine,
}

impl EventEmitter<ChangesTeam> for BoardScreen {}

pub struct BoardScreen {
    /// The card something flies to, as the project says.
    pub landing: Option<Landing>,
    team: Option<TeamWays>,
    /// Whether the window's bar shows this computer's load, which the line over what is held back opens.
    preferences: PreferencesModel,
    /// Plans starting or being held from their rows.
    starting: State<HashSet<String>>,
    /// The row whose Abandon is being asked about, and the last one the runtime wouldn't abandon.
    asking: Option<String>,
    unabandoned: State<Option<String>>,
    workspace: String,
    model: BoardModel,
    status: Watch<Status>,
    goes: Goes,
    /// What the window keeps: the lanes the person collapsed and Running's order, for every project alike.
    saved: Saved,
    /// Whether it stands alone or beside the conversation: each keeps its own folds, and beside it the lanes are narrower.
    place: BoardPlace,
    appears: bool,
    scrolls: LaneScrolls,
    /// Which of Settled's shelves shows: what settled, or what was kept for later.
    shelf: Shelf,
    /// The project's own presses, which start and hold its plans.
    room: ProjectRoom,
    models: Models,
    watching: Option<Watching>,
    /// The workspace's workers, read while the board shows: what a card says its task runs on.
    workers: Option<(Watch<WorkspaceWorkers>, crate::model::Task)>,
    canvases: Watch<Vec<CanvasSummary>>,
    live: Entity<Live>,
    ticks: Ticks,
    scope: Scope,
    _telling: Task<()>,
    _ticking: Task<()>,
    _told: Subscription,
    /// It is told that only the time moved, and whether that was the last it was notified for.
    told: bool,
    ticked: bool,
    _observing: Subscription,
}

impl BoardScreen {
    pub fn new(
        project_id: String,
        live: Entity<Live>,
        goes: Goes,
        saved: Saved,
        room: ProjectRoom,
        preferences: &Rc<PreferenceStore>,
        cx: &mut Context<BoardScreen>,
    ) -> BoardScreen {
        let workspace = live.read(cx).workspace().clone();
        let (scope, telling) = scope(&workspace, cx);
        let (clock, ticking) = clocked(&scope, cx, |this: &mut BoardScreen| this.told = true);
        // What arrived in Settled: until the window keeps one for every screen, the board's own, over what the window keeps
        // on disk.
        let merges = Merges::of(&workspace, &scope);
        let arrived = Rc::new(Arrived::new(saved.clone()));
        let model = BoardModel::new(workspace.clone(), &project_id, merges, arrived, &scope);
        let told = {
            let scope = scope.clone();
            move || scope.changed()
        };
        BoardScreen {
            landing: None,
            canvases: {
                let scope = scope.clone();
                (workspace.reads())
                    .watch(&keys::canvases(&project_id), false, move || scope.changed())
            },
            preferences: PreferencesModel::new(preferences, &scope),
            team: None,
            starting: State::new(HashSet::new(), &scope),
            asking: None,
            unabandoned: State::new(None, &scope),
            status: workspace.reads().watch(&keys::status(), false, told),
            workspace: workspace.id.clone(),
            model,
            goes,
            saved,
            shelf: Shelf::default(),
            place: BoardPlace::Alone,
            appears: false,
            scrolls: LaneScrolls::default(),
            room,
            models: Models::of(&workspace),
            watching: None,
            workers: None,
            live: live.clone(),
            ticks: Ticks::new(&clock),
            scope,
            told: false,
            ticked: false,
            _telling: telling,
            _ticking: ticking,
            _told: cx.observe_self(|this: &mut BoardScreen, _| {
                this.ticked = std::mem::take(&mut this.told);
            }),
            _observing: cx.observe(&live, |this: &mut BoardScreen, _, cx| {
                // Kept hidden, it reads nothing as the store moves; and what moved in another project's isn't its to draw.
                if this.model.shown() && this.model.refresh() {
                    this.pace();
                    cx.notify();
                }
            }),
        }
    }

    /// Whether it was last notified only for the time.
    pub fn ticked(&self) -> bool {
        self.ticked
    }

    pub fn project_id(&self) -> &str {
        self.model.project_id()
    }

    pub fn model(&self) -> &BoardModel {
        &self.model
    }

    /// Where it stands on its project's screen.
    /// The board is shown again beside or in place of the conversation: its cards come in as it is next drawn.
    pub fn appear(&mut self, cx: &mut Context<BoardScreen>) {
        self.appears = true;
        cx.notify();
    }

    pub fn set_place(&mut self, place: BoardPlace, cx: &mut Context<BoardScreen>) {
        if self.place != place {
            self.place = place;
            cx.notify();
        }
    }

    /// Another of the project's views took its place: its lanes start from their tops when it is back.
    pub fn left(&mut self) {
        self.scrolls = LaneScrolls::default();
    }

    /// Its rows start a plan, hold it, and change its team.
    pub fn set_team(&mut self, team: TeamWays) {
        self.team = Some(team);
    }

    /// Starts or holds a plan from its row, which offers neither until it has.
    fn moves_plan(&self, plan_id: String, going: Option<BoxedLocal<bool>>) {
        let Some(going) = going else { return };
        self.starting
            .update(|starting| starting.insert(plan_id.clone()));
        let starting = self.starting.clone();
        self.scope.detach(async move {
            going.await;
            starting.update(|starting| starting.remove(&plan_id));
        });
    }

    /// It shows, or no longer does: what it holds of the store goes as it hides.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<BoardScreen>) {
        // Told as the store moves: what it was told already is nothing to draw again for.
        if shown == self.model.shown() {
            return;
        }
        self.status.set_shown(shown);
        self.canvases.set_shown(shown);
        self.model.set_shown(shown);
        self.watching = shown.then(|| {
            let scope = self.scope.clone();
            self.models.watch(move || scope.changed())
        });
        match (shown, &self.workers) {
            (true, None) => self.workers = Some(self.read_workers(cx)),
            (false, Some(_)) => self.workers = None,
            _ => {}
        }
        self.pace();
        cx.notify();
    }

    /// The workspace's workers, read again every few seconds while something shows them (`useWorkers`).
    fn read_workers(&self, cx: &App) -> (Watch<WorkspaceWorkers>, crate::model::Task) {
        let reads = self.live.read(cx).workspace().reads().clone();
        let read = keys::workers();
        let told = self.scope.clone();
        let watch = reads.watch(&read, true, move || told.changed());
        reads.refetch(&read.key, Lane::Background);
        let scope = self.scope.clone();
        let polling = self.scope.spawn(async move {
            loop {
                scope.sleep(WORKERS_EVERY).await;
                reads.refetch(&read.key, Lane::Background);
            }
        });
        (watch, polling)
    }

    /// How often what it says of time is said again: each second while a plan counts down or something of the project
    /// moves by itself, else each minute, and never while it is hidden.
    fn pace(&self) {
        let shown = self.model.shown();
        let counts = |task: &BoardTask| task.phase == TaskPhase::Planned;
        let moves = shown
            && (self.room.moves()
                || (self.model.board()).is_some_and(|board| board.tasks.iter().any(counts)));
        self.ticks.shown(shown, moves);
    }

    /// Read, or said why it can't be: it draws as itself, never as empty before then.
    pub fn ready(&self) -> bool {
        self.model.board().is_some() || self.model.error().is_some()
    }

    /// The time of day, as the person's clock has it: the scope's clock counts from when the app started.
    fn now(&self) -> String {
        althar_words::clock::now()
            .strftime("%Y-%m-%dT%H:%M:%S%.3fZ")
            .to_string()
    }

    fn task(&self, task_id: &str) -> Option<BoardTask> {
        self.model
            .board()?
            .tasks
            .iter()
            .find(|task| task.task_id == task_id)
            .cloned()
    }

    fn run(&self, went: BoxedLocal<bool>) {
        self.scope.detach(async move {
            went.await;
        });
    }

    /// What a press on the board asks: shown at once by what it marks or moves, and sent behind.
    fn asked(&mut self, intent: BoardIntent, cx: &mut Context<BoardScreen>) {
        let actions = self.model.actions().clone();
        match intent {
            BoardIntent::Open { thread_id } => self.goes.go(
                Place::thread(thread_id).in_workspace(self.workspace.clone()),
                cx,
            ),
            BoardIntent::Card { press, .. } => match press {
                Press::Merge {
                    task_id,
                    head,
                    url,
                    bypass,
                } => self.run(actions.merge(&task_id, &head, Some(&url), bypass)),
                Press::Push { task_id, head, url } => {
                    self.run(actions.push(&task_id, &head, Some(&url)))
                }
                Press::Ship { task_id } => self.run(actions.ship(&task_id)),
                Press::FixAfterMerge { task_id } => self.run(actions.fix_after_merge(&task_id)),
                Press::LeaveAfterMerge { task_id } => self.run(actions.leave_after_merge(&task_id)),
                Press::ResolveNow { task_id } => self.run(actions.resolve_now(&task_id)),
                Press::SendBack { task_id, note } => {
                    if let Some(task) = self.task(&task_id) {
                        self.run(actions.send_back(&task, &note, true));
                    }
                }
                Press::MarkDone { task_id }
                    if (self.task(&task_id)).is_some_and(|task| task.scratch == Some(true)) =>
                {
                    cx.emit(ClearsAside(task_id))
                }
                Press::MarkDone { task_id } => self.run(actions.mark_done(&task_id)),
                Press::Keep { task_id } => self.run(actions.keep(&task_id)),
                Press::SignIn { agent_id } => self.goes.tell(
                    Going::SignIn {
                        agent: agent_id,
                        account: None,
                    },
                    cx,
                ),
            },
            BoardIntent::Answer {
                attention_id,
                allow,
            } => self.run(actions.answer(&attention_id, allow, None, None)),
            BoardIntent::Fold(next) => keep_folds(&self.saved, self.place, next),
            BoardIntent::Order(order) => keep_running_order(&self.saved, order),
            BoardIntent::Shelf(shelf) => self.shelf = shelf,
            BoardIntent::ShowOlder => self.model.show_older(),
            BoardIntent::OldestFirst => self.run(self.model.oldest_first()),
            BoardIntent::CancelTurn { thread_id } => self.run(self.model.cancel_turn(&thread_id)),
            BoardIntent::StartAnyway { task_id } => self.run(self.model.start_anyway(&task_id)),
            BoardIntent::OpenArtifact { id } => cx.emit(OpensArtifact(id)),
            BoardIntent::AskAbandon { task_id } => self.asking = Some(task_id),
            BoardIntent::StartPlan { plan_id } => {
                let going = self.team.as_ref().map(|team| (team.start)(&plan_id));
                self.moves_plan(plan_id, going);
            }
            BoardIntent::HoldPlan { plan_id } => {
                let going = self.team.as_ref().map(|team| (team.hold)(&plan_id));
                self.moves_plan(plan_id, going);
            }
            BoardIntent::ChangeTeam { task_id } => cx.emit(ChangesTeam { task_id }),
            BoardIntent::Abandon { task_id } => {
                self.asking = None;
                self.unabandoned.set(None);
                let (going, failed) = (actions.abandon(&task_id), self.unabandoned.clone());
                self.scope.detach(async move {
                    if !going.await {
                        failed.set(Some(task_id));
                    }
                });
            }
            BoardIntent::Resume { task_id, note } => {
                if let Some(task) = self.task(&task_id) {
                    self.run(actions.send_back(&task, &note, true));
                }
            }
            BoardIntent::ClosePullRequest { task_id, url } => {
                self.run(self.model.close_pull_request(&task_id, &url))
            }
            BoardIntent::Talk => cx.emit(Talk),
            BoardIntent::Places => self.goes.tell(Going::Load, cx),
        }
        cx.notify();
    }
}

/// An aside cleared from the board's chip, by its task.
pub struct ClearsAside(pub String);

impl gpui_kit::EventEmitter<ClearsAside> for BoardScreen {}

/// The person asked to talk to the coordinator, from Up next with nothing on it (`onTalk`).
pub struct Talk;

impl EventEmitter<Talk> for BoardScreen {}

/// The person opened an artifact from its tile, by its canvas, or, before its first version, its chat's task.
pub struct OpensArtifact(pub String);

impl EventEmitter<OpensArtifact> for BoardScreen {}

impl Render for BoardScreen {
    /// In a part of its own: what moves by itself on it, a row easing aside or a card on its way to its lane, draws the
    /// board alone, and isn't told to what watches the board for what it says, as the conversation beside it does.
    fn render(&mut self, _: &mut Window, cx: &mut Context<BoardScreen>) -> impl IntoElement {
        part("board", cx, |this, window, cx| this.drawn(window, cx))
    }
}

impl BoardScreen {
    fn drawn(&mut self, window: &mut Window, cx: &mut Context<BoardScreen>) -> Div {
        self.pace();
        let mut page = div().size_full().flex().flex_col();
        let error = self.model.error();
        let text = &words().app.projects.project_view;
        // Unread is not empty: the board's shape stands until it is read, or why it couldn't be.
        let Some(snapshot) = self.model.board() else {
            return page.child(match error {
                None => part_pending("board-reading", text.board_reading).into_any_element(),
                Some(error) => el(&PROJECT, "failure")
                    .styling(Problem::new(
                        "board-failure",
                        format!("{} {error}", text.board_failed),
                    ))
                    .into_any_element(),
            });
        };
        if let Some(error) = error {
            page =
                page.child(Problem::new("board-failure", SharedString::from(error)).banner(true));
        }
        if let Some(error) = self.model.older_error() {
            page = page.child(Problem::new(
                "board-older-failure",
                format!("{} {error}", text.older_failed),
            ));
        }
        // Each title is followed from frame to frame, so one an agent changes types itself in from what it was.
        let titles: Vec<(String, SharedString, Option<String>)> = {
            let live = self.live.read(cx);
            (snapshot.tasks.iter())
                .map(|task| {
                    let by_agent = live.agent_rename(&task.task_id);
                    (task.task_id.clone(), task.title.clone().into(), by_agent)
                })
                .collect()
        };
        let titles: Titles = Rc::new(
            titles
                .into_iter()
                .filter_map(|(id, title, by_agent)| {
                    let named = SharedString::from(format!("board-title:{id}"));
                    let typed = typed_title(named, &title, by_agent.as_deref(), window, cx);
                    (typed != title).then_some((id, typed))
                })
                .collect(),
        );
        let actions = self.model.actions();
        let (marks, merging, queuing, failed) = (
            actions.marks(),
            actions.merging(),
            actions.queuing(),
            actions.failed(),
        );
        let mut lanes = lanes_of(&snapshot, &merging, &queuing);
        // Beside the conversation, its asides are there; the board alone keeps them behind its chip.
        if self.place == BoardPlace::Beside {
            lanes.scratch.clear();
        }
        let acting = Acting {
            settling: &marks.settling,
            resolving: &marks.resolving,
            sending: &marks.sending,
            shipping: &marks.shipping,
            answering_after_merge: &marks.answering_after_merge,
            can_mark_done: true,
            can_keep: true,
            can_resolve_now: true,
            can_send_back: true,
            can_ship: true,
            can_fix_after_merge: true,
            can_leave_after_merge: true,
            ..Acting::new(&marks.pushing, &merging, &failed)
        };
        let names: HashMap<String, String> = self
            .status
            .data()
            .iter()
            .flat_map(|status| status.agents.iter())
            .map(|agent| (agent.id.clone(), agent.name.clone()))
            .collect();
        let agent_name = move |id: Option<&str>| {
            id.map(|id| names.get(id).cloned().unwrap_or_else(|| id.to_owned()))
                .unwrap_or_default()
        };
        let me = cx.entity().downgrade();
        let on: On = Rc::new(move |intent: BoardIntent, _: &mut Window, cx: &mut App| {
            let _ = me.update(cx, |this, cx| this.asked(intent, cx));
        });
        let me = cx.entity().downgrade();
        let on_move: OnMove = Rc::new(move |moves, cx: &mut App| {
            let answer = MoveAnswer::new();
            let Ok(went) = me.update(cx, |this, _| this.model.move_in_line(moves)) else {
                return answer;
            };
            let said = answer.clone();
            cx.spawn(async move |cx| {
                let taken = went.await;
                cx.update(|cx| match taken {
                    true => said.acknowledge(cx),
                    false => said.refuse(cx),
                });
            })
            .detach();
            answer
        });
        let workers = (self.workers.as_ref()).and_then(|(workers, _)| workers.data());
        let worker = |id: &str| runs_on_of(workers.as_deref(), id);
        let closing = self.model.closing();
        let line_failed = self.model.line_failed();
        // One the runtime wouldn't abandon says why over the line.
        let unabandoned = self
            .unabandoned
            .cloned()
            .and_then(|id| Some(failed.get(&id)?.message.clone()));
        let team = self.team.as_ref().map(|ways| Teams {
            lines: lanes
                .next
                .iter()
                .filter_map(|work| {
                    let line = (ways.line)(work.plan.as_ref()?, cx)?;
                    Some((work.task_id.clone(), line))
                })
                .collect(),
            starting: self.starting.cloned(),
        });
        // Abandoning a row up next, asked first: nothing of it has begun, so there is no branch, worktree or pull request
        // to say.
        // One that has begun since it was asked has work to lose, which its own screen says as it asks.
        self.asking = (self.asking.take()).filter(|asked| {
            let mut tasks = snapshot.tasks.iter();
            tasks.any(|task| task.task_id == *asked && yet_to_begin(task))
        });
        let asking = self.asking.clone().map(|task_id| {
            let (abandons, closes) = (on.clone(), cx.entity().downgrade());
            AbandonTask::new("board-abandon", AbandonTaskProps::default())
                .on_abandon(move |_, window, cx| {
                    let task_id = task_id.clone();
                    abandons(BoardIntent::Abandon { task_id }, window, cx)
                })
                .on_close(move |_, cx| {
                    let _ = closes.update(cx, |this, cx| {
                        this.asking = None;
                        cx.notify();
                    });
                })
        });
        // Not the clock, nor anything drawn again around it.
        let revision = {
            let mut hashed = DefaultHasher::new();
            Rc::as_ptr(&snapshot).hash(&mut hashed);
            format!("{:?} {:?} {:?}", self.shelf, closing.busy, closing.failed).hash(&mut hashed);
            for under_way in [
                acting.pushing,
                acting.merging,
                acting.settling,
                acting.resolving,
                acting.sending,
            ] {
                under_way.iter().collect::<BTreeSet<_>>().hash(&mut hashed);
            }
            (acting.failed.keys().collect::<BTreeSet<_>>()).hash(&mut hashed);
            hashed.finish()
        };
        page.children(asking).child(
            div().flex_1().min_h_0().child(board(
                &BoardShown {
                    lanes: &lanes,
                    acting: &acting,
                    agent_name: &agent_name,
                    now: &self.now(),
                    beside: self.place == BoardPlace::Beside,
                    folds: &folds(&self.saved, self.place),
                    scrolls: &self.scrolls,
                    order: running_order(&self.saved),
                    arrived: self.model.arrived(),
                    more_settled: self.model.more_settled(),
                    titles,
                    revision,
                    appear: std::mem::take(&mut self.appears),
                    landing: self.landing.clone(),
                    line_failed: line_failed.as_deref(),
                    current: None,
                    can_sign_in: true,
                    shelf: self.shelf,
                    closing: Some(&closing),
                    can_talk: true,
                    can_see_places: self.preferences.now().show_load,
                    agents_off: &self.models.agents_off(),
                    worker: &worker,
                    place: &name_of(self.live.read(cx).workspace()).title,
                    canvases: self
                        .canvases
                        .data()
                        .as_ref()
                        .map_or(&[][..], |all| all.as_slice()),
                    unanswered: &|call| self.model.unanswered(call),
                    answer: self.model.answers_artifact(),
                    tasks: &snapshot.tasks,
                    abandon_failed: unabandoned.as_deref(),
                    team,
                },
                on,
                on_move,
                window,
                cx,
            )),
        )
    }
}
